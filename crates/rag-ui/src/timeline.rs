//! Visual Rewind Timeline bar, Highlight Replay banner, Bullet Time / Fast Forward HUD pills,
//! and toast notifications — all rendered via `rayui::Painter`
//! so every glyph & rounded card shares `rayui`'s batched ShapeAtlas & CJK fonts.

use crate::i18n::UiStrings;
use rag_core::rewind::{RewindBuffer, THUMB_HEIGHT, THUMB_WIDTH};
use rag_core::PlayMode;
use raylib_sys as ffi;
use rayui::paint::Painter;
use rayui::platform::fonts::Weight;
use rayui::theme::{alpha, rgb};
use std::ffi::c_void;

const STRIP_SLOTS: usize = 7;

struct ThumbTex {
    tex: ffi::Texture2D,
    loaded_id: Option<u64>,
}

impl Default for ThumbTex {
    fn default() -> Self {
        Self {
            tex: ffi::Texture2D { id: 0, width: 0, height: 0, mipmaps: 0, format: 0 },
            loaded_id: None,
        }
    }
}

impl ThumbTex {
    fn is_loaded(&self, snapshot_id: u64) -> bool {
        self.loaded_id == Some(snapshot_id) && self.tex.id != 0
    }

    fn upload(&mut self, snapshot_id: u64, rgba: &[u8], point_filter: bool) {
        if self.is_loaded(snapshot_id) {
            return;
        }
        unsafe {
            if self.tex.id == 0 {
                let img = ffi::Image {
                    data: rgba.as_ptr() as *mut c_void,
                    width: THUMB_WIDTH as i32,
                    height: THUMB_HEIGHT as i32,
                    mipmaps: 1,
                    format: ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
                };
                self.tex = ffi::LoadTextureFromImage(img);
                let filter = if point_filter {
                    ffi::TextureFilter::TEXTURE_FILTER_POINT
                } else {
                    ffi::TextureFilter::TEXTURE_FILTER_BILINEAR
                };
                ffi::SetTextureFilter(self.tex, filter as i32);
            } else {
                ffi::UpdateTexture(self.tex, rgba.as_ptr() as *const c_void);
            }
        }
        self.loaded_id = Some(snapshot_id);
    }

    fn unload(&mut self) {
        unsafe {
            if self.tex.id != 0 && ffi::IsWindowReady() {
                ffi::UnloadTexture(self.tex);
            }
        }
        self.tex.id = 0;
        self.loaded_id = None;
    }
}

pub struct HudTimeline {
    strip: [ThumbTex; STRIP_SLOTS],
    preview: ThumbTex,
    rgba_scratch: Vec<u8>,
    toast_text: String,
    toast_until: f64,
}

