//! Instant Highlight Replay & Takeover recorder + PNG/Replay exporters.
//!
//! Records periodic LZ4-compressed keyframe savestates plus a 2-byte/frame joypad input stream
//! (~7.2 KiB/minute at 60 FPS), keeping at least the last 30–45 seconds ready for instant
//! highlight replay (0.5× or 1.0×) and mid-replay A-button live takeover.

use crate::core_id::CoreId;
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

/// Frames per replay segment (15 seconds at 60 FPS).
pub const SEGMENT_FRAMES: usize = 900;
/// Keep up to 3 segments (30–45 seconds of continuous deterministic input history).
const MAX_SEGMENTS: usize = 3;
const REPLAY_MAGIC: &[u8; 4] = b"RGR1";

#[derive(Clone, Debug)]
struct ReplaySegment {
    _start_frame: u64,
    keyframe_lz4: Vec<u8>,
    inputs: Vec<u16>,
}

/// Active highlight replay playback state.
#[derive(Clone, Debug)]
pub struct ReplayPlayback {
    pub keyframe_raw: Vec<u8>,
    pub inputs: Vec<u16>,
    pub cursor: usize,
    pub speed: f32,
}

impl ReplayPlayback {
    pub fn total_frames(&self) -> usize {
        self.inputs.len()
    }

    pub fn progress(&self) -> f32 {
        if self.inputs.is_empty() {
            1.0
        } else {
            (self.cursor as f32 / self.inputs.len() as f32).clamp(0.0, 1.0)
        }
    }

    pub fn remaining_seconds(&self, fps: f32) -> f32 {
        self.inputs.len().saturating_sub(self.cursor) as f32 / fps.max(1.0)
    }

    pub fn next_input(&mut self) -> Option<u16> {
        let inp = self.inputs.get(self.cursor).copied()?;
        self.cursor += 1;
        Some(inp)
    }
}

pub struct ReplayRecorder {
    segments: VecDeque<ReplaySegment>,
}

impl Default for ReplayRecorder {
    fn default() -> Self {
        Self { segments: VecDeque::new() }
    }
}

impl ReplayRecorder {
    pub fn clear(&mut self) {
        self.segments.clear();
    }

    pub fn recorded_frames(&self) -> usize {
        self.segments.iter().map(|s| s.inputs.len()).sum()
    }

    /// Returns true if a new keyframe segment should be started before recording this frame.
    pub fn needs_keyframe(&self) -> bool {
        match self.segments.back() {
            None => true,
            Some(seg) => seg.inputs.len() >= SEGMENT_FRAMES,
        }
    }

    pub fn start_segment(&mut self, frame_index: u64, raw_state: &[u8]) {
        if raw_state.is_empty() {
            return;
        }
        let keyframe_lz4 = lz4_flex::compress_prepend_size(raw_state);
        self.segments.push_back(ReplaySegment {
            _start_frame: frame_index,
            keyframe_lz4,
            inputs: Vec::with_capacity(SEGMENT_FRAMES),
        });
        while self.segments.len() > MAX_SEGMENTS {
            self.segments.pop_front();
        }
    }

    pub fn push_input(&mut self, joypad_bits: u16) {
        if let Some(seg) = self.segments.back_mut() {
            seg.inputs.push(joypad_bits);
        }
    }

