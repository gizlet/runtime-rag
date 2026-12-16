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
/// 4-slot texture ring prevents synchronous Panfrost pipeline stalls on 8-buffer GBM
/// (2–3 frames in flight on Mali-G31) when uploading new emulator video/layer frames.
/// WebGL2 uses a 2-slot ring (enough for LCD ghosting `prev_tex`) to minimize browser VRAM.
#[cfg(not(target_os = "emscripten"))]
const TEX_RING: usize = 4;
#[cfg(target_os = "emscripten")]
const TEX_RING: usize = 2;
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
    tex: [ffi::Texture2D; TEX_RING],
    head: usize,
    uploads: u64,
    w: u32,
    h: u32,
    bilinear: bool,
    /// Inclusive vertical row bounds `(y_min, y_max)` of visible (alpha > 0) pixels in the
    /// current frame; `None` means the slice is completely transparent and can skip drawing.
    active_y: Option<(u32, u32)>,
    /// Last uploaded RGBA fingerprint when `dedup` is enabled (skips unchanged static layers).
    last_hash: Option<u64>,
}

impl Default for TexSlot {
    fn default() -> Self {
        let empty = ffi::Texture2D { id: 0, width: 0, height: 0, mipmaps: 0, format: 0 };
        Self {
            tex: [empty; TEX_RING],
            head: 0,
            uploads: 0,
            w: 0,
            h: 0,
            bilinear: false,
            active_y: None,
            last_hash: None,
        }
    }
}

