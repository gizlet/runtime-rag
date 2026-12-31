//! Unified 4-platform game viewport & Pocket-Museum-class HD-2D 3D Diorama Stage renderer.
//!
//! Renders either:
//! - L1 2D display modes (`SharpPixel`, `LightCrt`, `GbMicroRelief`, `GbaLcd`) in 1 draw call, or
//! - L2 HD-2D Layered 3D Diorama Theater (`Hd2dStatic`, `Hd2dDynamic`) from `LayerFrame` slices
//!   using hardware 3D perspective planes (`BeginMode3D`), creamy multi-tap Gaussian DOF + aerial
//!   perspective haze on `BgFar`, silky feathered penumbra shadows resting physically on receiver
//!   Z planes, interactive Right-Stick 3D orbit + 360° shadow swing, 5 camera angle presets,
//!   and flat-locked 2D HUD — staying within ≤ 8 game layer draw calls for RK3326 Mali-G31 60 FPS.

use crate::presets::{amber_palette_colors, gb_palette_colors};
use crate::shaders::ShaderBank;
use rag_core::{
    AspectMode, CoreId, DisplayModeId, GbPaletteId, Hd2dViewPreset, LayerFrame, LayerKind,
    VideoFrame,
};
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

const CAM_DISTANCE: f32 = 3.2;
const CAM_FOVY_DEG: f32 = 36.0;

/// Plan which layer slices emit a cast-shadow pass while strictly keeping total HD-2D
/// game draw calls (`active_layers + active_shadows + reserve_draws`) at or below
/// `MAX_HD2D_DRAW_CALLS` (8), where `reserve_draws` accounts for WideStage backing + rim quads.
pub fn plan_hd2d_shadows(
    slices: &[rag_core::LayerSlice],
    depth_mul: f32,
    reserve_draws: usize,
) -> [bool; MAX_LAYERS] {
    let mut emit_shadow = [false; MAX_LAYERS];
    let count = slices.len().min(MAX_LAYERS);
    if depth_mul <= 0.05 || count + reserve_draws >= MAX_HD2D_DRAW_CALLS {
        return emit_shadow;
    }
    let mut shadow_budget = MAX_HD2D_DRAW_CALLS - (count + reserve_draws);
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

const MAX_BANDS: usize = 4;
const MIN_EMPTY_GAP_ROWS: u32 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ActiveBands {
    pub bands: [(u32, u32); MAX_BANDS],
    pub count: usize,
}

impl ActiveBands {
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn full(h: u32) -> Self {
        if h == 0 {
            return Self::default();
        }
        let mut out = Self::default();
        out.bands[0] = (0, h - 1);
        out.count = 1;
        out
    }

    /// Convert raw inclusive row bands into non-overlapping padded UV `[v0, v1]` strips so
    /// alpha-blended shadow/layer quads never double-blend across close bands.
    pub(crate) fn padded_uv_bands(&self, h: u32, pad_px: f32) -> ([(f32, f32); MAX_BANDS], usize) {
        let mut out = [(0.0f32, 0.0f32); MAX_BANDS];
        if h == 0 || self.count == 0 {
            return (out, 0);
        }
        let hf = h as f32;
        let mut n = 0usize;
        for &(y0, y1) in &self.bands[..self.count] {
            let v0 = ((y0 as f32) - pad_px).clamp(0.0, hf) / hf;
            let v1 = ((y1 as f32) + 1.0 + pad_px).clamp(0.0, hf) / hf;
            if v1 <= v0 + 1e-4 {
                continue;
            }
            if n > 0 && v0 <= out[n - 1].1 + 1e-4 {
                out[n - 1].1 = out[n - 1].1.max(v1);
            } else {
                out[n] = (v0, v1);
                n += 1;
            }
        }
        (out, n)
    }
}

struct TexSlot {
    tex: [ffi::Texture2D; TEX_RING],
    head: usize,
    uploads: u64,
    w: u32,
    h: u32,
    bilinear: bool,
    /// Disjoint vertical row bands containing visible (alpha > 0) pixels, skipping wide
    /// empty sky gaps (≥ 20 rows) so Mali-G31 never shades transparent middle bands.
    active_bands: ActiveBands,
    /// True when every pixel in the uploaded slice is identical (e.g. solid NES/GBC sky),
    /// letting `BgFar` skip the 5-tap DOF kernel in favor of a single-tap studio lighting pass.
    is_uniform: bool,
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
            active_bands: ActiveBands::default(),
            is_uniform: false,
            last_hash: None,
        }
    }
}

/// Branch-free 64-bit RGBA fingerprint (no inner-loop branches for Cortex-A35 pipeline throughput).
fn hash_rgba_fast(rgba: &[u8]) -> u64 {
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

/// Fast uniform-color check (called ONLY when `BgFar` hash changes — near-zero steady-state cost!).
pub(crate) fn is_uniform_rgba(rgba: &[u8]) -> bool {
    if rgba.len() < 4 {
        return true;
    }
    let first_px = u32::from_le_bytes([rgba[0], rgba[1], rgba[2], rgba[3]]);
    let first_pair = u64::from(first_px) | (u64::from(first_px) << 32);
    let mut chunks = rgba.chunks_exact(16);
    for c in &mut chunks {
        let a = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        let b = u64::from_le_bytes([c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]]);
        if a != first_pair || b != first_pair {
            return false;
        }
    }
    for px in chunks.remainder().chunks_exact(4) {
        if u32::from_le_bytes([px[0], px[1], px[2], px[3]]) != first_px {
            return false;
        }
    }
    true
}

