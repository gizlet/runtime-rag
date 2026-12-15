//! Visual Rewind Timeline ring buffer.
//!
//! Captures a `retro_serialize()` snapshot every 0.5 seconds (30 frames at 60 FPS),
//! XOR-diffs against the previous raw snapshot (with periodic anchor keyframes every
//! 8 snapshots so random-access seeks and ring eviction are O(1) bounded), LZ4-compresses
//! the payload, and stores a 120×90 RGB565 thumbnail alongside each entry.
//!
//! Hard memory cap: **32 MiB** (`32 * 1024 * 1024` bytes) including compressed state blobs
//! and thumbnails.

use std::collections::VecDeque;

pub const REWIND_MAX_BYTES: usize = 32 * 1024 * 1024;
pub const THUMB_WIDTH: usize = 120;
pub const THUMB_HEIGHT: usize = 90;
pub const THUMB_BYTES: usize = THUMB_WIDTH * THUMB_HEIGHT * 2;
/// Capture a snapshot every 30 frames (~0.5 seconds at 60 FPS).
pub const CAPTURE_INTERVAL_FRAMES: u32 = 30;
/// Store a standalone keyframe every 8 snapshots (4 seconds) for fast seeking & clean eviction.
const KEYFRAME_STRIDE: usize = 8;

#[derive(Clone, Debug)]
struct RewindEntry {
    /// Monotonically increasing unique snapshot identity (never reused across evictions/clears).
    id: u64,
    /// Emulated frame index at capture time.
    frame_index: u64,
    /// True if `compressed` decompresses straight to the raw state; false if XOR delta from previous entry.
    is_keyframe: bool,
    /// Uncompressed raw state size (for sanity checks).
    raw_len: usize,
    /// LZ4-compressed blob (with prepended uncompressed size).
    compressed: Vec<u8>,
    /// 120×90 RGB565 thumbnail.
    thumb_rgb565: Vec<u16>,
}

impl RewindEntry {
    fn mem_bytes(&self) -> usize {
        self.compressed.len() + self.thumb_rgb565.len() * 2 + std::mem::size_of::<Self>()
    }
}

/// Summary of one rewind slot for UI timeline rendering.
#[derive(Clone, Debug)]
pub struct RewindThumb {
    pub id: u64,
    pub index: usize,
    pub frame_index: u64,
    pub seconds_ago: f32,
}

pub struct RewindBuffer {
    entries: VecDeque<RewindEntry>,
    prev_raw: Vec<u8>,
    scratch_xor: Vec<u8>,
    used_bytes: usize,
    max_bytes: usize,
    since_keyframe: usize,
    frame_countdown: u32,
    latest_frame: u64,
    next_id: u64,
}

impl Default for RewindBuffer {
    fn default() -> Self {
        Self::new(REWIND_MAX_BYTES)
    }
}

