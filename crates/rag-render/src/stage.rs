//! Unified 4-platform game viewport & HD-2D Layered Diorama Stage renderer.
//!
//! Renders either:
//! - L1 2D display modes (`SharpPixel`, `LightCrt`, `GbMicroRelief`, `GbaLcd`) using at most 1 draw call, or
//! - L2 HD-2D Layered Diorama Theater (`Hd2dStatic`, `Hd2dDynamic`) from `LayerFrame` slices in ≤ 8 draw calls,
//!   automatically falling back to 2D when `fallback_2d` is set or no slices are present.

use crate::presets::gb_palette_colors;
use crate::shaders::ShaderBank;
use rag_core::{CoreId, DisplayModeId, GbPaletteId, LayerFrame, LayerKind, VideoFrame};
use raylib_sys as ffi;
use std::ffi::c_void;

const MAX_LAYERS: usize = 6;
pub const MAX_HD2D_DRAW_CALLS: usize = 8;

/// Plan which layer slices emit a cast-shadow pass while strictly keeping total HD-2D
/// draw calls (`active_layers + active_shadows`) at or below `MAX_HD2D_DRAW_CALLS` (8).
pub fn plan_hd2d_shadows(slices: &[rag_core::LayerSlice], depth_mul: f32) -> [bool; MAX_LAYERS] {
    let mut emit_shadow = [false; MAX_LAYERS];
    let count = slices.len().min(MAX_LAYERS);
    if depth_mul <= 0.05 || count >= MAX_HD2D_DRAW_CALLS {
        return emit_shadow;
    }
    let mut shadow_budget = MAX_HD2D_DRAW_CALLS - count;
    // Favor the most visually prominent shadow casters first when all 6 slices are active.
    let priority_order = [
        LayerKind::SprFront,
        LayerKind::BgNear,
        LayerKind::BgMid,
        LayerKind::SprBack,
        LayerKind::BgFar,
    ];
    for target_kind in priority_order {
        if shadow_budget == 0 {
            break;
        }
        for (i, slice) in slices.iter().take(count).enumerate().rev() {
            if shadow_budget == 0 {
                break;
            }
            if !emit_shadow[i]
                && slice.cast_shadow
                && slice.kind != LayerKind::Hud
                && slice.kind == target_kind
            {
                emit_shadow[i] = true;
                shadow_budget -= 1;
            }
        }
    }
    emit_shadow
}

struct TexSlot {
    tex: ffi::Texture2D,
    w: u32,
    h: u32,
    bilinear: bool,
}

impl Default for TexSlot {
    fn default() -> Self {
        Self {
            tex: ffi::Texture2D { id: 0, width: 0, height: 0, mipmaps: 0, format: 0 },
            w: 0,
            h: 0,
            bilinear: false,
        }
    }
}