/// Fast two-lane 64-bit RGBA fingerprint to skip redundant Panfrost `glTexSubImage2D` swizzles
/// on static HD-2D layers (e.g. solid sky backdrop and unchanged HUD status bars).
fn hash_rgba(rgba: &[u8]) -> u64 {
    let mut h0: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h1: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut chunks = rgba.chunks_exact(16);
    for c in &mut chunks {
        let a = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        let b = u64::from_le_bytes([c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]]);
        h0 = (h0 ^ a).wrapping_mul(0x0100_0000_01b3);
        h1 = (h1 ^ b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    for &b in chunks.remainder() {
        h0 = (h0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    h0 ^ h1.rotate_left(31) ^ (rgba.len() as u64)
}

fn row_has_visible_pixel(row: &[u8]) -> bool {
    let mut chunks = row.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        if (w & 0xFF00_0000_FF00_0000) != 0 {
            return true;
        }
    }
    for px in chunks.remainder().chunks_exact(4) {
        if px[3] != 0 {
            return true;
        }
    }
    false
}

/// Find the tight inclusive vertical row bounds `[y_min, y_max]` containing at least one pixel
/// with non-zero alpha, or `None` if the slice is completely transparent.
pub(crate) fn compute_active_y(w: u32, h: u32, rgba: &[u8]) -> Option<(u32, u32)> {
    let row_bytes = (w as usize).checked_mul(4)?;
    if row_bytes == 0 || h == 0 || rgba.len() < row_bytes * (h as usize) {
        return None;
    }
    let mut y_min = None;
    for y in 0..h as usize {
        let off = y * row_bytes;
        if row_has_visible_pixel(&rgba[off..off + row_bytes]) {
            y_min = Some(y as u32);
            break;
        }
    }
    let y_min = y_min?;
    let mut y_max = y_min;
    for y in (y_min as usize..h as usize).rev() {
        let off = y * row_bytes;
        if row_has_visible_pixel(&rgba[off..off + row_bytes]) {
            y_max = y as u32;
            break;
        }
    }
    Some((y_min, y_max))
}

/// Map tight texture-space row bounds `(y_min, y_max)` into the matching screen-space vertical
/// UV band `[v0, v1]` for `HD2D_LAYER_BODY`, accounting for zoom, vertical tilt parallax, and
/// optional shadow offset so GPU fillrate skips empty transparent bands cleanly.
pub(crate) fn screen_v_band(
    active_y: (u32, u32),
    h: u32,
    depth: f32,
    tilt_y: f32,
    shadow_off_y: f32,
    is_hud: bool,
) -> Option<(f32, f32)> {
    if h == 0 {
        return None;
    }
    let hf = h as f32;
    let v_tex0 = ((active_y.0 as f32) - 2.0) / hf;
    let v_tex1 = ((active_y.1 as f32) + 3.0) / hf;
    let (v0, v1) = if is_hud {
        (v_tex0, v_tex1)
    } else {
        let zoom = (1.0 - depth * 0.032).max(0.5);
        let shift = tilt_y * (depth * 0.16) + shadow_off_y;
        (
            0.5 + (v_tex0 - 0.5 + shift) / zoom,
            0.5 + (v_tex1 - 0.5 + shift) / zoom,
        )
    };
    let v0 = v0.clamp(0.0, 1.0);
    let v1 = v1.clamp(0.0, 1.0);
    if v1 <= v0 + 1e-4 {
        None
    } else {
        Some((v0, v1))
    }
}

impl TexSlot {
    fn current_tex(&self) -> ffi::Texture2D {
        self.tex[self.head]
    }

    fn prev_tex(&self) -> ffi::Texture2D {
        if self.uploads >= 2 {
            self.tex[(self.head + TEX_RING - 1) % TEX_RING]
        } else {
            self.tex[self.head]
        }
    }

    fn is_ready(&self) -> bool {
        self.tex[self.head].id != 0
    }

    fn upload(&mut self, w: u32, h: u32, rgba: &[u8], bilinear: bool, dedup: bool) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        let fp = if dedup { Some(hash_rgba(rgba)) } else { None };
        unsafe {
            if self.tex[0].id == 0 || self.w != w || self.h != h {
                self.unload();
                let img = ffi::Image {
                    data: rgba.as_ptr() as *mut c_void,
                    width: w as i32,
                    height: h as i32,
                    mipmaps: 1,
                    format: ffi::PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 as i32,
                };
                let filter = if bilinear {
                    ffi::TextureFilter::TEXTURE_FILTER_BILINEAR
                } else {
                    ffi::TextureFilter::TEXTURE_FILTER_POINT
                };
                for slot in &mut self.tex {
                    *slot = ffi::LoadTextureFromImage(img);
                    if slot.id != 0 {
                        ffi::SetTextureFilter(*slot, filter as i32);
                        ffi::SetTextureWrap(*slot, ffi::TextureWrap::TEXTURE_WRAP_CLAMP as i32);
                    }
                }
                self.w = w;
                self.h = h;
                self.head = 0;
                self.uploads = 1;
                self.bilinear = bilinear;
                self.last_hash = fp;
                return;
            }
            if dedup && self.last_hash == fp {
                self.set_bilinear(bilinear);
                return;
            }
            self.head = (self.head + 1) % TEX_RING;
            let dst = self.tex[self.head];
            if dst.id != 0 {
                ffi::UpdateTexture(dst, rgba.as_ptr() as *const c_void);
            }
            self.uploads = self.uploads.saturating_add(1);
            self.last_hash = fp;
            self.set_bilinear(bilinear);
        }
    }

    fn set_bilinear(&mut self, bilinear: bool) {
        if self.bilinear != bilinear {
            let filter = if bilinear {
                ffi::TextureFilter::TEXTURE_FILTER_BILINEAR
            } else {
                ffi::TextureFilter::TEXTURE_FILTER_POINT
            };
            unsafe {
                for slot in &self.tex {
                    if slot.id != 0 {
                        ffi::SetTextureFilter(*slot, filter as i32);
                    }
                }
            }
            self.bilinear = bilinear;
        }
    }

    fn unload(&mut self) {
        unsafe {
            if ffi::IsWindowReady() {
                for slot in &mut self.tex {
                    if slot.id != 0 {
                        ffi::UnloadTexture(*slot);
                        slot.id = 0;
                    }
                }
            } else {
                for slot in &mut self.tex {
                    slot.id = 0;
                }
            }
        }
        self.head = 0;
        self.uploads = 0;
        self.w = 0;
        self.h = 0;
        self.active_y = None;
        self.last_hash = None;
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

    /// Upload only the textures actually needed by the active render path (`L1` vs `L2 HD-2D`).
    /// Call before `BeginDrawing()` so Panfrost never splits render passes mid-frame.
    pub fn upload(&mut self, video: &VideoFrame, layers: &LayerFrame, core: CoreId, mode: DisplayModeId) {
        let want_hd2d = mode.is_hd2d() && !layers.fallback_2d && !layers.slices.is_empty();
        if want_hd2d {
            if layers.frame_seq != self.last_layer_seq {
                for (i, slice) in layers.slices.iter().take(MAX_LAYERS).enumerate() {
                    let w = slice.width as u32;
                    let h = slice.height as u32;
                    let bounds = if slice.kind == LayerKind::BgFar {
                        if w > 0 && h > 0 { Some((0, h - 1)) } else { None }
                    } else {
                        compute_active_y(w, h, &slice.rgba)
                    };
                    if bounds.is_some() {
                        // NES & GB/GBC layers have binary alpha (0 or 255), so hardware bilinear
                        // + sharpUv + un-premultiply gives shimmer-free edges and smooth shadows.
                        // GBA layers carry straight semi-transparent alpha (BLDALPHA), so retain
                        // point sampling on non-BgFar layers to prevent dark transparent fringes.
                        let bilinear = core != CoreId::Mgba || slice.kind == LayerKind::BgFar;
                        // Assign `active_y` AFTER `upload()` because initial allocation calls `unload()`.
                        self.layer_slots[i].upload(w, h, &slice.rgba, bilinear, true);
                    }
                    self.layer_slots[i].active_y = bounds;
                }
                for slot in self.layer_slots.iter_mut().skip(layers.slices.len().min(MAX_LAYERS)) {
                    slot.active_y = None;
                }
                self.last_layer_seq = layers.frame_seq;
            }
        } else {
            // SharpPixel & LightCrt sample through hardware bilinear (anti-shimmer sharp-bilinear
            // and curved scanlines); LCD dot-matrix shaders keep crisp point sampling.
            let bilinear = matches!(
                mode,
                DisplayModeId::SharpPixel | DisplayModeId::LightCrt
            ) || mode.is_hd2d();
            if video.frame_seq != self.last_video_seq && video.width > 0 && video.height > 0 {
                self.cur_frame
                    .upload(video.width, video.height, &video.rgba, bilinear, false);
                self.last_video_seq = video.frame_seq;
            } else if self.cur_frame.is_ready() {
                self.cur_frame.set_bilinear(bilinear);
            }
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
        } else if self.cur_frame.is_ready() {
            self.draw_l1(video, dst, params);
        }
    }

    fn draw_l1(&mut self, video: &VideoFrame, dst: ffi::Rectangle, params: RenderParams) {
        let cur_tex = self.cur_frame.current_tex();
        let prev_tex = self.cur_frame.prev_tex();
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

        // Opaque full-frame quad: disable color blending to halve Mali-G31 ROP bandwidth.
        unsafe { ffi::rlDisableColorBlend() };
        match params.mode {
            DisplayModeId::LightCrt if self.shaders.crt.id != 0 => unsafe {
                set_vec2(self.shaders.crt, self.shaders.crt_src_size, src_sz);
                set_vec2(self.shaders.crt, self.shaders.crt_dst_size, dst_sz);
                ffi::BeginShaderMode(self.shaders.crt);
                ffi::DrawTexturePro(cur_tex, src, dst, origin, 0.0, white);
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
                if prev_tex.id != 0 && self.shaders.gb_prev_tex >= 0 {
                    ffi::SetShaderValueTexture(
                        self.shaders.gb_glass,
                        self.shaders.gb_prev_tex,
                        prev_tex,
                    );
                }
                ffi::DrawTexturePro(cur_tex, src, dst, origin, 0.0, white);
                ffi::EndShaderMode();
            },
            DisplayModeId::GbaLcd if self.shaders.gba_lcd.id != 0 => unsafe {
                set_vec2(self.shaders.gba_lcd, self.shaders.gba_src_size, src_sz);
                let ghost = if params.lcd_ghosting { 0.34f32 } else { 0.0f32 };
                set_f32(self.shaders.gba_lcd, self.shaders.gba_ghost_mix, ghost);
                ffi::BeginShaderMode(self.shaders.gba_lcd);
                if prev_tex.id != 0 && self.shaders.gba_prev_tex >= 0 {
                    ffi::SetShaderValueTexture(
                        self.shaders.gba_lcd,
                        self.shaders.gba_prev_tex,
                        prev_tex,
                    );
                }
                ffi::DrawTexturePro(cur_tex, src, dst, origin, 0.0, white);
                ffi::EndShaderMode();
            },
            _ => unsafe {
                // Sharp Pixel (and automatic fallback for HD-2D Mode 7 frames):
                // anti-shimmer sharp-bilinear keeps pixels razor-crisp with zero scroll shimmer.
                if self.shaders.sharp.id != 0 {
                    set_vec2(self.shaders.sharp, self.shaders.sharp_src_size, src_sz);
                    set_vec2(self.shaders.sharp, self.shaders.sharp_dst_size, dst_sz);
                    ffi::BeginShaderMode(self.shaders.sharp);
                    ffi::DrawTexturePro(cur_tex, src, dst, origin, 0.0, white);
                    ffi::EndShaderMode();
                } else {
                    ffi::DrawTexturePro(cur_tex, src, dst, origin, 0.0, white);
                }
            },
        }
        unsafe {
            ffi::rlDrawRenderBatchActive();
            ffi::rlEnableColorBlend();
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
        let dst_sz = [dst.width.max(1.0), dst.height.max(1.0)];
        unsafe {
            ffi::BeginScissorMode(
                dst.x as i32,
                dst.y as i32,
                dst.width as i32,
                dst.height as i32,
            );
            set_vec2(sh, self.shaders.hd2d_dst_size, dst_sz);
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
            .filter(|(i, _)| self.layer_slots[*i].is_ready() && self.layer_slots[*i].active_y.is_some())
            .count();
        let planned_shadows = plan_hd2d_shadows(
            &layers.slices[..layers.slices.len().min(MAX_LAYERS)],
            depth_mul,
        );
        let mut remaining_shadows = MAX_HD2D_DRAW_CALLS.saturating_sub(active_count);

        let mut draws = 0u32;
        for (i, slice) in layers.slices.iter().take(MAX_LAYERS).enumerate() {
            let slot = &self.layer_slots[i];
            let Some(active_y) = slot.active_y else {
                continue;
            };
            if !slot.is_ready() {
                continue;
            }
            let tex = slot.current_tex();
            let src_sz = [slot.w.max(1) as f32, slot.h.max(1) as f32];
            let z = slice.depth_hint * depth_mul;
            let is_hud = slice.kind == LayerKind::Hud;

            unsafe {
                set_vec2(sh, self.shaders.hd2d_src_size, src_sz);
                set_f32(sh, self.shaders.hd2d_depth, z);

                // Pass A: Cast shadow onto lower layers within the 8-draw-call budget.
                if planned_shadows[i] && remaining_shadows > 0 {
                    let spread = (0.010 + z.max(0.0) * 0.016).min(0.028);
                    let shadow_uv = [
                        self.light_dir.0 * spread,
                        self.light_dir.1 * spread,
                    ];
                    if let Some((v0, v1)) =
                        screen_v_band(active_y, slot.h, z, self.tilt.1, shadow_uv[1], false)
                    {
                        let src_sub = ffi::Rectangle {
                            x: 0.0,
                            y: v0 * (slot.h as f32),
                            width: slot.w as f32,
                            height: (v1 - v0) * (slot.h as f32),
                        };
                        let dst_sub = ffi::Rectangle {
                            x: dst.x,
                            y: dst.y + v0 * dst.height,
                            width: dst.width,
                            height: (v1 - v0) * dst.height,
                        };
                        set_vec2(sh, self.shaders.hd2d_shadow_offset, shadow_uv);
                        set_f32(sh, self.shaders.hd2d_pass_mode, 1.0);
                        ffi::DrawTexturePro(tex, src_sub, dst_sub, origin, 0.0, white);
                        ffi::rlDrawRenderBatchActive();
                        draws += 1;
                        remaining_shadows -= 1;
                    }
                }

                // Pass B: The layer itself (opaque BgFar skips blending to save ROP bandwidth;
                // sparse layers draw only their active vertical screen band to save fillrate).
                let pass_mode = match slice.kind {
                    LayerKind::BgFar => 0.0f32,
                    LayerKind::Hud => 3.0f32,
                    _ => 2.0f32,
                };
                let band = if slice.kind == LayerKind::BgFar {
                    Some((0.0f32, 1.0f32))
                } else {
                    screen_v_band(active_y, slot.h, z, self.tilt.1, 0.0, is_hud)
                };
                if let Some((v0, v1)) = band {
                    let src_sub = ffi::Rectangle {
                        x: 0.0,
                        y: v0 * (slot.h as f32),
                        width: slot.w as f32,
                        height: (v1 - v0) * (slot.h as f32),
                    };
                    let dst_sub = ffi::Rectangle {
                        x: dst.x,
                        y: dst.y + v0 * dst.height,
                        width: dst.width,
                        height: (v1 - v0) * dst.height,
                    };
                    if slice.kind == LayerKind::BgFar {
                        ffi::rlDisableColorBlend();
                    }
                    set_f32(sh, self.shaders.hd2d_pass_mode, pass_mode);
                    ffi::DrawTexturePro(tex, src_sub, dst_sub, origin, 0.0, white);
                    ffi::rlDrawRenderBatchActive();
                    if slice.kind == LayerKind::BgFar {
                        ffi::rlEnableColorBlend();
                    }
                    draws += 1;
                }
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

    #[test]
    fn compute_active_y_detects_empty_and_tight_bands() {
        let mut rgba = vec![0u8; 16 * 20 * 4];
        assert_eq!(compute_active_y(16, 20, &rgba), None);
        // Paint one pixel on row 3 and one on row 12.
        rgba[(3 * 16 + 7) * 4 + 3] = 255;
        rgba[(12 * 16 + 0) * 4 + 3] = 128;
        assert_eq!(compute_active_y(16, 20, &rgba), Some((3, 12)));
    }

    #[test]
    fn screen_v_band_covers_projected_layer_and_shadow() {
        let band = screen_v_band((100, 120), 240, 0.5, 0.08, 0.015, false).unwrap();
        // Verify inverse of projectLayerUv(v) - shadow_off_y encloses [100/240, 121/240].
        let zoom = 1.0 - 0.5 * 0.032;
        let project = |v: f32| (v - 0.5) * zoom - 0.08 * (0.5 * 0.16) + 0.5 - 0.015;
        assert!(project(band.0) <= 100.0 / 240.0 + 1e-4);
        assert!(project(band.1) >= 121.0 / 240.0 - 1e-4);
    }
}