impl RewindBuffer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            prev_raw: Vec::new(),
            scratch_xor: Vec::new(),
            used_bytes: 0,
            max_bytes,
            since_keyframe: 0,
            frame_countdown: 0,
            latest_frame: 0,
            next_id: 1,
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.prev_raw.clear();
        self.used_bytes = 0;
        self.since_keyframe = 0;
        self.frame_countdown = 0;
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Returns true if the next call to `should_capture` will trigger a snapshot capture.
    pub fn will_capture_next(&self) -> bool {
        self.frame_countdown == 0
    }

    /// Stable unique identity of the snapshot currently at `index`, never reused after eviction.
    pub fn entry_id(&self, index: usize) -> Option<u64> {
        self.entries.get(index).map(|e| e.id)
    }

    /// Returns true when `CAPTURE_INTERVAL_FRAMES` frames have elapsed and a snapshot should be pushed.
    pub fn should_capture(&mut self, frame_index: u64) -> bool {
        self.latest_frame = frame_index;
        if self.frame_countdown == 0 {
            self.frame_countdown = CAPTURE_INTERVAL_FRAMES - 1;
            true
        } else {
            self.frame_countdown -= 1;
            false
        }
    }

    /// Push a serialized state + current RGBA8888 video frame into the ring buffer.
    pub fn push_snapshot(
        &mut self,
        frame_index: u64,
        raw_state: &[u8],
        frame_rgba: &[u8],
        frame_w: u32,
        frame_h: u32,
    ) {
        if raw_state.is_empty() {
            return;
        }
        self.latest_frame = frame_index;

        let force_keyframe = self.entries.is_empty()
            || self.prev_raw.len() != raw_state.len()
            || self.since_keyframe >= KEYFRAME_STRIDE;

        let compressed = if force_keyframe {
            self.since_keyframe = 1;
            lz4_flex::compress_prepend_size(raw_state)
        } else {
            self.since_keyframe += 1;
            self.scratch_xor.resize(raw_state.len(), 0);
            for ((dst, &cur), &prev) in self
                .scratch_xor
                .iter_mut()
                .zip(raw_state.iter())
                .zip(self.prev_raw.iter())
            {
                *dst = cur ^ prev;
            }
            lz4_flex::compress_prepend_size(&self.scratch_xor)
        };

        self.prev_raw.clear();
        self.prev_raw.extend_from_slice(raw_state);

        let thumb_rgb565 = downscale_rgba_to_rgb565(frame_rgba, frame_w, frame_h);

        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let entry = RewindEntry {
            id,
            frame_index,
            is_keyframe: force_keyframe,
            raw_len: raw_state.len(),
            compressed,
            thumb_rgb565,
        };
        let entry_bytes = entry.mem_bytes();
        self.used_bytes += entry_bytes;
        self.entries.push_back(entry);

        // Enforce hard 32 MiB cap by dropping oldest whole keyframe group(s) so
        // the new front is always a valid keyframe!
        while self.used_bytes > self.max_bytes && self.entries.len() > 1 {
            self.evict_oldest_group();
        }
    }

    fn evict_oldest_group(&mut self) {
        if let Some(first) = self.entries.pop_front() {
            self.used_bytes = self.used_bytes.saturating_sub(first.mem_bytes());
        }
        // Drop dependent XOR deltas until the next standalone keyframe reaches the front.
        while let Some(front) = self.entries.front() {
            if front.is_keyframe || self.entries.len() <= 1 {
                break;
            }
            if let Some(e) = self.entries.pop_front() {
                self.used_bytes = self.used_bytes.saturating_sub(e.mem_bytes());
            }
        }
        if let Some(front) = self.entries.front() {
            if !front.is_keyframe {
                // Single orphaned delta (shouldn't happen unless max_bytes < 1 entry): clear.
                self.clear();
            }
        }
    }

    /// Reconstruct the raw `retro_unserialize()` state at snapshot `index`.
    pub fn reconstruct(&self, index: usize) -> Option<Vec<u8>> {
        if index >= self.entries.len() {
            return None;
        }
        // Walk back to the nearest keyframe anchor.
        let mut anchor = index;
        while anchor > 0 && !self.entries[anchor].is_keyframe {
            anchor -= 1;
        }
        if !self.entries[anchor].is_keyframe {
            return None;
        }
        let mut state = lz4_flex::decompress_size_prepended(&self.entries[anchor].compressed).ok()?;
        if state.len() != self.entries[anchor].raw_len {
            return None;
        }
        for i in (anchor + 1)..=index {
            let delta = lz4_flex::decompress_size_prepended(&self.entries[i].compressed).ok()?;
            if delta.len() != state.len() {
                return None;
            }
            for (s, &d) in state.iter_mut().zip(delta.iter()) {
                *s ^= d;
            }
        }
        Some(state)
    }

    /// Truncate entries strictly after `index` (called when player resumes live at a historical frame).
    pub fn truncate_after(&mut self, index: usize, restored_state: &[u8]) {
        if index >= self.entries.len() {
            return;
        }
        while self.entries.len() > index + 1 {
            if let Some(e) = self.entries.pop_back() {
                self.used_bytes = self.used_bytes.saturating_sub(e.mem_bytes());
            }
        }
        self.prev_raw.clear();
        self.prev_raw.extend_from_slice(restored_state);
        self.since_keyframe = self
            .entries
            .iter()
            .rev()
            .take_while(|e| !e.is_keyframe)
            .count()
            + 1;
        self.frame_countdown = CAPTURE_INTERVAL_FRAMES;
    }

    /// Return the 120×90 thumbnail converted to RGBA8888 for GPU preview display.
    pub fn thumbnail_rgba(&self, index: usize, out_rgba: &mut Vec<u8>) -> bool {
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        out_rgba.resize(THUMB_WIDTH * THUMB_HEIGHT * 4, 0);
        for (i, &px) in entry.thumb_rgb565.iter().enumerate() {
            let r = ((px >> 11) & 0x1F) as u8;
            let g = ((px >> 5) & 0x3F) as u8;
            let b = (px & 0x1F) as u8;
            let o = i * 4;
            out_rgba[o] = (r << 3) | (r >> 2);
            out_rgba[o + 1] = (g << 2) | (g >> 4);
            out_rgba[o + 2] = (b << 3) | (b >> 2);
            out_rgba[o + 3] = 255;
        }
        true
    }

    pub fn entry_seconds_ago(&self, index: usize, fps: f32) -> f32 {
        let Some(entry) = self.entries.get(index) else {
            return 0.0;
        };
        let df = self.latest_frame.saturating_sub(entry.frame_index);
        df as f32 / fps.max(1.0)
    }

    pub fn span_seconds(&self, fps: f32) -> f32 {
        let Some(first) = self.entries.front() else {
            return 0.0;
        };
        self.latest_frame.saturating_sub(first.frame_index) as f32 / fps.max(1.0)
    }

    pub fn list_thumbs(&self, fps: f32) -> Vec<RewindThumb> {
        self.entries
            .iter()
            .enumerate()
            .map(|(index, e)| RewindThumb {
                id: e.id,
                index,
                frame_index: e.frame_index,
                seconds_ago: self.latest_frame.saturating_sub(e.frame_index) as f32 / fps.max(1.0),
            })
            .collect()
    }
}