    /// Build a deterministic `ReplayPlayback` covering up to the last `window_frames` (e.g. 900 = 15s,
    /// 1800 = 30s). Returns `(playback, fast_forward_skip)` where `fast_forward_skip` is the number of
    /// initial frames to run silently from `keyframe_raw` before showing the highlight window.
    pub fn build_playback(&self, window_frames: usize, speed: f32) -> Option<(ReplayPlayback, usize)> {
        if self.segments.is_empty() {
            return None;
        }
        let total = self.recorded_frames();
        if total < 10 {
            return None;
        }
        let desired_skip_from_start = total.saturating_sub(window_frames);

        // Find the latest segment whose start offset <= desired_skip_from_start.
        let mut seg_idx = 0usize;
        let mut accum = 0usize;
        for (i, seg) in self.segments.iter().enumerate() {
            if accum <= desired_skip_from_start {
                seg_idx = i;
            }
            accum += seg.inputs.len();
        }

        let seg_start_offset: usize = self.segments.iter().take(seg_idx).map(|s| s.inputs.len()).sum();
        let skip_inside = desired_skip_from_start.saturating_sub(seg_start_offset);

        let keyframe_raw =
            lz4_flex::decompress_size_prepended(&self.segments[seg_idx].keyframe_lz4).ok()?;
        let mut inputs = Vec::new();
        for seg in self.segments.iter().skip(seg_idx) {
            inputs.extend_from_slice(&seg.inputs);
        }

        Some((
            ReplayPlayback {
                keyframe_raw,
                inputs,
                cursor: 0,
                speed,
            },
            skip_inside,
        ))
    }

    /// Export the most recent recorded replay (up to 30s) to `/save/replays/*.rgr`.
    pub fn export_rgr(&self, core: CoreId, path: &Path) -> Result<usize, String> {
        let (pb, _skip) = self
            .build_playback(SEGMENT_FRAMES * 2, 1.0)
            .ok_or_else(|| "no replay history recorded yet".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating replay dir {}: {e}", parent.display()))?;
        }
        let kf_lz4 = lz4_flex::compress_prepend_size(&pb.keyframe_raw);
        let mut buf = Vec::with_capacity(16 + kf_lz4.len() + pb.inputs.len() * 2);
        buf.extend_from_slice(REPLAY_MAGIC);
        buf.push(match core {
            CoreId::Nestopia => 1,
            CoreId::Gambatte => 2,
            CoreId::Mgba => 3,
            CoreId::BsnesMercuryPerformance => 4,
            CoreId::BeetlePceFast => 5,
            CoreId::BeetleWswan => 6,
            CoreId::GenesisPlusGx => 7,
            CoreId::Picodrive => 8,
            CoreId::Stella2014 => 9,
            CoreId::MednafenNgp => 10,
            CoreId::Handy => 11,
            CoreId::MednafenVb => 12,
            CoreId::Gw => 13,
            CoreId::Bluemsx => 14,
            CoreId::Fake08 => 15,
        });
        buf.extend_from_slice(&[0u8; 3]); // reserved
        buf.extend_from_slice(&(kf_lz4.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(pb.inputs.len() as u32).to_le_bytes());
        buf.extend_from_slice(&kf_lz4);
        for &bits in &pb.inputs {
            buf.extend_from_slice(&bits.to_le_bytes());
        }
        std::fs::write(path, &buf)
            .map_err(|e| format!("failed writing replay {}: {e}", path.display()))?;
        Ok(buf.len())
    }
}

/// Write an RGBA8888 frame to a PNG file (used for `/save/screenshots/` and save-slot thumbnails).
pub fn write_png_rgba(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
        return Err("invalid RGBA dimensions for PNG export".to_string());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating PNG dir {}: {e}", parent.display()))?;
    }
    let file = File::create(path)
        .map_err(|e| format!("failed creating PNG {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("PNG header error: {e}"))?;
    writer
        .write_image_data(&rgba[..(width as usize) * (height as usize) * 4])
        .map_err(|e| format!("PNG encode error: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_replays_and_exports() {
        let mut rec = ReplayRecorder::default();
        let state = vec![42u8; 4096];
        for f in 0..1500u64 {
            if rec.needs_keyframe() {
                rec.start_segment(f, &state);
            }
            rec.push_input((f & 0xFF) as u16);
        }
        assert_eq!(rec.recorded_frames(), 1500);
        let (mut pb, skip) = rec.build_playback(900, 0.5).unwrap();
        assert_eq!(pb.keyframe_raw, state);
        assert_eq!(pb.total_frames(), 1500);
        assert_eq!(skip, 600);
        for _ in 0..skip {
            assert!(pb.next_input().is_some());
        }
        assert_eq!(pb.next_input(), Some(600 & 0xFF));
    }
}