impl TexSlot {
    fn upload(&mut self, w: u32, h: u32, rgba: &[u8], bilinear: bool) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        unsafe {
            if self.tex.id == 0 || self.w != w || self.h != h {
                if self.tex.id != 0 {
                    ffi::UnloadTexture(self.tex);
                }
                let img = ffi::Image {
                    data: rgba.as_ptr() as *mut c_void,
                    width: w as i32,
                    height: h as i32,
                    mipmaps: 1,
                    format: ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
                };
                self.tex = ffi::LoadTextureFromImage(img);
                self.w = w;
                self.h = h;
                self.bilinear = !bilinear; // force filter set below
            } else {
                ffi::UpdateTexture(self.tex, rgba.as_ptr() as *const c_void);
            }
            if self.bilinear != bilinear && self.tex.id != 0 {
                let filter = if bilinear {
                    ffi::TextureFilter::TEXTURE_FILTER_BILINEAR
                } else {
                    ffi::TextureFilter::TEXTURE_FILTER_POINT
                };
                ffi::SetTextureFilter(self.tex, filter as i32);
                ffi::SetTextureWrap(self.tex, ffi::TextureWrap::TEXTURE_WRAP_CLAMP as i32);
                self.bilinear = bilinear;
            }
        }
    }

    fn unload(&mut self) {
        unsafe {
            if self.tex.id != 0 && ffi::IsWindowReady() {
                ffi::UnloadTexture(self.tex);
            }
        }
        self.tex.id = 0;
        self.w = 0;
        self.h = 0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RenderParams {
    pub core: CoreId,
    pub mode: DisplayModeId,
    pub gb_palette: GbPaletteId,
    /// True only when Gambatte is running a monochrome DMG ROM (false for GBC color ROMs).
    pub gb_is_dmg: bool,
    pub hd2d_depth: f32,
    pub lcd_ghosting: bool,
    pub aspect_ratio: f32,
    /// Directional input in `[-1, 1]` driving damped HD-2D virtual camera parallax.
    pub move_input: (f32, f32),
    /// Optional right-stick or pointer direction in `[-1, 1]` steering HD-2D shadow light angle.
    pub light_input: Option<(f32, f32)>,
    pub dt: f32,
}

pub struct StageRenderer {
    shaders: ShaderBank,
    cur_frame: TexSlot,
    prev_frame: TexSlot,
    prev_rgba: Vec<u8>,
    last_video_seq: u64,
    layer_slots: [TexSlot; MAX_LAYERS],
    last_layer_seq: u64,
    /// Smoothed HD-2D virtual camera tilt `(tilt_x, tilt_y)`.
    tilt: (f32, f32),
    /// Smoothed light vector for cast shadow offset.
    light_dir: (f32, f32),
    /// Smoothly blended HD-2D active factor `[0..1]` for seamless Mode 7 fallback.
    hd2d_blend: f32,
    /// Last viewport rectangle drawn on screen.
    pub last_viewport: ffi::Rectangle,
    /// Number of draw calls issued on the most recent frame.
    pub last_draw_calls: u32,
}

impl StageRenderer {
    pub fn new() -> Self {
        Self {
            shaders: ShaderBank::load(),
            cur_frame: TexSlot::default(),
            prev_frame: TexSlot::default(),
            prev_rgba: Vec::new(),
            last_video_seq: 0,
            layer_slots: std::array::from_fn(|_| TexSlot::default()),
            last_layer_seq: 0,
            tilt: (0.0, 0.05),
            light_dir: (0.65, 0.76),
            hd2d_blend: 1.0,
            last_viewport: ffi::Rectangle { x: 0.0, y: 0.0, width: 0.0, height: 0.0 },
            last_draw_calls: 0,
        }
    }

    /// Force an instant camera tilt (useful for deterministic screenshot captures).
    pub fn set_tilt_immediate(&mut self, tx: f32, ty: f32) {
        self.tilt = (tx.clamp(-0.22, 0.22), ty.clamp(-0.15, 0.15));
    }

    /// Upload any newly arrived 2D video frame and/or PPU layer slices to GPU textures.
    /// Call before `BeginDrawing()` so Panfrost does not split render passes mid-frame.
    pub fn upload(&mut self, video: &VideoFrame, layers: &LayerFrame, mode: DisplayModeId) {
        if video.frame_seq != self.last_video_seq && video.width > 0 && video.height > 0 {
            if self.prev_rgba.len() == video.rgba.len() {
                self.prev_frame
                    .upload(video.width, video.height, &self.prev_rgba, false);
            } else {
                self.prev_frame
                    .upload(video.width, video.height, &video.rgba, false);
            }
            self.cur_frame
                .upload(video.width, video.height, &video.rgba, false);
            self.prev_rgba.clear();
            self.prev_rgba.extend_from_slice(&video.rgba);
            self.last_video_seq = video.frame_seq;
        }

        if mode.is_hd2d() && !layers.fallback_2d && layers.frame_seq != self.last_layer_seq {
            for (i, slice) in layers.slices.iter().take(MAX_LAYERS).enumerate() {
                let bilinear = slice.kind == LayerKind::BgFar;
                self.layer_slots[i].upload(
                    slice.width as u32,
                    slice.height as u32,
                    &slice.rgba,
                    bilinear,
                );
            }
            self.last_layer_seq = layers.frame_seq;
        }
    }

    /// Compute the centered aspect-correct destination rectangle inside the screen.
    pub fn compute_viewport(screen_w: f32, screen_h: f32, aspect: f32, pad: f32) -> ffi::Rectangle {
        let avail_w = (screen_w - pad * 2.0).max(16.0);
        let avail_h = (screen_h - pad * 2.0).max(16.0);
        let screen_aspect = avail_w / avail_h;
        let (w, h) = if screen_aspect > aspect {
            (avail_h * aspect, avail_h)
        } else {
            (avail_w, avail_w / aspect)
        };
        ffi::Rectangle {
            x: ((screen_w - w) * 0.5).floor(),
            y: ((screen_h - h) * 0.5).floor(),
            width: w.floor(),
            height: h.floor(),
        }
    }

    /// Draw the current game frame inside the active `BeginDrawing()` pass.
    pub fn draw(&mut self, video: &VideoFrame, layers: &LayerFrame, params: RenderParams) {
        let (sw, sh) = unsafe { (ffi::GetScreenWidth() as f32, ffi::GetScreenHeight() as f32) };
        let dst = Self::compute_viewport(sw, sh, params.aspect_ratio, 0.0);
        self.last_viewport = dst;
        self.last_draw_calls = 0;

        // Subtle dark theater backdrop behind the game frame.
        unsafe {
            ffi::ClearBackground(ffi::Color { r: 11, g: 13, b: 19, a: 255 });
        }

        // Update damped virtual camera tilt and light angle.
        let alpha = (params.dt * 7.5).clamp(0.02, 1.0);
        let (target_tx, target_ty) = match params.mode {
            DisplayModeId::Hd2dDynamic => (
                (params.move_input.0 * 0.13).clamp(-0.15, 0.15),
                (0.055 + params.move_input.1 * 0.06).clamp(-0.08, 0.11),
            ),
            DisplayModeId::Hd2dStatic => (0.045, 0.055),
            _ => (0.0, 0.0),
        };
        self.tilt.0 += (target_tx - self.tilt.0) * alpha;
        self.tilt.1 += (target_ty - self.tilt.1) * alpha;

        if let Some((lx, ly)) = params.light_input {
            let len = lx.hypot(ly);
            if len > 0.15 {
                let (nx, ny) = (lx / len, ly / len);
                self.light_dir.0 += (nx - self.light_dir.0) * alpha;
                self.light_dir.1 += (ny - self.light_dir.1) * alpha;
            }
        }

        let can_hd2d = params.mode.is_hd2d()
            && !layers.fallback_2d
            && !layers.slices.is_empty()
            && self.shaders.hd2d.id != 0;

        let target_blend = if can_hd2d { 1.0 } else { 0.0 };
        self.hd2d_blend += (target_blend - self.hd2d_blend) * (params.dt * 12.0).clamp(0.15, 1.0);

        if can_hd2d {
            self.draw_hd2d(layers, dst, params);
        } else if self.cur_frame.tex.id != 0 {
            self.draw_l1(video, dst, params);
        }
    }

    fn draw_l1(&mut self, video: &VideoFrame, dst: ffi::Rectangle, params: RenderParams) {
        let src = ffi::Rectangle {
            x: 0.0,
            y: 0.0,
            width: self.cur_frame.w as f32,
            height: self.cur_frame.h as f32,
        };
        let white = ffi::Color { r: 255, g: 255, b: 255, a: 255 };
        let origin = ffi::Vector2 { x: 0.0, y: 0.0 };
        let src_sz = [video.width.max(1) as f32, video.height.max(1) as f32];
        let dst_sz = [dst.width.max(1.0), dst.height.max(1.0)];

        match params.mode {
            DisplayModeId::LightCrt if self.shaders.crt.id != 0 => unsafe {
                set_vec2(self.shaders.crt, self.shaders.crt_src_size, src_sz);
                set_vec2(self.shaders.crt, self.shaders.crt_dst_size, dst_sz);
                ffi::BeginShaderMode(self.shaders.crt);
                ffi::DrawTexturePro(self.cur_frame.tex, src, dst, origin, 0.0, white);
                ffi::EndShaderMode();
            },
            DisplayModeId::GbMicroRelief if self.shaders.gb_glass.id != 0 => unsafe {
                let pal = gb_palette_colors(params.gb_palette);
                set_vec2(self.shaders.gb_glass, self.shaders.gb_src_size, src_sz);
                for (i, shade) in pal.shades.iter().enumerate() {
                    set_vec4(
                        self.shaders.gb_glass,
                        self.shaders.gb_pal[i],
                        [shade[0], shade[1], shade[2], 1.0],
                    );
                }
                let ghost = if params.lcd_ghosting { 0.28f32 } else { 0.0f32 };
                set_f32(self.shaders.gb_glass, self.shaders.gb_ghost_mix, ghost);
                set_f32(
                    self.shaders.gb_glass,
                    self.shaders.gb_apply_dmg_pal,
                    if params.gb_is_dmg { 1.0 } else { 0.0 },
                );
                ffi::BeginShaderMode(self.shaders.gb_glass);
                if self.prev_frame.tex.id != 0 && self.shaders.gb_prev_tex >= 0 {
                    ffi::SetShaderValueTexture(
                        self.shaders.gb_glass,
                        self.shaders.gb_prev_tex,
                        self.prev_frame.tex,
                    );
                }
                ffi::DrawTexturePro(self.cur_frame.tex, src, dst, origin, 0.0, white);
                ffi::EndShaderMode();
            },
            DisplayModeId::GbaLcd if self.shaders.gba_lcd.id != 0 => unsafe {
                set_vec2(self.shaders.gba_lcd, self.shaders.gba_src_size, src_sz);
                let ghost = if params.lcd_ghosting { 0.34f32 } else { 0.0f32 };
                set_f32(self.shaders.gba_lcd, self.shaders.gba_ghost_mix, ghost);
                ffi::BeginShaderMode(self.shaders.gba_lcd);
                if self.prev_frame.tex.id != 0 && self.shaders.gba_prev_tex >= 0 {
                    ffi::SetShaderValueTexture(
                        self.shaders.gba_lcd,
                        self.shaders.gba_prev_tex,
                        self.prev_frame.tex,
                    );
                }
                ffi::DrawTexturePro(self.cur_frame.tex, src, dst, origin, 0.0, white);
                ffi::EndShaderMode();
            },
            _ => unsafe {
                // Sharp Pixel (and automatic fallback for HD-2D Mode 7 frames)
                ffi::DrawTexturePro(self.cur_frame.tex, src, dst, origin, 0.0, white);
            },
        }
        self.last_draw_calls = 1;
    }

    fn draw_hd2d(&mut self, layers: &LayerFrame, dst: ffi::Rectangle, params: RenderParams) {
        let white = ffi::Color { r: 255, g: 255, b: 255, a: 255 };
        let origin = ffi::Vector2 { x: 0.0, y: 0.0 };
        let sh = self.shaders.hd2d;
        let depth_mul = params.hd2d_depth.clamp(0.0, 1.8) * self.hd2d_blend;
        let color_mode = match params.core {
            CoreId::Mgba => 1.0f32,
            CoreId::Gambatte if params.gb_is_dmg => 2.0f32,
            _ => 0.0f32,
        };

        // Clip strictly to the game viewport so tilted layers never spill into bezel.
        unsafe {
            ffi::BeginScissorMode(
                dst.x as i32,
                dst.y as i32,
                dst.width as i32,
                dst.height as i32,
            );
            set_vec2(sh, self.shaders.hd2d_tilt, [self.tilt.0, self.tilt.1]);
            set_f32(sh, self.shaders.hd2d_color_mode, color_mode);
            if params.core == CoreId::Gambatte && params.gb_is_dmg {
                let pal = gb_palette_colors(params.gb_palette);
                for (i, shade) in pal.shades.iter().enumerate() {
                    set_vec4(sh, self.shaders.hd2d_pal[i], [shade[0], shade[1], shade[2], 1.0]);
                }
            }
            ffi::BeginShaderMode(sh);
        }

        let active_count = layers
            .slices
            .iter()
            .take(MAX_LAYERS)
            .enumerate()
            .filter(|(i, _)| self.layer_slots[*i].tex.id != 0)
            .count();
        let planned_shadows = plan_hd2d_shadows(
            &layers.slices[..layers.slices.len().min(MAX_LAYERS)],
            depth_mul,
        );
        let mut remaining_shadows = MAX_HD2D_DRAW_CALLS.saturating_sub(active_count);

        let mut draws = 0u32;
        for (i, slice) in layers.slices.iter().take(MAX_LAYERS).enumerate() {
            let slot = &self.layer_slots[i];
            if slot.tex.id == 0 {
                continue;
            }
            let src = ffi::Rectangle {
                x: 0.0,
                y: 0.0,
                width: slot.w as f32,
                height: slot.h as f32,
            };
            let src_sz = [slot.w.max(1) as f32, slot.h.max(1) as f32];
            let z = slice.depth_hint * depth_mul;

            unsafe {
                set_vec2(sh, self.shaders.hd2d_src_size, src_sz);
                set_f32(sh, self.shaders.hd2d_depth, z);

                // Pass A: Soft cast shadow onto lower layers within the 8-draw-call budget.
                if planned_shadows[i] && remaining_shadows > 0 {
                    let spread = (0.010 + z.max(0.0) * 0.016).min(0.028);
                    let shadow_uv = [
                        self.light_dir.0 * spread,
                        self.light_dir.1 * spread,
                    ];
                    set_vec2(sh, self.shaders.hd2d_shadow_offset, shadow_uv);
                    set_f32(sh, self.shaders.hd2d_pass_mode, 1.0);
                    ffi::DrawTexturePro(slot.tex, src, dst, origin, 0.0, white);
                    ffi::rlDrawRenderBatchActive();
                    draws += 1;
                    remaining_shadows -= 1;
                }

                // Pass B: The layer itself.
                let pass_mode = match slice.kind {
                    LayerKind::BgFar => 0.0f32,
                    LayerKind::Hud => 3.0f32,
                    _ => 2.0f32,
                };
                set_f32(sh, self.shaders.hd2d_pass_mode, pass_mode);
                ffi::DrawTexturePro(slot.tex, src, dst, origin, 0.0, white);
                ffi::rlDrawRenderBatchActive();
                draws += 1;
            }
        }
        debug_assert!(draws as usize <= MAX_HD2D_DRAW_CALLS);

        unsafe {
            ffi::EndShaderMode();
            ffi::EndScissorMode();
        }
        self.last_draw_calls = draws;
    }
}

unsafe fn set_f32(sh: ffi::Shader, loc: i32, v: f32) {
    if loc >= 0 {
        unsafe {
            ffi::SetShaderValue(
                sh,
                loc,
                (&v as *const f32) as *const c_void,
                ffi::ShaderUniformDataType::SHADER_UNIFORM_FLOAT as i32,
            );
        }
    }
}

unsafe fn set_vec2(sh: ffi::Shader, loc: i32, v: [f32; 2]) {
    if loc >= 0 {
        unsafe {
            ffi::SetShaderValue(
                sh,
                loc,
                v.as_ptr() as *const c_void,
                ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC2 as i32,
            );
        }
    }
}

unsafe fn set_vec4(sh: ffi::Shader, loc: i32, v: [f32; 4]) {
    if loc >= 0 {
        unsafe {
            ffi::SetShaderValue(
                sh,
                loc,
                v.as_ptr() as *const c_void,
                ffi::ShaderUniformDataType::SHADER_UNIFORM_VEC4 as i32,
            );
        }
    }
}

impl Drop for StageRenderer {
    fn drop(&mut self) {
        self.cur_frame.unload();
        self.prev_frame.unload();
        for s in &mut self.layer_slots {
            s.unload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rag_core::LayerSlice;

    fn mk_slice(kind: LayerKind, cast_shadow: bool) -> LayerSlice {
        LayerSlice {
            kind,
            width: 16,
            height: 16,
            depth_hint: 0.2,
            cast_shadow,
            rgba: vec![255; 16 * 16 * 4],
        }
    }

    #[test]
    fn six_layer_hd2d_stays_within_eight_draw_calls() {
        let slices = vec![
            mk_slice(LayerKind::BgFar, false),
            mk_slice(LayerKind::SprBack, false),
            mk_slice(LayerKind::BgMid, true),
            mk_slice(LayerKind::BgNear, true),
            mk_slice(LayerKind::SprFront, true),
            mk_slice(LayerKind::Hud, false),
        ];
        let shadows = plan_hd2d_shadows(&slices, 1.0);
        let shadow_count = shadows.iter().filter(|&&b| b).count();
        let total_draws = slices.len() + shadow_count;
        assert!(total_draws <= MAX_HD2D_DRAW_CALLS, "expected <= 8 draws, got {total_draws}");
        assert_eq!(shadow_count, 2);
        // SprFront and BgNear keep their shadows; BgMid yields to stay within 8 draw calls.
        assert!(shadows[4], "SprFront should retain cast shadow");
        assert!(shadows[3], "BgNear should retain cast shadow");
        assert!(!shadows[2], "BgMid shadow must be budgeted away in 6-layer scenes");
    }
}
