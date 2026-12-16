//! Pitch-preserving time-domain WSOLA (Waveform Similarity Overlap-Add) audio stretcher
//! for Bullet Time (0.25× / 0.35× / 0.5×) plus linear stereo resampler to 48 kHz.
//!
//! Designed for RK3326 Cortex-A35 (< 0.4 ms per 60 FPS frame): uses decimated cross-correlation
//! over a ±5 ms search window with Hann crossfade overlap so slowed-down retro audio keeps its
//! original musical pitch without clicks or robotic artifacts.

use std::collections::VecDeque;

pub const OUTPUT_SAMPLE_RATE: u32 = 48_000;

/// Stereo linear resampler from arbitrary core sample rate (e.g. 32768 Hz, 44100 Hz, 48000 Hz)
/// to 48,000 Hz stereo `i16`.
pub struct StereoResampler {
    in_rate: f64,
    out_rate: f64,
    phase: f64,
    prev_l: i16,
    prev_r: i16,
}

impl StereoResampler {
    pub fn new(in_rate: f64, out_rate: f64) -> Self {
        Self {
            in_rate: in_rate.max(8000.0),
            out_rate: out_rate.max(8000.0),
            phase: 0.0,
            prev_l: 0,
            prev_r: 0,
        }
    }

    pub fn set_in_rate(&mut self, in_rate: f64) {
        if in_rate >= 8000.0 && (self.in_rate - in_rate).abs() > 0.05 {
            self.in_rate = in_rate;
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_l = 0;
        self.prev_r = 0;
    }

    /// Resample interleaved stereo `i16` samples into `out`.
    pub fn process(&mut self, input: &[i16], out: &mut Vec<i16>) {
        let frames = input.len() / 2;
        if frames == 0 {
            return;
        }
        if (self.in_rate - self.out_rate).abs() < 1.0 {
            out.extend_from_slice(&input[..frames * 2]);
            self.prev_l = input[(frames - 1) * 2];
            self.prev_r = input[(frames - 1) * 2 + 1];
            return;
        }
        let step = self.in_rate / self.out_rate;
        let mut pos = self.phase;
        while pos < frames as f64 {
            let idx = pos.floor() as isize;
            let frac = (pos - idx as f64) as f32;
            let (l0, r0) = if idx < 0 {
                (self.prev_l as f32, self.prev_r as f32)
            } else {
                let i = (idx as usize).min(frames - 1) * 2;
                (input[i] as f32, input[i + 1] as f32)
            };
            let (l1, r1) = if idx + 1 >= frames as isize {
                let i = (frames - 1) * 2;
                (input[i] as f32, input[i + 1] as f32)
            } else {
                let i = ((idx + 1).max(0) as usize) * 2;
                (input[i] as f32, input[i + 1] as f32)
            };
            let l = (l0 + (l1 - l0) * frac).round().clamp(-32768.0, 32767.0) as i16;
            let r = (r0 + (r1 - r0) * frac).round().clamp(-32768.0, 32767.0) as i16;
            out.push(l);
            out.push(r);
            pos += step;
        }
        self.phase = pos - frames as f64;
        self.prev_l = input[(frames - 1) * 2];
        self.prev_r = input[(frames - 1) * 2 + 1];
    }
}

/// Time-domain WSOLA pitch-preserving stretcher operating on 48 kHz interleaved stereo `i16`.
///
/// For `speed < 1.0` (e.g. `0.5`, `0.35`, `0.25`), `1.0 / speed` times as many output frames
/// are synthesized from the input without lowering pitch. For `speed >= 1.0`, audio passes
/// through or decimates cleanly.
pub struct WsolaStretcher {
    /// Analysis/synthesis window size in stereo frames (~20 ms at 48 kHz).
    win_frames: usize,
    /// Overlap length in stereo frames (half window = 10 ms).
    overlap: usize,
    /// Max search delta in stereo frames (±5 ms).
    search_delta: usize,
    /// Precomputed raised-cosine fade-in weights [0..overlap].
    fade_in: Vec<f32>,
    /// Interleaved stereo input queue.
    in_buf: VecDeque<i16>,
    /// Previous overlap tail ready to crossfade with the next selected segment.
    overlap_tail: Vec<i16>,
    /// Natural continuation template (the frames immediately following the previous segment).
    natural_ref: Vec<i16>,
    /// Fractional analysis advance accumulator.
    analysis_frac: f64,
}

impl Default for WsolaStretcher {
    fn default() -> Self {
        Self::new(OUTPUT_SAMPLE_RATE)
    }
}

impl WsolaStretcher {
    pub fn new(sample_rate: u32) -> Self {
        let win_frames = ((sample_rate as usize) / 50).max(256) & !1; // 960 frames @ 48 kHz
        let overlap = win_frames / 2; // 480 frames
        let search_delta = (win_frames / 4).max(32); // 240 frames (~5 ms)
        let fade_in: Vec<f32> = (0..overlap)
            .map(|i| {
                let t = (i as f32 + 0.5) / overlap as f32;
                0.5 - 0.5 * (std::f32::consts::PI * t).cos()
            })
            .collect();
        Self {
            win_frames,
            overlap,
            search_delta,
            fade_in,
            in_buf: VecDeque::with_capacity(win_frames * 8),
            overlap_tail: vec![0; overlap * 2],
            natural_ref: vec![0; overlap * 2],
            analysis_frac: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.in_buf.clear();
        self.overlap_tail.fill(0);
        self.natural_ref.fill(0);
        self.analysis_frac = 0.0;
    }

    /// Push 48 kHz stereo `i16` samples and synthesize stretched output at `speed` (`0.25..=4.0`).
    pub fn process(&mut self, input: &[i16], speed: f32, out: &mut Vec<i16>) {
        if input.is_empty() {
            return;
        }
        // Normal speed: zero-latency bypass.
        if (speed - 1.0).abs() < 0.02 {
            if !self.in_buf.is_empty() {
                self.reset();
            }
            out.extend_from_slice(input);
            return;
        }

        // Fast-forward (> 1.0×): keep pitch natural via WSOLA compression or clean drop if very fast.
        let clamped_speed = speed.clamp(0.20, 4.0);
        self.in_buf.extend(input.iter().copied());

        // Make contiguous slice access easy.
        let flat = self.in_buf.make_contiguous();
        let avail_frames = flat.len() / 2;
        let syn_hop = self.overlap; // 480 frames produced per WSOLA hop
        let ana_hop_f = syn_hop as f64 * clamped_speed as f64;
        // Require enough input for BOTH the WSOLA correlation window and the full analysis hop
        // (including fractional carry) so fast-forward compression never truncates analysis advance.
        let max_step = ana_hop_f.ceil() as usize + 1;
        let needed_frames = (self.win_frames + self.search_delta * 2 + 2).max(max_step);

        let mut consumed_frames = 0usize;
        while avail_frames.saturating_sub(consumed_frames) >= needed_frames {
            let nominal = consumed_frames + self.search_delta;
            // Search [nominal - search_delta ..= nominal + search_delta] for best match to natural_ref.
            let best_offset = find_best_match(
                &self.natural_ref,
                self.overlap,
                self.search_delta,
                flat,
                nominal,
            );

            // Crossfade first `overlap` frames with `overlap_tail`.
            for i in 0..self.overlap {
                let w = self.fade_in[i];
                let inv_w = 1.0 - w;
                let si = (best_offset + i) * 2;
                let oi = i * 2;
                let l = (self.overlap_tail[oi] as f32 * inv_w + flat[si] as f32 * w)
                    .round()
                    .clamp(-32768.0, 32767.0) as i16;
                let r = (self.overlap_tail[oi + 1] as f32 * inv_w + flat[si + 1] as f32 * w)
                    .round()
                    .clamp(-32768.0, 32767.0) as i16;
                out.push(l);
                out.push(r);
            }

            // Save second half of chosen window as next overlap tail.
            let tail_start = (best_offset + self.overlap) * 2;
            self.overlap_tail
                .copy_from_slice(&flat[tail_start..tail_start + self.overlap * 2]);

            // Natural continuation is right after the chosen window's overlap!
            let ref_start = (best_offset + syn_hop) * 2;
            if ref_start + self.overlap * 2 <= flat.len() {
                self.natural_ref
                    .copy_from_slice(&flat[ref_start..ref_start + self.overlap * 2]);
            }

            self.analysis_frac += ana_hop_f;
            let step = self.analysis_frac.floor() as usize;
            self.analysis_frac -= step as f64;
            consumed_frames += step.max(1);
        }

        if consumed_frames > 0 {
            let drop_samples = (consumed_frames * 2).min(self.in_buf.len());
            self.in_buf.drain(..drop_samples);
        }
    }
}

fn find_best_match(
    natural_ref: &[i16],
    overlap: usize,
    search_delta: usize,
    flat: &[i16],
    nominal: usize,
) -> usize {
    let min_off = nominal.saturating_sub(search_delta);
    let max_off = nominal + search_delta;
    let mut best_off = nominal;
    let mut best_score = f64::NEG_INFINITY;

    // Stride-4 decimated search (mono sum) for ultra-low CPU on Cortex-A35 (< 0.2 ms/frame),
    // followed by stride-2 refinement around the peak.
    let mut coarse_best = nominal;
    let mut off = min_off;
    while off <= max_off {
        let score = corr_score(natural_ref, flat, off, overlap, 4);
        if score > best_score {
            best_score = score;
            coarse_best = off;
        }
        off += 4;
    }

    best_score = f64::NEG_INFINITY;
    let refine_lo = coarse_best.saturating_sub(4).max(min_off);
    let refine_hi = (coarse_best + 4).min(max_off);
    for cand in refine_lo..=refine_hi {
        let score = corr_score(natural_ref, flat, cand, overlap, 2);
        if score > best_score {
            best_score = score;
            best_off = cand;
        }
    }
    best_off
}

#[inline]
fn corr_score(natural_ref: &[i16], flat: &[i16], offset: usize, len: usize, stride: usize) -> f64 {
    let mut dot = 0.0f64;
    let mut energy = 1.0f64;
    let mut i = 0usize;
    while i < len {
        let a = natural_ref[i * 2] as f64 + natural_ref[i * 2 + 1] as f64;
        let si = (offset + i) * 2;
        let b = flat[si] as f64 + flat[si + 1] as f64;
        dot += a * b;
        energy += b * b;
        i += stride;
    }
    dot / energy.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsola_stretches_length_and_preserves_tone_pitch() {
        // Generate a 440 Hz sine wave at 48 kHz stereo for 0.5 seconds (24000 frames).
        let sr = 48_000.0f32;
        let freq = 440.0f32;
        let frames = 24_000usize;
        let mut input = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = ((2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin() * 16000.0) as i16;
            input.push(v);
            input.push(v);
        }

        let mut wsola = WsolaStretcher::new(48_000);
        let mut out = Vec::new();
        wsola.process(&input, 0.35, &mut out);
        let out_frames = out.len() / 2;
        // 0.35x slow-mo should produce roughly ~2.6-2.9x input length.
        assert!(
            out_frames > (frames as f32 * 2.2) as usize && out_frames < (frames as f32 * 3.1) as usize,
            "unexpected stretched length: {out_frames} frames from {frames}"
        );

        // Estimate fundamental frequency from zero-crossings in the steady middle section.
        let start = out_frames / 4;
        let end = (out_frames * 3) / 4;
        let mut crossings = 0usize;
        for i in (start + 1)..end {
            let a = out[(i - 1) * 2];
            let b = out[i * 2];
            if a <= 0 && b > 0 {
                crossings += 1;
            }
        }
        let est_freq = crossings as f32 * sr / (end - start) as f32;
        assert!(
            (est_freq - freq).abs() < 25.0,
            "WSOLA shifted pitch too far: expected ~{freq} Hz, got {est_freq:.1} Hz"
        );
    }

    #[test]
    fn wsola_4x_compression_preserves_rate_with_small_chunks() {
        // Simulate 120 Hz ticks feeding 1,600-frame chunks at 4× speed (192,000 input frames/sec -> 48,000 out).
        let sr = 48_000.0f32;
        let freq = 440.0f32;
        let mut wsola = WsolaStretcher::new(48_000);
        let mut out = Vec::new();
        let chunk_frames = 1_600usize;
        let mut phase = 0usize;
        for _ in 0..120 {
            let mut chunk = Vec::with_capacity(chunk_frames * 2);
            for _ in 0..chunk_frames {
                let v = ((2.0 * std::f32::consts::PI * freq * phase as f32 / sr).sin() * 14000.0) as i16;
                chunk.push(v);
                chunk.push(v);
                phase += 1;
            }
            wsola.process(&chunk, 4.0, &mut out);
        }
        let out_frames = out.len() / 2;
        assert!(
            (46_500..=48_500).contains(&out_frames),
            "4x compression with 1600-frame chunks must produce ~48000 frames/sec, got {out_frames}"
        );
    }
}