impl Default for HudTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl HudTimeline {
    pub fn new() -> Self {
        Self {
            strip: std::array::from_fn(|_| ThumbTex::default()),
            preview: ThumbTex::default(),
            rgba_scratch: Vec::with_capacity(THUMB_WIDTH * THUMB_HEIGHT * 4),
            toast_text: String::new(),
            toast_until: 0.0,
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, now: f64) {
        self.toast_text = msg.into();
        self.toast_until = now + 2.4;
    }

    pub fn has_active_toast(&self, now: f64) -> bool {
        !self.toast_text.is_empty() && now < self.toast_until
    }

    /// Upload the 7 visible thumbnails + selected frame preview ahead of `BeginDrawing()`.
    pub fn prepare_rewind(&mut self, rewind: &RewindBuffer, cursor: usize) {
        if rewind.is_empty() {
            return;
        }
        let n = rewind.len();
        let cur = cursor.min(n - 1);
        if let Some(cur_id) = rewind.entry_id(cur) {
            if !self.preview.is_loaded(cur_id) && rewind.thumbnail_rgba(cur, &mut self.rgba_scratch)
            {
                self.preview.upload(cur_id, &self.rgba_scratch, false);
            }
        }
        let window_start = if n <= STRIP_SLOTS {
            0
        } else {
            cur.saturating_sub(STRIP_SLOTS / 2).min(n - STRIP_SLOTS)
        };
        for slot in 0..STRIP_SLOTS {
            let idx = window_start + slot;
            if let Some(id) = rewind.entry_id(idx) {
                if !self.strip[slot].is_loaded(id)
                    && rewind.thumbnail_rgba(idx, &mut self.rgba_scratch)
                {
                    self.strip[slot].upload(id, &self.rgba_scratch, false);
                }
            }
        }
    }

    /// Draw active HUD overlays (Rewind Timeline, Replay bar, Bullet/FF pills).
    /// Call [`Self::draw_toast`] separately after both overlay and timeline branches so
    /// toast notifications remain visible even while the L2 pause menu is open.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        p: &mut Painter,
        strings: &UiStrings,
        mode: PlayMode,
        rewind: &RewindBuffer,
        scrub_cursor: usize,
        fps: f32,
        active_speed: f32,
        replay_progress: Option<(f32, f32)>,
        viewport: ffi::Rectangle,
    ) {
        let brass = rgb(0xEBB854);
        let cyan = rgb(0x56C9E8);
        let green = rgb(0x6AE28A);
        let bg_dark = alpha(rgb(0x0E1119), 0.92);
        let border = rgb(0x2F374A);
        let text_hi = rgb(0xEAEDF5);
        let text_dim = rgb(0x9AA6BE);

        // 1. Rewind Timeline Scrub UI (Pocket-Museum dark-glass docked timeline)
        if mode == PlayMode::RewindScrub && !rewind.is_empty() {
            // Draw the selected historical frame thumbnail stretched into the game viewport!
            if self.preview.tex.id != 0 && p.scale > 0.0 {
                let vx = viewport.x / p.scale;
                let vy = viewport.y / p.scale;
                let vw = viewport.width / p.scale;
                let vh = viewport.height / p.scale;
                p.texture(self.preview.tex, vx, vy, vw, vh, rgb(0xFFFFFF));
                p.rect(vx, vy, vw, vh, 0.0, alpha(rgb(0x08070F), 0.22));
            }

            let bar_w = (p.w - 36.0).min(880.0);
            let bar_h = 186.0;
            let bar_x = (p.w - bar_w) * 0.5;
            let bar_y = p.h - bar_h - 18.0;

            p.shadow(bar_x, bar_y, bar_w, bar_h, 16.0, 16.0, 0.62);
            p.rect(bar_x, bar_y, bar_w, bar_h, 16.0, alpha(rgb(0x0B0C16), 0.94));
            p.outline(bar_x, bar_y, bar_w, bar_h, 16.0, 1.5, alpha(brass, 0.65));

            let n = rewind.len();
            let cur = scrub_cursor.min(n - 1);
            let ago = rewind.entry_seconds_ago(cur, fps);
            let span = rewind.span_seconds(fps);
            let used_mb = rewind.used_bytes() as f32 / (1024.0 * 1024.0);

            // Header row: "时光回溯" + gold "PAUSED" badge | bold timestamp + buffer readout
            let title_x = bar_x + 18.0;
            let head_y = bar_y + 22.0;
            p.text_mid(strings.rewind_title, title_x, head_y, 18.0, Weight::Bold, text_hi);
            let title_w = p.measure(strings.rewind_title, 18.0, Weight::Bold);
            let badge_x = title_x + title_w + 10.0;
            let badge_txt = if strings.zh { "暂停" } else { "PAUSED" };
            let badge_w = p.measure(badge_txt, 12.0, Weight::Bold) + 14.0;
            p.rect(badge_x, head_y - 10.0, badge_w, 20.0, 10.0, alpha(brass, 0.20));
            p.outline(badge_x, head_y - 10.0, badge_w, 20.0, 10.0, 1.1, alpha(brass, 0.85));
            p.text_center(badge_txt, badge_x + badge_w * 0.5, head_y, 12.0, Weight::Bold, brass);

            let stat = if cur + 1 == n {
                format!("NOW  ·  {span:.0}s ({used_mb:.1} MiB)")
            } else {
                format!("-{ago:04.1}s  ·  {span:.0}s ({used_mb:.1} MiB)")
            };
            p.text_right(&stat, bar_x + bar_w - 18.0, head_y, 17.0, Weight::Bold, brass);

            let window_start = if n <= STRIP_SLOTS {
                0
            } else {
                cur.saturating_sub(STRIP_SLOTS / 2).min(n - STRIP_SLOTS)
            };
            let gap = 9.0;
            let inner_w = bar_w - 36.0;
            let tile_w = (inner_w - gap * (STRIP_SLOTS as f32 - 1.0)) / STRIP_SLOTS as f32;
            let tile_h = 74.0;
            let tile_y = bar_y + 44.0;

            for slot in 0..STRIP_SLOTS {
                let idx = window_start + slot;
                let tx = bar_x + 18.0 + slot as f32 * (tile_w + gap);
                if idx >= n {
                    p.rect(tx, tile_y, tile_w, tile_h, 8.0, alpha(rgb(0x161A26), 0.65));
                    continue;
                }
                let active = idx == cur;
                let lift = if active { -5.0 } else { 0.0 };
                let ty = tile_y + lift;
                if self.strip[slot].tex.id != 0 {
                    let tint = if active { rgb(0xFFFFFF) } else { alpha(rgb(0xCDD6E8), 0.72) };
                    p.texture(self.strip[slot].tex, tx, ty, tile_w, tile_h, tint);
                } else {
                    p.rect(tx, ty, tile_w, tile_h, 8.0, rgb(0x202636));
                }
                p.outline(
                    tx,
                    ty,
                    tile_w,
                    tile_h,
                    6.0,
                    if active { 2.6 } else { 1.1 },
                    if active { brass } else { border },
                );
                let t_ago = rewind.entry_seconds_ago(idx, fps);
                let tag = if idx + 1 == n { "NOW".to_string() } else { format!("-{t_ago:.0}s") };
                p.rect(tx + tile_w - 44.0, ty + tile_h - 19.0, 42.0, 17.0, 4.0, alpha(rgb(0x090B10), 0.80));
                p.text_center(
                    &tag,
                    tx + tile_w - 23.0,
                    ty + tile_h - 10.5,
                    12.0,
                    Weight::Bold,
                    if active { brass } else { text_hi },
                );
            }

            // Finely ticked timeline scrub ruler + glowing white playhead needle
            let track_x = bar_x + 18.0;
            let track_y = bar_y + 132.0;
            let track_w = bar_w - 36.0;
            let frac = if n <= 1 { 1.0 } else { cur as f32 / (n - 1) as f32 };
            p.rect(track_x, track_y + 3.0, track_w, 6.0, 3.0, rgb(0x1F2434));
            let ticks = 24usize;
            for t in 0..=ticks {
                let tx = track_x + track_w * (t as f32 / ticks as f32);
                let major = t % 4 == 0;
                let th = if major { 10.0 } else { 5.0 };
                p.rect(tx - 0.5, track_y + 6.0 - th * 0.5, 1.0, th, 0.0, alpha(text_dim, if major { 0.45 } else { 0.22 }));
            }
            p.rect(track_x, track_y + 3.0, (track_w * frac).max(6.0), 6.0, 3.0, brass);
            p.circle(track_x + track_w * frac, track_y + 6.0, 7.0, text_hi);

            // Clean bottom action hint strip
            let hint = if strings.zh {
                "[←/→] 逐帧   [L1/R1] 快跳5秒   [A] 从此处复活   [B] 取消"
            } else {
                "[←/→] Step   [L1/R1] Jump 5s   [A] Continue here   [B] Cancel"
            };
            p.text_center(hint, bar_x + bar_w * 0.5, bar_y + bar_h - 16.0, 14.0, Weight::Regular, text_dim);
        }

        // 2. Highlight Replay Banner
        if mode == PlayMode::Replay {
            if let Some((prog, rem)) = replay_progress {
                let bw = (p.w - 64.0).min(620.0);
                let bx = (p.w - bw) * 0.5;
                let by = p.h - 74.0;
                p.rect(bx, by, bw, 52.0, 12.0, bg_dark);
                p.outline(bx, by, bw, 52.0, 12.0, 1.5, alpha(green, 0.75));
                let title = format!("{}  ({:.1}× · -{rem:.1}s)", strings.replay_banner, active_speed);
                p.text_mid(&title, bx + 16.0, by + 18.0, 16.5, Weight::Bold, green);
                p.rect(bx + 16.0, by + 36.0, bw - 32.0, 6.0, 3.0, rgb(0x232938));
                p.rect(bx + 16.0, by + 36.0, ((bw - 32.0) * prog).max(6.0), 6.0, 3.0, green);
            }
        }

        // 3. Bullet Time / Fast Forward Top-Right Pill
        if mode == PlayMode::Live {
            if active_speed < 0.95 {
                let label = format!("{} {:.2}× · WSOLA", strings.bullet_pill, active_speed);
                let tw = p.measure(&label, 16.0, Weight::Bold) + 28.0;
                let px = p.w - tw - 18.0;
                let py = 18.0;
                p.rect(px, py, tw, 32.0, 16.0, alpha(rgb(0x0D1E28), 0.88));
                p.outline(px, py, tw, 32.0, 16.0, 1.4, cyan);
                p.text_center(&label, px + tw * 0.5, py + 16.0, 16.0, Weight::Bold, cyan);
            } else if active_speed > 1.05 {
                let label = format!("{} {:.1}×", strings.ff_pill, active_speed);
                let tw = p.measure(&label, 16.0, Weight::Bold) + 28.0;
                let px = p.w - tw - 18.0;
                let py = 18.0;
                p.rect(px, py, tw, 32.0, 16.0, alpha(rgb(0x261D0D), 0.88));
                p.outline(px, py, tw, 32.0, 16.0, 1.4, brass);
                p.text_center(&label, px + tw * 0.5, py + 16.0, 16.0, Weight::Bold, brass);
            }
        }

    }