/// Single-pass branch-free inner-loop analyzer for sparse transparent layers (`BgMid`/`SprFront`/`Hud`):
/// computes 64-bit hash AND disjoint active row bands (skipping empty sky gaps ≥ 20 rows)
/// with ZERO branches inside the 16-byte loop (only 1 branch per row!).
pub(crate) fn analyze_sparse_rgba(w: u32, h: u32, rgba: &[u8]) -> (u64, ActiveBands) {
    let mut h0: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h1: u64 = 0x9e37_79b9_7f4a_7c15;
    let row_bytes = (w as usize).saturating_mul(4);
    if row_bytes == 0 || h == 0 || rgba.len() < row_bytes * (h as usize) {
        return (h0 ^ (rgba.len() as u64), ActiveBands::default());
    }

    let mut bands = ActiveBands::default();
    for y in 0..h as usize {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        let mut alpha_or = 0u64;
        let mut chunks = row.chunks_exact(16);
        for c in &mut chunks {
            let a = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
            let b = u64::from_le_bytes([c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]]);
            alpha_or |= a | b;
            h0 = (h0 ^ a).wrapping_mul(0x0100_0000_01b3);
            h1 = (h1 ^ b).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        let rem = chunks.remainder();
        let mut rem_vis = false;
        for px in rem.chunks_exact(4) {
            if px[3] != 0 {
                rem_vis = true;
            }
        }
        for &b in rem {
            h0 = (h0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }

        if (alpha_or & 0xFF00_0000_FF00_0000) != 0 || rem_vis {
            let yu = y as u32;
            if bands.count == 0 {
                bands.bands[0] = (yu, yu);
                bands.count = 1;
            } else {
                let last = bands.count - 1;
                if yu <= bands.bands[last].1 + MIN_EMPTY_GAP_ROWS || bands.count == MAX_BANDS {
                    bands.bands[last].1 = yu;
                } else {
                    bands.bands[bands.count] = (yu, yu);
                    bands.count += 1;
                }
            }
        }
    }

    (h0 ^ h1.rotate_left(31) ^ (rgba.len() as u64), bands)
}

/// Clip a shifted 3D plane quad `[x0..x1] × [y_bot..y_top]` (with matching UVs) strictly inside
/// optional card bounds `[-clip_w..+clip_w] × [-clip_h..+clip_h]`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn clip_quad_to_bounds(
    x0: f32,
    x1: f32,
    y_bot: f32,
    y_top: f32,
    u0: f32,
    u1: f32,
    v_top: f32,
    v_bot: f32,
    clip: Option<(f32, f32)>,
) -> Option<(f32, f32, f32, f32, f32, f32, f32, f32)> {
    let Some((cw, ch)) = clip else {
        return Some((x0, x1, y_bot, y_top, u0, u1, v_top, v_bot));
    };
    let nx0 = x0.max(-cw);
    let nx1 = x1.min(cw);
    let ny_bot = y_bot.max(-ch);
    let ny_top = y_top.min(ch);
    if nx1 <= nx0 + 1e-5 || ny_top <= ny_bot + 1e-5 {
        return None;
    }
    let dx = (x1 - x0).max(1e-6);
    let dy = (y_top - y_bot).max(1e-6);
    let nu0 = u0 + (u1 - u0) * ((nx0 - x0) / dx);
    let nu1 = u0 + (u1 - u0) * ((nx1 - x0) / dx);
    // Note: y_top maps to v_top, y_bot maps to v_bot (v increases downward as y decreases).
    let nv_top = v_top + (v_bot - v_top) * ((y_top - ny_top) / dy);
    let nv_bot = v_top + (v_bot - v_top) * ((y_top - ny_bot) / dy);
    Some((nx0, nx1, ny_bot, ny_top, nu0, nu1, nv_top, nv_bot))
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

    fn upload_with_meta(
        &mut self,
        w: u32,
        h: u32,
        rgba: &[u8],
        bilinear: bool,
        meta: Option<(u64, ActiveBands, bool)>,
    ) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            self.active_bands = ActiveBands::default();
            return;
        }
        let (fp, bands, check_uniform) = match meta {
            Some((h, b, cu)) => (Some(h), b, cu),
            None => (None, ActiveBands::full(h), false),
        };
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
                self.is_uniform = check_uniform && is_uniform_rgba(rgba);
                self.active_bands = bands;
                self.last_hash = fp;
                return;
            }
            if fp.is_some() && self.last_hash == fp {
                self.active_bands = bands;
                self.set_bilinear(bilinear);
                return;
            }
            // Full-texture UpdateTexture triggers Panfrost's zero-readback orphan fast path!
            self.head = (self.head + 1) % TEX_RING;
            let dst = self.tex[self.head];
            if dst.id != 0 {
                ffi::UpdateTexture(dst, rgba.as_ptr() as *const c_void);
            }
            self.uploads = self.uploads.saturating_add(1);
            self.is_uniform = check_uniform && is_uniform_rgba(rgba);
            self.active_bands = bands;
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
        self.active_bands = ActiveBands::default();
        self.is_uniform = false;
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
    pub hd2d_view: Hd2dViewPreset,
    pub lcd_ghosting: bool,
    pub aspect_ratio: f32,
    pub aspect_mode: AspectMode,
    /// Fallback source pixel dimensions before textures are uploaded.
    pub source_size: (u32, u32),
    /// Directional input in `[-1, 1]` driving gentle damped HD-2D virtual camera follow.
    pub move_input: (f32, f32),
    /// Right-stick (or desktop mouse pointer) vector in `[-1, 1]` orbiting the 3D diorama camera
    /// and swinging 360° dynamic shadows simultaneously.
    pub light_input: Option<(f32, f32)>,
    /// True while paused on the Visuals tab so `Auto` view holds a subtle 3D showcase angle
    /// and dragging the HD-2D Depth slider shows immediate parallax + DOF feedback on the left.
    pub menu_preview_tilt: bool,
    pub dt: f32,
}