/// Nearest-neighbor box downscale from an arbitrary RGBA8888 frame to 120×90 RGB565.
pub fn downscale_rgba_to_rgb565(rgba: &[u8], w: u32, h: u32) -> Vec<u16> {
    let mut out = vec![0u16; THUMB_WIDTH * THUMB_HEIGHT];
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return out;
    }
    let sw = w as usize;
    let sh = h as usize;
    for ty in 0..THUMB_HEIGHT {
        let sy = (ty * sh) / THUMB_HEIGHT;
        let row = sy * sw;
        for tx in 0..THUMB_WIDTH {
            let sx = (tx * sw) / THUMB_WIDTH;
            let o = (row + sx) * 4;
            let r = (rgba[o] as u16) >> 3;
            let g = (rgba[o + 1] as u16) >> 2;
            let b = (rgba[o + 2] as u16) >> 3;
            out[ty * THUMB_WIDTH + tx] = (r << 11) | (g << 5) | b;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_lz4_roundtrip_and_32mib_cap() {
        // Test with a tight cap (512 KiB) to verify eviction keeps all remaining entries reconstructible.
        let mut rb = RewindBuffer::new(512 * 1024);
        let frame_rgba = vec![128u8; 256 * 240 * 4];
        let mut states = Vec::new();
        for i in 0..40u32 {
            let mut st = vec![0xAAu8; 64 * 1024];
            for k in 0..1024 {
                st[k * 17] = ((i * 31 + k as u32) & 0xFF) as u8;
            }
            rb.push_snapshot(i as u64 * 30, &st, &frame_rgba, 256, 240);
            states.push((i as u64 * 30, st));
            assert!(rb.used_bytes() <= rb.max_bytes(), "exceeded memory cap at step {i}");
        }
        assert!(rb.len() >= 8);
        // After eviction, index 0 must hold a strictly newer monotonic snapshot ID (never 1).
        assert!(rb.entry_id(0).unwrap() > 1, "snapshot IDs must advance across eviction");
        // Verify every surviving entry reconstructs byte-for-byte identically!
        for idx in 0..rb.len() {
            let fi = rb.entries[idx].frame_index;
            let expected = &states.iter().find(|(f, _)| *f == fi).unwrap().1;
            let got = rb.reconstruct(idx).expect("reconstruct must succeed");
            assert_eq!(&got, expected, "mismatch at rewind idx {idx} (frame {fi})");
        }
        // Verify thumbnail RGBA conversion works.
        let mut thumb = Vec::new();
        assert!(rb.thumbnail_rgba(0, &mut thumb));
        assert_eq!(thumb.len(), THUMB_WIDTH * THUMB_HEIGHT * 4);
    }
}