    /// Draw the floating toast notification above both live gameplay and the L2 pause drawer.
    pub fn draw_toast(&self, p: &mut Painter, now: f64) {
        if !self.has_active_toast(now) {
            return;
        }
        let brass = rgb(0xEBB854);
        let text_hi = rgb(0xEAEDF5);
        let fade = ((self.toast_until - now) / 0.35).clamp(0.0, 1.0) as f32;
        let tw = p.measure(&self.toast_text, 17.0, Weight::Bold) + 34.0;
        let tx = (p.w - tw) * 0.5;
        let ty = 22.0;
        p.draw_pass(|p| {
            p.rect(tx, ty, tw, 36.0, 18.0, alpha(rgb(0x141822), 0.92 * fade));
            p.outline(tx, ty, tw, 36.0, 18.0, 1.4, alpha(brass, 0.7 * fade));
            p.text_center(&self.toast_text, tx + tw * 0.5, ty + 18.0, 17.0, Weight::Bold, alpha(text_hi, fade));
        });
    }
}

impl Drop for HudTimeline {
    fn drop(&mut self) {
        self.preview.unload();
        for t in &mut self.strip {
            t.unload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_tracks_active_window_and_overwrites_cleanly() {
        let mut hud = HudTimeline::new();
        assert!(!hud.has_active_toast(1.0));

        hud.show_toast("Saved to Slot 1", 10.0);
        assert!(hud.has_active_toast(10.0));
        assert!(hud.has_active_toast(12.39));
        assert!(!hud.has_active_toast(12.4));

        hud.show_toast("", 11.0);
        assert!(!hud.has_active_toast(11.0));
    }
}