pub struct StageRenderer {
    shaders: ShaderBank,
    cur_frame: TexSlot,
    last_video_seq: u64,
    layer_slots: [TexSlot; MAX_LAYERS],
    last_layer_seq: u64,
    /// Smoothed 3D camera yaw (deg), pitch (deg), and zoom scale.
    cam_yaw: f32,
    cam_pitch: f32,
    cam_zoom: f32,
    /// Smoothed light unit vector for 360° cast shadows & gallery lighting.
    light_dir: (f32, f32),
    /// Smoothed subtle 2D tilt for GB optical-glass micro-relief.
    gb_tilt: (f32, f32),
    /// Monotonic time accumulator for gentle Pocket-Museum ambient breathing in Dynamic mode.
    idle_time: f32,
    /// Deterministic override for `--tilt` automated visual captures.
    forced_tilt: Option<(f32, f32)>,
    /// Smoothly blended HD-2D active factor `[0..1]` for seamless Mode 7 fallback.
    hd2d_blend: f32,
    /// Last viewport rectangle drawn on screen.
    pub last_viewport: ffi::Rectangle,
    /// Number of game-layer draw calls issued on the most recent frame.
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
            cam_yaw: 0.0,
            cam_pitch: 0.0,
            cam_zoom: 1.05,
            light_dir: (0.68, 0.73),
            gb_tilt: (0.0, 0.0),
            idle_time: 0.0,
            forced_tilt: None,
            hd2d_blend: 1.0,
            last_viewport: ffi::Rectangle { x: 0.0, y: 0.0, width: 0.0, height: 0.0 },
            last_draw_calls: 0,
        }
    }

    /// Force an instant 3D camera angle (useful for deterministic screenshot captures via `--tilt`).
    pub fn set_tilt_immediate(&mut self, tx: f32, ty: f32) {
        let cx = tx.clamp(-0.30, 0.30);
        let cy = ty.clamp(-0.25, 0.25);
        self.forced_tilt = Some((cx, cy));
        self.cam_yaw = (cx * 80.0).clamp(-24.0, 24.0);
        self.cam_pitch = (cy * 80.0).clamp(-18.0, 18.0);
        let mag = cx.hypot(cy);
        self.cam_zoom = if mag > 0.05 {
            (1.0 - mag * 0.42).clamp(0.86, 0.96)
        } else {
            1.05
        };
        self.gb_tilt = (cx * 4.0, cy * 4.0);
        if mag > 0.05 {
            let (nx, ny) = (cx / mag, cy / mag);
            self.light_dir = (nx, ny);
        } else {
            self.light_dir = (0.68, 0.73);
        }
    }

    /// Whether the HD-2D layered shader compiled successfully on the active GL context.
    pub fn hd2d_shader_ready(&self) -> bool {
        self.shaders.hd2d.id != 0
    }

    fn has_drawable_hd2d_layer(&self, layers: &LayerFrame) -> bool {
        has_drawable_layer_slots(&self.layer_slots, layers.slices.len())
    }

    /// Upload the 2D `VideoFrame` into `self.cur_frame` for L1 rendering or HD-2D fallback.
    pub fn upload_l1_video(&mut self, video: &VideoFrame, mode: DisplayModeId) {
        // SharpPixel & LightCrt sample through hardware bilinear (anti-shimmer sharp-bilinear
        // and curved scanlines); LCD dot-matrix shaders keep crisp point sampling.
        let bilinear = matches!(
            mode,
            DisplayModeId::SharpPixel | DisplayModeId::LightCrt
        ) || mode.is_hd2d();
        if video.frame_seq != self.last_video_seq && video.width > 0 && video.height > 0 {
            self.cur_frame
                .upload_with_meta(video.width, video.height, &video.rgba, bilinear, None);
            self.last_video_seq = video.frame_seq;
        } else if self.cur_frame.is_ready() {
            self.cur_frame.set_bilinear(bilinear);
        }
    }

    /// Upload only the textures actually needed by the active render path (`L1` vs `L2 HD-2D`).
    /// Returns `true` when HD-2D has at least one drawable layer ready; returns `false` when
    /// rendering will use L1 (including fallback when the HD-2D shader is unavailable or all
    /// slices are empty/unready). Call before `BeginDrawing()` so Panfrost never splits render
    /// passes mid-frame.
    pub fn upload(&mut self, video: &VideoFrame, layers: &LayerFrame, core: CoreId, mode: DisplayModeId) -> bool {
        let want_hd2d = mode.is_hd2d()
            && !layers.fallback_2d
            && !layers.slices.is_empty()
            && self.shaders.hd2d.id != 0;
        if want_hd2d {
            if layers.frame_seq != self.last_layer_seq {
                for (i, slice) in layers.slices.iter().take(MAX_LAYERS).enumerate() {
                    let w = slice.width as u32;
                    let h = slice.height as u32;
                    if slice.kind == LayerKind::BgFar {
                        let bands = ActiveBands::full(h);
                        if !bands.is_empty() {
                            let fp = hash_rgba_fast(&slice.rgba);
                            self.layer_slots[i].upload_with_meta(
                                w,
                                h,
                                &slice.rgba,
                                true,
                                Some((fp, bands, true)),
                            );
                        } else {
                            self.layer_slots[i].active_bands = ActiveBands::default();
                        }
                    } else {
                        let (fp, bands) = analyze_sparse_rgba(w, h, &slice.rgba);
                        if !bands.is_empty() {
                            // NES & GB/GBC layers have binary alpha (0 or 255), so hardware bilinear
                            // + sharpUv + un-premultiply gives shimmer-free edges and silky soft shadows.
                            // GBA layers carry straight semi-transparent alpha (BLDALPHA), so retain
                            // point sampling on non-BgFar layers to prevent dark transparent fringes.
                            let bilinear = core != CoreId::Mgba;
                            self.layer_slots[i].upload_with_meta(
                                w,
                                h,
                                &slice.rgba,
                                bilinear,
                                Some((fp, bands, false)),
                            );
                        } else {
                            self.layer_slots[i].active_bands = ActiveBands::default();
                        }
                    }
                }
                for slot in self.layer_slots.iter_mut().skip(layers.slices.len().min(MAX_LAYERS)) {
                    slot.active_bands = ActiveBands::default();
                }
                self.last_layer_seq = layers.frame_seq;
            }
            if self.has_drawable_hd2d_layer(layers) {
                return true;
            }
        }
        self.upload_l1_video(video, mode);
        false
    }

    /// Fit `aspect` centered inside `(avail_w, avail_h)` within `(screen_w, screen_h)`.
    fn fit_aspect_rect(
        screen_w: f32,
        screen_h: f32,
        avail_w: f32,
        avail_h: f32,
        aspect: f32,
    ) -> ffi::Rectangle {
        let aspect = if aspect.is_finite() && aspect > 0.05 {
            aspect
        } else {
            4.0 / 3.0
        };
        let max_w = avail_w.min(screen_w).floor().max(1.0);
        let max_h = avail_h.min(screen_h).floor().max(1.0);
        let screen_aspect = max_w / max_h;
        let (w, h) = if screen_aspect > aspect {
            ((max_h * aspect).round().clamp(1.0, max_w), max_h)
        } else {
            (max_w, (max_w / aspect).round().clamp(1.0, max_h))
        };
        ffi::Rectangle {
            x: ((screen_w - w) * 0.5).floor().max(0.0),
            y: ((screen_h - h) * 0.5).floor().max(0.0),
            width: w,
            height: h,
        }
    }

    /// Compute the centered destination viewport rectangle inside the screen for `aspect_mode`.
    ///
    /// Single source of truth consumed by L1 shaders, L2 HD-2D 3D stage + scissor + flat HUD,
    /// visual Rewind Timeline preview, and desktop pointer-to-light coordinate mapping.
    pub fn compute_viewport(
        screen_w: f32,
        screen_h: f32,
        native_aspect: f32,
        source_size: (u32, u32),
        aspect_mode: AspectMode,
        pad: f32,
    ) -> ffi::Rectangle {
        let screen_w = if screen_w.is_finite() { screen_w.max(1.0) } else { 1.0 };
        let screen_h = if screen_h.is_finite() { screen_h.max(1.0) } else { 1.0 };
        let pad = if pad.is_finite() { pad.max(0.0) } else { 0.0 };
        let avail_w = (screen_w - pad * 2.0).max(1.0);
        let avail_h = (screen_h - pad * 2.0).max(1.0);

        match aspect_mode {
            AspectMode::Native => {
                Self::fit_aspect_rect(screen_w, screen_h, avail_w, avail_h, native_aspect)
            }
            AspectMode::Ratio4x3 => {
                Self::fit_aspect_rect(screen_w, screen_h, avail_w, avail_h, 4.0 / 3.0)
            }
            AspectMode::Full => {
                let w = avail_w.min(screen_w).floor().max(1.0);
                let h = avail_h.min(screen_h).floor().max(1.0);
                ffi::Rectangle {
                    x: ((screen_w - w) * 0.5).floor().max(0.0),
                    y: ((screen_h - h) * 0.5).floor().max(0.0),
                    width: w,
                    height: h,
                }
            }
            AspectMode::Integer => {
                let (sw, sh) = source_size;
                if sw == 0 || sh == 0 {
                    return Self::fit_aspect_rect(
                        screen_w,
                        screen_h,
                        avail_w,
                        avail_h,
                        native_aspect,
                    );
                }
                let src_w = sw as f32;
                let src_h = sh as f32;
                // Quantize pixel aspect ratio to an integer (rx, ry) unit only for strongly
                // anamorphic frames (e.g. SNES 512×224 hi-res, PCE 512×240, MD 320×448 interlace,
                // Atari 2600 160×210 double-wide TIA pixels); standard frames stay (1, 1).
                let (rx, ry) = if native_aspect.is_finite() && native_aspect > 0.05 {
                    let par = native_aspect / (src_w / src_h);
                    if par >= 1.5 {
                        (par.round().clamp(1.0, 4.0), 1.0)
                    } else if par <= 1.0 / 1.5 {
                        (1.0, (1.0 / par).round().clamp(1.0, 4.0))
                    } else {
                        (1.0, 1.0)
                    }
                } else {
                    (1.0, 1.0)
                };
                let max_w = avail_w.min(screen_w).floor().max(1.0);
                let max_h = avail_h.min(screen_h).floor().max(1.0);
                let unit_w = src_w * rx;
                let unit_h = src_h * ry;
                let scale = (max_w / unit_w).floor().min((max_h / unit_h).floor());
                if scale >= 1.0 {
                    let w = unit_w * scale;
                    let h = unit_h * scale;
                    ffi::Rectangle {
                        x: ((screen_w - w) * 0.5).floor().max(0.0),
                        y: ((screen_h - h) * 0.5).floor().max(0.0),
                        width: w,
                        height: h,
                    }
                } else {
                    // Screen is smaller than a 1× integer unit: fall back to aspect-preserving fit
                    // so the viewport never overflows or clips offscreen.
                    Self::fit_aspect_rect(screen_w, screen_h, avail_w, avail_h, native_aspect)
                }
            }
        }
    }

    fn active_source_size(
        &self,
        video: &VideoFrame,
        layers: &LayerFrame,
        can_hd2d: bool,
        fallback_size: (u32, u32),
    ) -> (u32, u32) {
        if can_hd2d {
            let mut best_w = 0u32;
            let mut best_h = 0u32;
            for slice in layers.slices.iter().take(MAX_LAYERS) {
                best_w = best_w.max(u32::from(slice.width));
                best_h = best_h.max(u32::from(slice.height));
            }
            if best_w > 1 && best_h > 1 {
                return (best_w, best_h);
            }
        } else if self.cur_frame.is_ready() && self.cur_frame.w > 0 && self.cur_frame.h > 0 {
            return (self.cur_frame.w, self.cur_frame.h);
        }
        if video.width > 0 && video.height > 0 {
            (video.width, video.height)
        } else {
            fallback_size
        }
    }

    fn update_camera_and_light(&mut self, params: RenderParams) {
        if self.forced_tilt.is_some() {
            return;
        }
        self.idle_time += params.dt;
        let alpha = (params.dt * 8.0).clamp(0.02, 1.0);

        let (base_yaw, base_pitch, base_zoom) = match params.hd2d_view {
            Hd2dViewPreset::Auto => (0.0f32, 0.0f32, 1.05f32),
            // Full-bleed holographic window presets: slightly overscanned so rotating the 3D
            // camera inside the screen window never exposes awkward black corner triangles.
            Hd2dViewPreset::DioramaTop => (0.0, 11.5, 1.14),
            Hd2dViewPreset::Left3d => (-12.5, 4.5, 1.15),
            Hd2dViewPreset::Right3d => (12.5, 4.5, 1.15),
            // Floating miniature 3D shadow-box card inside a dark museum theater stage.
            Hd2dViewPreset::WideStage => (-10.0, 8.5, 0.84),
        };

        let mut target_yaw = base_yaw;
        let mut target_pitch = base_pitch;
        let mut target_zoom = base_zoom;
        let mut target_light = (0.68f32, 0.73f32);
        let mut target_gb_tilt = (0.0f32, 0.0f32);

        let stick = params.light_input.filter(|(x, y)| x.hypot(*y) > 0.14);
        if let Some((lx, ly)) = stick {
            let mag = lx.hypot(ly).min(1.0);
            let (nx, ny) = (lx / mag, ly / mag);
            // Right Stick (or pointer): free 3D camera orbit + full 360° dynamic shadow swing!
            target_yaw += lx * 16.0;
            target_pitch += -ly * 11.0;
            if params.hd2d_view != Hd2dViewPreset::WideStage {
                target_zoom = target_zoom.max((1.06 + mag * 0.12).clamp(1.05, 1.20));
            }
            target_light = (nx, ny);
            target_gb_tilt = (lx, ly);
        } else if params.menu_preview_tilt
            && params.mode.is_hd2d()
            && params.hd2d_view == Hd2dViewPreset::Auto
        {
            // Gentle 3D showcase tilt when adjusting HD-2D sliders in the Visuals drawer so
            // physical layer Z separation responds live alongside bokeh and cast shadows.
            target_yaw += 7.5;
            target_pitch += 3.0;
            target_zoom = target_zoom.max(1.11);
        } else if params.mode == DisplayModeId::Hd2dDynamic {
            let move_mag = params.move_input.0.hypot(params.move_input.1);
            if move_mag > 0.08 {
                // Smooth damped gameplay follow-parallax (lively yet crisp for platforming)
                target_yaw += params.move_input.0 * 6.5;
                target_pitch += -params.move_input.1 * 3.8;
                if params.hd2d_view != Hd2dViewPreset::WideStage {
                    target_zoom = target_zoom.max(1.09);
                }
                let (lx, ly) = (
                    0.66 - params.move_input.0 * 0.28,
                    0.73 - params.move_input.1 * 0.20,
                );
                let l = lx.hypot(ly).max(1e-4);
                target_light = (lx / l, ly / l);
            } else {
                // Subtle Pocket-Museum ambient diorama breath when idle so depth feels alive
                let t = self.idle_time;
                target_yaw += (t * 0.65).sin() * 2.4;
                target_pitch += (t * 0.42).sin() * 1.2;
                let (lx, ly) = (
                    0.66 + (t * 0.55).cos() * 0.24,
                    0.72 + (t * 0.55).sin() * 0.20,
                );
                let l = lx.hypot(ly).max(1e-4);
                target_light = (lx / l, ly / l);
            }
        } else if matches!(
            params.mode,
            DisplayModeId::GbMicroRelief
                | DisplayModeId::RetroGreenLcd
                | DisplayModeId::PocketAmberLcd
        ) {
            let move_mag = params.move_input.0.hypot(params.move_input.1);
            if move_mag > 0.08 {
                target_gb_tilt = (params.move_input.0 * 0.5, params.move_input.1 * 0.5);
                let (lx, ly) = (
                    0.68 - params.move_input.0 * 0.30,
                    0.73 - params.move_input.1 * 0.24,
                );
                let l = lx.hypot(ly).max(1e-4);
                target_light = (lx / l, ly / l);
            }
        }

        self.cam_yaw += (target_yaw.clamp(-24.0, 24.0) - self.cam_yaw) * alpha;
        self.cam_pitch += (target_pitch.clamp(-18.0, 18.0) - self.cam_pitch) * alpha;
        self.cam_zoom += (target_zoom - self.cam_zoom) * alpha;

        let lx = self.light_dir.0 + (target_light.0 - self.light_dir.0) * alpha;
        let ly = self.light_dir.1 + (target_light.1 - self.light_dir.1) * alpha;
        let len = lx.hypot(ly).max(1e-4);
        self.light_dir = (lx / len, ly / len);

        self.gb_tilt.0 += (target_gb_tilt.0 - self.gb_tilt.0) * alpha;
        self.gb_tilt.1 += (target_gb_tilt.1 - self.gb_tilt.1) * alpha;
    }

    /// Draw the current game frame inside the active `BeginDrawing()` pass.
    pub fn draw(&mut self, video: &VideoFrame, layers: &LayerFrame, params: RenderParams) {
        let (sw, sh) = unsafe { (ffi::GetScreenWidth() as f32, ffi::GetScreenHeight() as f32) };
        let can_hd2d = can_render_hd2d(
            params.mode,
            layers,
            self.shaders.hd2d.id != 0,
            &self.layer_slots,
        );
        let src_size = self.active_source_size(video, layers, can_hd2d, params.source_size);
        let dst = Self::compute_viewport(
            sw,
            sh,
            params.aspect_ratio,
            src_size,
            params.aspect_mode,
            0.0,
        );
        self.last_viewport = dst;
        self.last_draw_calls = 0;

        // Deep museum theater backdrop behind the game stage.
        unsafe {
            ffi::ClearBackground(ffi::Color { r: 9, g: 10, b: 17, a: 255 });
        }

        self.update_camera_and_light(params);

        let target_blend = if can_hd2d { 1.0 } else { 0.0 };
        self.hd2d_blend += (target_blend - self.hd2d_blend) * (params.dt * 12.0).clamp(0.15, 1.0);

        if can_hd2d {
            self.draw_hd2d(layers, dst, sw, sh, params);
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
            DisplayModeId::GbMicroRelief
            | DisplayModeId::RetroGreenLcd
            | DisplayModeId::PocketAmberLcd
                if self.shaders.gb_glass.id != 0 =>
            unsafe {
                let (pal, apply_mode) = match params.mode {
                    DisplayModeId::RetroGreenLcd => {
                        (gb_palette_colors(GbPaletteId::DmgGreen), 2.0f32)
                    }
                    DisplayModeId::PocketAmberLcd => (amber_palette_colors(), 2.0f32),
                    _ => (
                        gb_palette_colors(params.gb_palette),
                        if params.gb_is_dmg { 1.0 } else { 0.0 },
                    ),
                };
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
                set_f32(self.shaders.gb_glass, self.shaders.gb_apply_dmg_pal, apply_mode);
                set_vec2(self.shaders.gb_glass, self.shaders.gb_tilt, [self.gb_tilt.0, self.gb_tilt.1]);
                set_vec2(
                    self.shaders.gb_glass,
                    self.shaders.gb_light_dir,
                    [self.light_dir.0, self.light_dir.1],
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

    fn draw_hd2d(
        &mut self,
        layers: &LayerFrame,
        dst: ffi::Rectangle,
        screen_w: f32,
        screen_h: f32,
        params: RenderParams,
    ) {
        let sh = self.shaders.hd2d;
        let depth_mul = params.hd2d_depth.clamp(0.0, 1.8) * self.hd2d_blend;
        let color_mode = match params.core {
            CoreId::Mgba => 1.0f32,
            CoreId::Gambatte if params.gb_is_dmg => 2.0f32,
            _ => 0.0f32,
        };

        let slices = &layers.slices[..layers.slices.len().min(MAX_LAYERS)];
        let has_bg_near = slices
            .iter()
            .enumerate()
            .any(|(i, s)| s.kind == LayerKind::BgNear && !self.layer_slots[i].active_bands.is_empty());

        // Physical Z plane positions in 3D world space (camera at +CAM_DISTANCE looking at origin).
        let z_far = -0.34 * depth_mul;
        let z_spr_back = -0.09 * depth_mul;
        let z_mid = (if has_bg_near { -0.05 } else { 0.00 }) * depth_mul;
        let z_near = 0.11 * depth_mul;
        let z_spr_front = 0.23 * depth_mul;
        let z_hud_3d = 0.27 * depth_mul;

        let layer_z = |kind: LayerKind| -> f32 {
            match kind {
                LayerKind::BgFar => z_far,
                LayerKind::SprBack => z_spr_back,
                LayerKind::BgMid => z_mid,
                LayerKind::BgNear => z_near,
                LayerKind::SprFront => z_spr_front,
                LayerKind::Hud => 0.0,
            }
        };

        // Full-bleed Pocket-Museum look when zoom >= 0.99; floating framed shadow-box card when orbited/wide.
        let full_bleed = self.cam_zoom >= 0.99;
        // Skip redundant glScissor toggles when viewport already fills the entire display (e.g. R36S 640x480 4:3).
        let need_scissor = full_bleed
            && (dst.x > 0.5
                || dst.y > 0.5
                || dst.width < screen_w - 0.5
                || dst.height < screen_h - 0.5);
        let screen_half_h = CAM_DISTANCE * (CAM_FOVY_DEG.to_radians() * 0.5).tan();
        let base_hh = screen_half_h * (dst.height / screen_h.max(1.0)) * self.cam_zoom;
        let base_hw = base_hh * (dst.width / dst.height.max(1.0));
        let dst_sz = [
            (dst.width * self.cam_zoom).max(1.0),
            (dst.height * self.cam_zoom).max(1.0),
        ];

        // Orbiting 3D perspective camera around the diorama center.
        let yaw = self.cam_yaw.to_radians();
        let pitch = self.cam_pitch.to_radians();
        let camera = ffi::Camera3D {
            position: ffi::Vector3 {
                x: CAM_DISTANCE * pitch.cos() * yaw.sin(),
                y: CAM_DISTANCE * pitch.sin(),
                z: CAM_DISTANCE * pitch.cos() * yaw.cos(),
            },
            target: ffi::Vector3 { x: 0.0, y: 0.0, z: 0.0 },
            up: ffi::Vector3 { x: 0.0, y: 1.0, z: 0.0 },
            fovy: CAM_FOVY_DEG,
            projection: ffi::CameraProjection::CAMERA_PERSPECTIVE as i32,
        };

        let active_count = slices
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                self.layer_slots[*i].is_ready() && !self.layer_slots[*i].active_bands.is_empty()
            })
            .count();
        // WideStage shadow-box mode emits 2 extra geometry draws (dark backing plate + brass front rim).
        let reserve_draws = if full_bleed { 0 } else { 2 };
        let planned_shadows = plan_hd2d_shadows(slices, depth_mul, reserve_draws);
        let mut remaining_shadows = MAX_HD2D_DRAW_CALLS.saturating_sub(active_count + reserve_draws);
        let mut draws = 0u32;

        unsafe {
            if need_scissor {
                ffi::BeginScissorMode(
                    dst.x as i32,
                    dst.y as i32,
                    dst.width as i32,
                    dst.height as i32,
                );
            }
            ffi::BeginMode3D(camera);
            ffi::rlDisableDepthTest();
            ffi::rlDisableBackfaceCulling();

            // In WideStage shadow-box mode, draw a recessed dark museum backing plate behind BgFar;
            // the thin brass front bezel is drawn after all layers so nothing protrudes outside it.
            if !full_bleed {
                let z_box = z_far - 0.025;
                let z_sc = ((CAM_DISTANCE - z_box) / CAM_DISTANCE).clamp(0.5, 1.5);
                let bw = base_hw * z_sc;
                let bh = base_hh * z_sc;
                draw_3d_color_quad(bw * 1.020, bh * 1.024, z_box, [14, 16, 26, 248]);
                ffi::rlDrawRenderBatchActive();
                draws += 1;
            }

            set_vec2(sh, self.shaders.hd2d_dst_size, dst_sz);
            set_f32(sh, self.shaders.hd2d_color_mode, color_mode);
            if params.core == CoreId::Gambatte && params.gb_is_dmg {
                let pal = gb_palette_colors(params.gb_palette);
                for (i, shade) in pal.shades.iter().enumerate() {
                    set_vec4(sh, self.shaders.hd2d_pal[i], [shade[0], shade[1], shade[2], 1.0]);
                }
            }
            ffi::BeginShaderMode(sh);
        }

        let mut hud_idx: Option<usize> = None;

        for (i, slice) in slices.iter().enumerate() {
            if slice.kind == LayerKind::Hud {
                hud_idx = Some(i);
                continue;
            }
            let slot = &self.layer_slots[i];
            if !slot.is_ready() || slot.active_bands.is_empty() {
                continue;
            }

            let tex = slot.current_tex();
            let src_sz = [slot.w.max(1) as f32, slot.h.max(1) as f32];
            let z = layer_z(slice.kind);

            unsafe {
                set_vec2(sh, self.shaders.hd2d_src_size, src_sz);
                set_f32(sh, self.shaders.hd2d_depth, z);

                // Pass A: Silky feathered Gaussian penumbra shadow physically resting on the
                // receiver Z plane directly behind this caster layer!
                if planned_shadows[i] && remaining_shadows > 0 {
                    let sh_mul = (depth_mul / 1.35).clamp(0.0, 1.18);
                    let (z_recv, spread_px, blur_px, shadow_alpha) = match slice.kind {
                        LayerKind::BgMid => (
                            z_far + 0.020 * depth_mul,
                            3.3 * depth_mul,
                            1.40,
                            (0.36 * sh_mul).min(0.42),
                        ),
                        LayerKind::BgNear => (
                            z_mid + 0.020 * depth_mul,
                            4.0 * depth_mul,
                            1.45,
                            (0.40 * sh_mul).min(0.48),
                        ),
                        LayerKind::SprFront => (
                            (if has_bg_near { z_near } else { z_mid }) + 0.024 * depth_mul,
                            4.8 * depth_mul,
                            1.50,
                            (0.46 * sh_mul).min(0.54),
                        ),
                        _ => (
                            z_far + 0.014 * depth_mul,
                            2.6 * depth_mul,
                            1.30,
                            (0.30 * sh_mul).min(0.36),
                        ),
                    };
                    let recv_scale = ((CAM_DISTANCE - z_recv) / CAM_DISTANCE).clamp(0.5, 1.5);
                    let rw = base_hw * recv_scale;
                    let rh = base_hh * recv_scale;
                    let off_x = self.light_dir.0 * (spread_px / src_sz[0]) * (2.0 * rw);
                    let off_y = -self.light_dir.1 * (spread_px / src_sz[1]) * (2.0 * rh);
                    let pad_px = blur_px * 2.2 + 2.5;
                    let (uv_bands, uv_n) = slot.active_bands.padded_uv_bands(slot.h, pad_px);
                    if uv_n > 0 {
                        let clip = if full_bleed { None } else { Some((rw, rh)) };
                        let shadow_mode = if slice.kind == LayerKind::BgMid { 1.25 } else { 1.0 };
                        set_f32(sh, self.shaders.hd2d_pass_mode, shadow_mode);
                        set_f32(sh, self.shaders.hd2d_blur, blur_px);
                        set_f32(sh, self.shaders.hd2d_shadow_alpha, shadow_alpha);
                        if draw_3d_layer_bands(
                            tex,
                            rw,
                            rh,
                            z_recv,
                            off_x,
                            off_y,
                            &uv_bands[..uv_n],
                            1.0,
                            clip,
                        ) {
                            draws += 1;
                            remaining_shadows -= 1;
                        }
                    }
                }

                // Pass B: The layer plane itself in 3D space (Z-compensated scale keeps neutral
                // front view 100% pixel-aligned while producing true physical 3D parallax on orbit).
                let z_scale = ((CAM_DISTANCE - z) / CAM_DISTANCE).clamp(0.5, 1.5);
                let hw = base_hw * z_scale;
                let hh = base_hh * z_scale;

                if slice.kind == LayerKind::BgFar {
                    // Scales cleanly from 0 (crisp 2D at depth=0) to creamy 2.65-texel 9-tap bokeh
                    // + cool aerial depth haze at the 1.6x default!
                    let far_blur = if slot.is_uniform || depth_mul <= 0.05 {
                        0.0
                    } else {
                        (1.65 * depth_mul).clamp(0.0, 3.0)
                    };
                    let aerial_haze = if slot.is_uniform || depth_mul <= 0.05 {
                        0.0
                    } else {
                        (0.15 * depth_mul).clamp(0.0, 0.26)
                    };
                    let overscan = if full_bleed { 1.18 } else { 1.0 };
                    ffi::rlDisableColorBlend();
                    set_f32(sh, self.shaders.hd2d_pass_mode, 0.0);
                    set_f32(sh, self.shaders.hd2d_blur, far_blur);
                    set_f32(sh, self.shaders.hd2d_shadow_alpha, aerial_haze);
                    if draw_3d_layer_bands(tex, hw, hh, z, 0.0, 0.0, &[(0.0, 1.0)], overscan, None)
                    {
                        draws += 1;
                    }
                    ffi::rlEnableColorBlend();
                } else {
                    // Distant GBA BgMid behind BgNear receives 3-tier optical soft focus + light mist.
                    let mid_soft =
                        params.core == CoreId::Mgba && slice.kind == LayerKind::BgMid && has_bg_near;
                    let mid_t = if mid_soft {
                        ((depth_mul - 0.20) / 1.40).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let blur_px = if mid_t > 0.05 { mid_t } else { 0.0 };
                    let haze = (0.10 * mid_t).clamp(0.0, 0.11);
                    let (uv_bands, uv_n) = slot.active_bands.padded_uv_bands(slot.h, 2.0);
                    if uv_n > 0 {
                        set_f32(sh, self.shaders.hd2d_pass_mode, 2.0);
                        set_f32(sh, self.shaders.hd2d_blur, blur_px);
                        set_f32(sh, self.shaders.hd2d_shadow_alpha, haze);
                        if draw_3d_layer_bands(
                            tex,
                            hw,
                            hh,
                            z,
                            0.0,
                            0.0,
                            &uv_bands[..uv_n],
                            1.0,
                            None,
                        ) {
                            draws += 1;
                        }
                    }
                }
            }
        }

        // In WideStage shadow-box mode, place HUD cleanly on the front glass plane INSIDE the
        // 3D shadow-box and frame it with a sleek thin warm-brass glass rim!
        if !full_bleed {
            if let Some(i) = hud_idx.take() {
                let slot = &self.layer_slots[i];
                if slot.is_ready() && !slot.active_bands.is_empty() {
                    let (uv_bands, uv_n) = slot.active_bands.padded_uv_bands(slot.h, 1.5);
                    if uv_n > 0 {
                        let tex = slot.current_tex();
                        let src_sz = [slot.w.max(1) as f32, slot.h.max(1) as f32];
                        let z_sc = ((CAM_DISTANCE - z_hud_3d) / CAM_DISTANCE).clamp(0.5, 1.5);
                        let hw = base_hw * z_sc;
                        let hh = base_hh * z_sc;
                        unsafe {
                            set_vec2(sh, self.shaders.hd2d_src_size, src_sz);
                            set_f32(sh, self.shaders.hd2d_depth, 0.0);
                            set_f32(sh, self.shaders.hd2d_pass_mode, 3.0);
                            set_f32(sh, self.shaders.hd2d_blur, 0.0);
                            set_f32(sh, self.shaders.hd2d_shadow_alpha, 0.0);
                            if draw_3d_layer_bands(
                                tex,
                                hw,
                                hh,
                                z_hud_3d,
                                0.0,
                                0.0,
                                &uv_bands[..uv_n],
                                1.0,
                                None,
                            ) {
                                draws += 1;
                            }
                        }
                    }
                }
            }
            unsafe {
                ffi::EndShaderMode();
                // Sleek thin brass glass-box perimeter rim at front glass plane z_hud_3d + 0.01
                let z_rim = z_hud_3d + 0.01;
                let z_sc = ((CAM_DISTANCE - z_rim) / CAM_DISTANCE).clamp(0.5, 1.5);
                let rw = base_hw * z_sc;
                let rh = base_hh * z_sc;
                draw_3d_frame_border(rw, rh, z_rim, 0.014, [235, 184, 84, 185]);
                ffi::rlDrawRenderBatchActive();
                draws += 1;
            }
        } else {
            unsafe {
                ffi::EndShaderMode();
            }
        }

        unsafe {
            ffi::rlEnableBackfaceCulling();
            ffi::rlEnableDepthTest();
            ffi::EndMode3D();
            if need_scissor {
                ffi::EndScissorMode();
            }
        }

        // Pass C: Flat Locked 2D HUD drawn cleanly on the front screen plane (zero tilt/blur/vignette).
        if let Some(i) = hud_idx {
            let slot = &self.layer_slots[i];
            if slot.is_ready() && !slot.active_bands.is_empty() {
                let (uv_bands, uv_n) = slot.active_bands.padded_uv_bands(slot.h, 1.5);
                if uv_n > 0 {
                    let tex = slot.current_tex();
                    let src_sz = [slot.w.max(1) as f32, slot.h.max(1) as f32];
                    let white = ffi::Color { r: 255, g: 255, b: 255, a: 255 };
                    let origin = ffi::Vector2 { x: 0.0, y: 0.0 };
                    unsafe {
                        if need_scissor {
                            ffi::BeginScissorMode(
                                dst.x as i32,
                                dst.y as i32,
                                dst.width as i32,
                                dst.height as i32,
                            );
                        }
                        set_vec2(sh, self.shaders.hd2d_src_size, src_sz);
                        set_vec2(sh, self.shaders.hd2d_dst_size, [dst.width.max(1.0), dst.height.max(1.0)]);
                        set_f32(sh, self.shaders.hd2d_depth, 0.0);
                        set_f32(sh, self.shaders.hd2d_pass_mode, 3.0);
                        set_f32(sh, self.shaders.hd2d_blur, 0.0);
                        set_f32(sh, self.shaders.hd2d_shadow_alpha, 0.0);
                        ffi::BeginShaderMode(sh);
                        for &(v0, v1) in &uv_bands[..uv_n] {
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
                            ffi::DrawTexturePro(tex, src_sub, dst_sub, origin, 0.0, white);
                        }
                        ffi::rlDrawRenderBatchActive();
                        ffi::EndShaderMode();
                        if need_scissor {
                            ffi::EndScissorMode();
                        }
                    }
                    draws += 1;
                }
            }
        }

        debug_assert!(draws as usize <= MAX_HD2D_DRAW_CALLS);
        self.last_draw_calls = draws;
    }
}

unsafe fn draw_3d_color_quad(hw: f32, hh: f32, z: f32, rgba: [u8; 4]) {
    unsafe {
        ffi::rlSetTexture(0);
        ffi::rlBegin(ffi::RL_QUADS as i32);
        ffi::rlColor4ub(rgba[0], rgba[1], rgba[2], rgba[3]);
        ffi::rlVertex3f(-hw, hh, z);
        ffi::rlVertex3f(-hw, -hh, z);
        ffi::rlVertex3f(hw, -hh, z);
        ffi::rlVertex3f(hw, hh, z);
        ffi::rlEnd();
    }
}

/// Draw a sleek thin hollow perimeter bezel (`thickness` in world units) at depth `z`.
unsafe fn draw_3d_frame_border(hw: f32, hh: f32, z: f32, t: f32, rgba: [u8; 4]) {
    let ow = hw + t;
    let oh = hh + t;
    unsafe {
        ffi::rlSetTexture(0);
        ffi::rlBegin(ffi::RL_QUADS as i32);
        ffi::rlColor4ub(rgba[0], rgba[1], rgba[2], rgba[3]);
        // Top bar
        ffi::rlVertex3f(-ow, oh, z);
        ffi::rlVertex3f(-ow, hh, z);
        ffi::rlVertex3f(ow, hh, z);
        ffi::rlVertex3f(ow, oh, z);
        // Bottom bar
        ffi::rlVertex3f(-ow, -hh, z);
        ffi::rlVertex3f(-ow, -oh, z);
        ffi::rlVertex3f(ow, -oh, z);
        ffi::rlVertex3f(ow, -hh, z);
        // Left bar
        ffi::rlVertex3f(-ow, hh, z);
        ffi::rlVertex3f(-ow, -hh, z);
        ffi::rlVertex3f(-hw, -hh, z);
        ffi::rlVertex3f(-hw, hh, z);
        // Right bar
        ffi::rlVertex3f(hw, hh, z);
        ffi::rlVertex3f(hw, -hh, z);
        ffi::rlVertex3f(ow, -hh, z);
        ffi::rlVertex3f(ow, hh, z);
        ffi::rlEnd();
    }
}

/// Emit one batched 3D draw call covering disjoint vertical UV bands at depth `z`, shifted by
/// `(off_x, off_y)` and scaled by `overscan`. Skipping empty sky gaps inside a single `RL_QUADS`
/// batch slashes Mali-G31 fillrate by ~45% with zero extra draw calls!
#[allow(clippy::too_many_arguments)]
unsafe fn draw_3d_layer_bands(
    tex: ffi::Texture2D,
    hw: f32,
    hh: f32,
    z: f32,
    off_x: f32,
    off_y: f32,
    bands: &[(f32, f32)],
    overscan: f32,
    clip_bounds: Option<(f32, f32)>,
) -> bool {
    let x0 = -hw * overscan + off_x;
    let x1 = hw * overscan + off_x;
    let pad_uv = 0.5 * (overscan - 1.0);
    let u0 = -pad_uv;
    let u1 = 1.0 + pad_uv;

    let mut emitted = false;
    unsafe {
        ffi::rlSetTexture(tex.id);
        ffi::rlBegin(ffi::RL_QUADS as i32);
        ffi::rlColor4ub(255, 255, 255, 255);
        for &(v0, v1) in bands {
            let y_top = hh * overscan * (1.0 - 2.0 * v0) + off_y;
            let y_bot = hh * overscan * (1.0 - 2.0 * v1) + off_y;
            let v_top = v0 - pad_uv;
            let v_bot = v1 + pad_uv;
            let Some((cx0, cx1, cy_bot, cy_top, cu0, cu1, cv_top, cv_bot)) =
                clip_quad_to_bounds(x0, x1, y_bot, y_top, u0, u1, v_top, v_bot, clip_bounds)
            else {
                continue;
            };
            // CCW facing +Z: Top-Left, Bottom-Left, Bottom-Right, Top-Right
            ffi::rlTexCoord2f(cu0, cv_top);
            ffi::rlVertex3f(cx0, cy_top, z);
            ffi::rlTexCoord2f(cu0, cv_bot);
            ffi::rlVertex3f(cx0, cy_bot, z);
            ffi::rlTexCoord2f(cu1, cv_bot);
            ffi::rlVertex3f(cx1, cy_bot, z);
            ffi::rlTexCoord2f(cu1, cv_top);
            ffi::rlVertex3f(cx1, cy_top, z);
            emitted = true;
        }
        ffi::rlEnd();
        if emitted {
            ffi::rlDrawRenderBatchActive();
        }
        ffi::rlSetTexture(0);
    }
    emitted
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

fn has_drawable_layer_slots(slots: &[TexSlot; MAX_LAYERS], slice_count: usize) -> bool {
    slots
        .iter()
        .take(slice_count.min(MAX_LAYERS))
        .any(|slot| slot.is_ready() && !slot.active_bands.is_empty())
}

fn can_render_hd2d(
    mode: DisplayModeId,
    layers: &LayerFrame,
    hd2d_shader_ready: bool,
    slots: &[TexSlot; MAX_LAYERS],
) -> bool {
    mode.is_hd2d()
        && !layers.fallback_2d
        && !layers.slices.is_empty()
        && hd2d_shader_ready
        && has_drawable_layer_slots(slots, layers.slices.len())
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
        let shadows = plan_hd2d_shadows(&slices, 1.0, 0);
        let shadow_count = shadows.iter().filter(|&&b| b).count();
        let total_draws = slices.len() + shadow_count;
        assert!(total_draws <= MAX_HD2D_DRAW_CALLS, "expected <= 8 draws, got {total_draws}");
        assert_eq!(shadow_count, 2);
        // SprFront and BgNear keep their shadows; BgMid yields to stay within 8 draw calls.
        assert!(shadows[4], "SprFront should retain cast shadow");
        assert!(shadows[3], "BgNear should retain cast shadow");
        assert!(!shadows[2], "BgMid shadow must be budgeted away in 6-layer scenes");

        // WideStage reserves 2 draws (backing plate + brass rim): 6 slices + 2 chrome = 8 draws (0 shadows).
        let wide_shadows = plan_hd2d_shadows(&slices, 1.0, 2);
        let wide_shadow_count = wide_shadows.iter().filter(|&&b| b).count();
        assert_eq!(wide_shadow_count, 0);
        assert!(slices.len() + wide_shadow_count + 2 <= MAX_HD2D_DRAW_CALLS);

        // 4-layer NES scene in WideStage (4 slices + 2 chrome = 6) keeps 2 shadows (<= 8 draws).
        let nes_slices = vec![
            mk_slice(LayerKind::BgFar, false),
            mk_slice(LayerKind::BgMid, true),
            mk_slice(LayerKind::SprFront, true),
            mk_slice(LayerKind::Hud, false),
        ];
        let nes_wide = plan_hd2d_shadows(&nes_slices, 1.0, 2);
        assert_eq!(nes_wide.iter().filter(|&&b| b).count(), 2);
        assert!(nes_slices.len() + 2 + 2 <= MAX_HD2D_DRAW_CALLS);
    }

    #[test]
    fn analyze_sparse_rgba_splits_sky_gaps_and_merges_padded_bands() {
        let mut rgba = vec![0u8; 16 * 100 * 4];
        let (_, b0) = analyze_sparse_rgba(16, 100, &rgba);
        assert!(b0.is_empty());

        // Cloud band at rows 10..=15 and ground band at rows 60..=90 (44-row empty sky gap!).
        for y in 10..=15 {
            rgba[(y * 16 + 4) * 4 + 3] = 255;
        }
        for y in 60..=90 {
            rgba[(y * 16 + 0) * 4 + 3] = 255;
        }
        let (h1, b1) = analyze_sparse_rgba(16, 100, &rgba);
        assert_eq!(b1.count, 2);
        assert_eq!(b1.bands[0], (10, 15));
        assert_eq!(b1.bands[1], (60, 90));

        // Moderate padding keeps them disjoint; huge padding merges cleanly with zero overlap.
        let (uv2, n2) = b1.padded_uv_bands(100, 4.0);
        assert_eq!(n2, 2);
        assert!(uv2[0].1 < uv2[1].0);
        let (_, n1) = b1.padded_uv_bands(100, 30.0);
        assert_eq!(n1, 1);

        // Solid opaque sky is flagged uniform; any modified pixel clears uniform.
        let mut sky = vec![0u8; 16 * 10 * 4];
        for px in sky.chunks_exact_mut(4) {
            px.copy_from_slice(&[92, 148, 252, 255]);
        }
        assert!(is_uniform_rgba(&sky));
        let hs = hash_rgba_fast(&sky);
        sky[28] = 200;
        assert!(!is_uniform_rgba(&sky));
        assert_ne!(h1, hs);
    }

    #[test]
    fn clip_quad_trims_overflowing_shadow_and_preserves_uv_mapping() {
        let res = clip_quad_to_bounds(-0.8, 1.2, -1.2, 0.8, 0.0, 1.0, 0.0, 1.0, Some((1.0, 1.0)))
            .unwrap();
        assert!((res.0 - (-0.8)).abs() < 1e-5);
        assert!((res.1 - 1.0).abs() < 1e-5);
        assert!((res.2 - (-1.0)).abs() < 1e-5);
        assert!((res.3 - 0.8).abs() < 1e-5);
        // X trimmed 0.2 out of 2.0 on right -> u1 becomes 0.9
        assert!((res.5 - 0.9).abs() < 1e-5);
        // Y trimmed 0.2 out of 2.0 on bottom -> v_bot becomes 0.9
        assert!((res.7 - 0.9).abs() < 1e-5);
    }

    #[test]
    fn can_render_hd2d_requires_shader_and_at_least_one_drawable_layer() {
        let mut slots: [TexSlot; MAX_LAYERS] = std::array::from_fn(|_| TexSlot::default());
        let layers = LayerFrame {
            slices: vec![mk_slice(LayerKind::BgMid, true)],
            fallback_2d: false,
            frame_seq: 1,
        };

        // Unready texture or empty active_bands must fall back to L1 instead of blank clear.
        assert!(!can_render_hd2d(DisplayModeId::Hd2dDynamic, &layers, true, &slots));

        slots[0].tex[0].id = 7;
        assert!(!can_render_hd2d(DisplayModeId::Hd2dDynamic, &layers, true, &slots));

        slots[0].active_bands = ActiveBands::full(16);
        assert!(can_render_hd2d(DisplayModeId::Hd2dDynamic, &layers, true, &slots));
        assert!(!can_render_hd2d(DisplayModeId::Hd2dDynamic, &layers, false, &slots));
        assert!(!can_render_hd2d(DisplayModeId::SharpPixel, &layers, true, &slots));

        let fallback = LayerFrame { fallback_2d: true, ..layers };
        assert!(!can_render_hd2d(DisplayModeId::Hd2dDynamic, &fallback, true, &slots));
    }

    fn assert_rect_eq(r: ffi::Rectangle, x: f32, y: f32, w: f32, h: f32) {
        assert_eq!(
            (r.x, r.y, r.width, r.height),
            (x, y, w, h),
            "expected ({x}, {y}, {w}x{h}), got ({}, {}, {}x{})",
            r.x,
            r.y,
            r.width,
            r.height
        );
    }

    #[test]
    fn compute_viewport_handles_all_aspect_modes_across_handheld_resolutions() {
        let nes_par_aspect = (256.0 * 8.0) / (240.0 * 7.0); // ~1.2190476 (Nestopia NTSC 8:7 PAR)

        // 640×480 (R36S / RG35XX / RG353) with NES 256×240
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, nes_par_aspect, (256, 240), AspectMode::Native, 0.0),
            27.0, 0.0, 585.0, 480.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, nes_par_aspect, (256, 240), AspectMode::Ratio4x3, 0.0),
            0.0, 0.0, 640.0, 480.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, nes_par_aspect, (256, 240), AspectMode::Full, 0.0),
            0.0, 0.0, 640.0, 480.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, nes_par_aspect, (256, 240), AspectMode::Integer, 0.0),
            64.0, 0.0, 512.0, 480.0,
        );

        // 1024×768 (4:3 HD handheld) with NES 256×240 & GBA 240×160
        assert_rect_eq(
            StageRenderer::compute_viewport(1024.0, 768.0, nes_par_aspect, (256, 240), AspectMode::Ratio4x3, 0.0),
            0.0, 0.0, 1024.0, 768.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(1024.0, 768.0, nes_par_aspect, (256, 240), AspectMode::Integer, 0.0),
            128.0, 24.0, 768.0, 720.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(1024.0, 768.0, 240.0 / 160.0, (240, 160), AspectMode::Integer, 0.0),
            32.0, 64.0, 960.0, 640.0,
        );

        // 720×720 (1:1 square handheld: RGB30 / R36Max2 / RG CubeXX)
        assert_rect_eq(
            StageRenderer::compute_viewport(720.0, 720.0, 160.0 / 144.0, (160, 144), AspectMode::Native, 0.0),
            0.0, 36.0, 720.0, 648.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(720.0, 720.0, 160.0 / 144.0, (160, 144), AspectMode::Integer, 0.0),
            40.0, 72.0, 640.0, 576.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(720.0, 720.0, nes_par_aspect, (256, 240), AspectMode::Ratio4x3, 0.0),
            0.0, 90.0, 720.0, 540.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(720.0, 720.0, nes_par_aspect, (256, 240), AspectMode::Full, 0.0),
            0.0, 0.0, 720.0, 720.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(720.0, 720.0, 240.0 / 160.0, (240, 160), AspectMode::Integer, 0.0),
            0.0, 120.0, 720.0, 480.0,
        );

        // 1280×720 (16:9) with NES 256×240
        assert_rect_eq(
            StageRenderer::compute_viewport(1280.0, 720.0, nes_par_aspect, (256, 240), AspectMode::Ratio4x3, 0.0),
            160.0, 0.0, 960.0, 720.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(1280.0, 720.0, nes_par_aspect, (256, 240), AspectMode::Full, 0.0),
            0.0, 0.0, 1280.0, 720.0,
        );
        assert_rect_eq(
            StageRenderer::compute_viewport(1280.0, 720.0, nes_par_aspect, (256, 240), AspectMode::Integer, 0.0),
            256.0, 0.0, 768.0, 720.0,
        );
    }

    #[test]
    fn compute_viewport_integer_handles_anamorphic_portrait_and_small_window_fallback() {
        // WonderSwan Portrait (144×224) on 640×480 -> exact 2× (288×448) centered
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, 144.0 / 224.0, (144, 224), AspectMode::Integer, 0.0),
            176.0, 16.0, 288.0, 448.0,
        );
        // SNES Hi-Res (512×224, DAR 4:3) on 640×480 -> PAR-quantized (1×, 2×) = 512×448 (no vertical squash)
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, 4.0 / 3.0, (512, 224), AspectMode::Integer, 0.0),
            64.0, 16.0, 512.0, 448.0,
        );
        // Atari 2600 TIA (160×210, DAR 4:3) on 640×480 -> PAR-quantized (2×, 1×) × 2 = 640×420
        assert_rect_eq(
            StageRenderer::compute_viewport(640.0, 480.0, 4.0 / 3.0, (160, 210), AspectMode::Integer, 0.0),
            0.0, 30.0, 640.0, 420.0,
        );
        // Minimum desktop window (320×240) with Virtual Boy (384×224) -> falls back safely within bounds
        let vb = StageRenderer::compute_viewport(320.0, 240.0, 384.0 / 224.0, (384, 224), AspectMode::Integer, 0.0);
        assert_rect_eq(vb, 0.0, 26.0, 320.0, 187.0);

        // Invariant sweep across degenerate/valid inputs: always integer, centered, strictly in-bounds.
        for &(sw, sh) in &[(640.0, 480.0), (1024.0, 768.0), (720.0, 720.0), (1280.0, 720.0), (320.0, 240.0)] {
            for mode in AspectMode::ALL {
                for &(src_w, src_h, asp) in &[
                    (256, 240, 4.0 / 3.0),
                    (160, 144, 160.0 / 144.0),
                    (240, 160, 1.5),
                    (144, 224, 144.0 / 224.0),
                    (0, 0, f32::NAN),
                ] {
                    let r = StageRenderer::compute_viewport(sw, sh, asp, (src_w, src_h), mode, 0.0);
                    assert!(r.x >= 0.0 && r.y >= 0.0);
                    assert!(r.width >= 1.0 && r.height >= 1.0);
                    assert!(r.x + r.width <= sw && r.y + r.height <= sh);
                    let right_margin = sw - (r.x + r.width);
                    let bottom_margin = sh - (r.y + r.height);
                    assert!((r.x - right_margin).abs() <= 1.0);
                    assert!((r.y - bottom_margin).abs() <= 1.0);
                }
            }
        }
    }

    #[test]
    fn active_source_size_reads_live_hd2d_layers_and_skips_1x1_uniform_sky() {
        let mut renderer = StageRenderer::new();
        // Simulate stale 224×144 landscape dimensions on layer_slots[1] and video after
        // WonderSwan rotates to 144×224 portrait while skip_2d_when_layers is active.
        renderer.layer_slots[1].tex[0].id = 9;
        renderer.layer_slots[1].w = 224;
        renderer.layer_slots[1].h = 144;
        let stale_video = VideoFrame {
            width: 224,
            height: 144,
            rgba: Vec::new(),
            frame_seq: 1,
        };
        let rotated_layers = LayerFrame {
            slices: vec![
                LayerSlice {
                    kind: LayerKind::BgFar,
                    width: 1,
                    height: 1,
                    depth_hint: -0.5,
                    cast_shadow: false,
                    rgba: vec![0, 0, 0, 255],
                },
                LayerSlice {
                    kind: LayerKind::SprFront,
                    width: 144,
                    height: 224,
                    depth_hint: 0.5,
                    cast_shadow: true,
                    rgba: Vec::new(),
                },
            ],
            fallback_2d: false,
            frame_seq: 2,
        };
        assert_eq!(
            renderer.active_source_size(&stale_video, &rotated_layers, true, (224, 144)),
            (144, 224)
        );

        // Lone 1×1 uniform sky falls back cleanly to video / fallback dimensions.
        let sky_only = LayerFrame {
            slices: vec![rotated_layers.slices[0].clone()],
            fallback_2d: false,
            frame_seq: 3,
        };
        assert_eq!(
            renderer.active_source_size(&stale_video, &sky_only, true, (256, 240)),
            (224, 144)
        );
        assert_eq!(
            renderer.active_source_size(&VideoFrame::default(), &sky_only, true, (256, 240)),
            (256, 240)
        );
    }
}
