//! Libretro C ABI loader and `include/gizlet_layers.h` PPU layer callback bridge.
//!
//! Supports two link modes:
//! - Native (Gizlet OS / macOS / Windows): dynamically loads `<core>_libretro.{so,dylib,dll}`.
//! - Static (`--features static-core`, used on `wasm32-unknown-emscripten`): links directly to the
//!   core's exported `retro_*` C symbols.

use crate::cheats::{CheatHandler, CheatOp, CheatSet};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Libretro constants & C structs
// ---------------------------------------------------------------------------

pub const RETRO_DEVICE_NONE: c_uint = 0;
pub const RETRO_DEVICE_JOYPAD: c_uint = 1;

pub const RETRO_DEVICE_ID_JOYPAD_B: c_uint = 0;
pub const RETRO_DEVICE_ID_JOYPAD_Y: c_uint = 1;
pub const RETRO_DEVICE_ID_JOYPAD_SELECT: c_uint = 2;
pub const RETRO_DEVICE_ID_JOYPAD_START: c_uint = 3;
pub const RETRO_DEVICE_ID_JOYPAD_UP: c_uint = 4;
pub const RETRO_DEVICE_ID_JOYPAD_DOWN: c_uint = 5;
pub const RETRO_DEVICE_ID_JOYPAD_LEFT: c_uint = 6;
pub const RETRO_DEVICE_ID_JOYPAD_RIGHT: c_uint = 7;
pub const RETRO_DEVICE_ID_JOYPAD_A: c_uint = 8;
pub const RETRO_DEVICE_ID_JOYPAD_X: c_uint = 9;
pub const RETRO_DEVICE_ID_JOYPAD_L: c_uint = 10;
pub const RETRO_DEVICE_ID_JOYPAD_R: c_uint = 11;
pub const RETRO_DEVICE_ID_JOYPAD_L2: c_uint = 12;
pub const RETRO_DEVICE_ID_JOYPAD_R2: c_uint = 13;
pub const RETRO_DEVICE_ID_JOYPAD_L3: c_uint = 14;
pub const RETRO_DEVICE_ID_JOYPAD_R3: c_uint = 15;
pub const RETRO_DEVICE_ID_JOYPAD_MASK: c_uint = 256;

pub const RETRO_MEMORY_SAVE_RAM: c_uint = 0;
pub const RETRO_MEMORY_RTC: c_uint = 1;
pub const RETRO_MEMORY_SYSTEM_RAM: c_uint = 2;

const RETRO_MEMDESC_SYSTEM_RAM: u64 = 1 << 2;

pub const RETRO_PIXEL_FORMAT_0RGB1555: c_int = 0;
pub const RETRO_PIXEL_FORMAT_XRGB8888: c_int = 1;
pub const RETRO_PIXEL_FORMAT_RGB565: c_int = 2;

const RETRO_ENVIRONMENT_EXPERIMENTAL: c_uint = 0x10000;
const RETRO_ENVIRONMENT_SET_ROTATION: c_uint = 1;
const RETRO_ENVIRONMENT_GET_OVERSCAN: c_uint = 2;
const RETRO_ENVIRONMENT_GET_CAN_DUPE: c_uint = 3;
const RETRO_ENVIRONMENT_SET_MESSAGE: c_uint = 6;
const RETRO_ENVIRONMENT_SET_PERFORMANCE_LEVEL: c_uint = 8;
const RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY: c_uint = 9;
const RETRO_ENVIRONMENT_SET_PIXEL_FORMAT: c_uint = 10;
const RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS: c_uint = 11;
const RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE: c_uint = 13;
const RETRO_ENVIRONMENT_GET_VARIABLE: c_uint = 15;
const RETRO_ENVIRONMENT_SET_VARIABLES: c_uint = 16;
const RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE: c_uint = 17;
const RETRO_ENVIRONMENT_SET_SUPPORT_NO_GAME: c_uint = 18;
const RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE: c_uint = 23;
const RETRO_ENVIRONMENT_GET_LOG_INTERFACE: c_uint = 27;
const RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY: c_uint = 31;
const RETRO_ENVIRONMENT_SET_SYSTEM_AV_INFO: c_uint = 32;
const RETRO_ENVIRONMENT_SET_CONTROLLER_INFO: c_uint = 35;
const RETRO_ENVIRONMENT_SET_MEMORY_MAPS: c_uint = 36 | RETRO_ENVIRONMENT_EXPERIMENTAL;
const RETRO_ENVIRONMENT_SET_GEOMETRY: c_uint = 37;
const RETRO_ENVIRONMENT_GET_LANGUAGE: c_uint = 39;
const RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS: c_uint = 44;
const RETRO_ENVIRONMENT_GET_INPUT_BITMASKS: c_uint = 51 | RETRO_ENVIRONMENT_EXPERIMENTAL;
const RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION: c_uint = 52;
const RETRO_ENVIRONMENT_SET_CORE_OPTIONS: c_uint = 53;
const RETRO_ENVIRONMENT_SET_CORE_OPTIONS_INTL: c_uint = 54;
const RETRO_ENVIRONMENT_SET_CORE_OPTIONS_DISPLAY: c_uint = 55;
const RETRO_ENVIRONMENT_SET_MINIMUM_AUDIO_LATENCY: c_uint = 63;
const RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2: c_uint = 67;
const RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2_INTL: c_uint = 68;
const RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE: c_uint = 47 | RETRO_ENVIRONMENT_EXPERIMENTAL;

/// Custom Gizlet PPU layer extension environment ID (`include/gizlet_layers.h`).
pub const RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK: c_uint = 0x475A_0001;

pub const RETRO_RUMBLE_STRONG: c_uint = 0;
pub const RETRO_RUMBLE_WEAK: c_uint = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RetroSystemInfo {
    pub library_name: *const c_char,
    pub library_version: *const c_char,
    pub valid_extensions: *const c_char,
    pub need_fullpath: bool,
    pub block_extract: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RetroGameGeometry {
    pub base_width: c_uint,
    pub base_height: c_uint,
    pub max_width: c_uint,
    pub max_height: c_uint,
    pub aspect_ratio: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RetroSystemTiming {
    pub fps: f64,
    pub sample_rate: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RetroSystemAvInfo {
    pub geometry: RetroGameGeometry,
    pub timing: RetroSystemTiming,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RetroGameInfo {
    pub path: *const c_char,
    pub data: *const c_void,
    pub size: usize,
    pub meta: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct RetroVariable {
    key: *const c_char,
    value: *const c_char,
}

#[repr(C)]
struct RetroRumbleInterface {
    set_rumble_state: Option<unsafe extern "C" fn(port: c_uint, effect: c_uint, strength: u16) -> bool>,
}

#[repr(C)]
struct RetroMemoryDescriptor {
    flags: u64,
    ptr: *mut c_void,
    offset: usize,
    start: usize,
    select: usize,
    disconnect: usize,
    len: usize,
    addrspace: *const c_char,
}

#[repr(C)]
struct RetroMemoryMap {
    descriptors: *const RetroMemoryDescriptor,
    num_descriptors: c_uint,
}

#[derive(Clone, Copy, Debug)]
struct RamRegion {
    base: *mut u8,
    len: usize,
}

#[cfg(not(target_os = "emscripten"))]
#[repr(C)]
struct RetroLogCallback {
    log: Option<unsafe extern "C" fn(level: c_uint, fmt: *const c_char)>,
}

#[cfg(not(target_os = "emscripten"))]
unsafe extern "C" fn on_retro_log(_level: c_uint, _fmt: *const c_char) {}

type RetroEnvironmentCb = unsafe extern "C" fn(cmd: c_uint, data: *mut c_void) -> bool;
type RetroVideoRefreshCb = unsafe extern "C" fn(data: *const c_void, width: c_uint, height: c_uint, pitch: usize);
type RetroAudioSampleCb = unsafe extern "C" fn(left: i16, right: i16);
type RetroAudioSampleBatchCb = unsafe extern "C" fn(data: *const i16, frames: usize) -> usize;
type RetroInputPollCb = unsafe extern "C" fn();
type RetroInputStateCb = unsafe extern "C" fn(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16;

// ---------------------------------------------------------------------------
// Gizlet PPU Layer Extension (`include/gizlet_layers.h`)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerKind {
    BgFar = 0,
    BgMid = 1,
    BgNear = 2,
    SprBack = 3,
    SprFront = 4,
    Hud = 5,
}

impl LayerKind {
    fn from_raw(v: c_uint) -> Option<LayerKind> {
        match v {
            0 => Some(LayerKind::BgFar),
            1 => Some(LayerKind::BgMid),
            2 => Some(LayerKind::BgNear),
            3 => Some(LayerKind::SprBack),
            4 => Some(LayerKind::SprFront),
            5 => Some(LayerKind::Hud),
            _ => None,
        }
    }
}

#[repr(C)]
struct GizletLayerSliceRaw {
    kind: c_uint,
    rgba: *const u32,
    width: u16,
    height: u16,
    stride_px: u16,
    depth_hint: f32,
    cast_shadow: u8,
}

type GizletLayerFrameCb =
    unsafe extern "C" fn(slices: *const GizletLayerSliceRaw, slice_count: usize, fallback_2d_hint: u8);

/// Owned copy of one PPU layer slice for safe GPU upload.
#[derive(Clone, Debug)]
pub struct LayerSlice {
    pub kind: LayerKind,
    pub width: u16,
    pub height: u16,
    pub depth_hint: f32,
    pub cast_shadow: bool,
    /// Tightly packed RGBA8888 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// All PPU layer slices received from a single emulated frame.
#[derive(Clone, Debug, Default)]
pub struct LayerFrame {
    pub slices: Vec<LayerSlice>,
    pub fallback_2d: bool,
    pub frame_seq: u64,
}

/// Core-produced video frame in tightly packed RGBA8888 (`[R, G, B, 255]`).
#[derive(Clone, Debug, Default)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_seq: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RumbleState {
    pub strong: f32,
    pub weak: f32,
    pub dirty: bool,
}

// ---------------------------------------------------------------------------
// Thread-local callback state bridging C libretro callbacks into Rust
// ---------------------------------------------------------------------------

struct CallbackState {
    pixel_format: c_int,
    video: VideoFrame,
    video_dirty: bool,
    audio: Vec<i16>,
    input_bits: [u16; 2],
    layers: LayerFrame,
    layers_dirty: bool,
    layer_buf_pool: Vec<Vec<u8>>,
    layers_requested: bool,
    skip_2d_when_layers: bool,
    suppress_video: bool,
    suppress_audio: bool,
    rumble: RumbleState,
    av_info: RetroSystemAvInfo,
    av_changed: bool,
    vars: HashMap<String, CString>,
    vars_dirty: bool,
    system_dir: CString,
    save_dir: CString,
    ram_regions: Vec<RamRegion>,
    verbose: bool,
}

impl Default for CallbackState {
    fn default() -> Self {
        Self {
            pixel_format: RETRO_PIXEL_FORMAT_0RGB1555,
            video: VideoFrame::default(),
            video_dirty: false,
            audio: Vec::with_capacity(4096),
            input_bits: [0; 2],
            layers: LayerFrame::default(),
            layers_dirty: false,
            layer_buf_pool: Vec::with_capacity(8),
            layers_requested: false,
            skip_2d_when_layers: false,
            suppress_video: false,
            suppress_audio: false,
            rumble: RumbleState::default(),
            av_info: RetroSystemAvInfo::default(),
            av_changed: false,
            vars: HashMap::new(),
            vars_dirty: false,
            system_dir: CString::new(".").unwrap(),
            save_dir: CString::new(".").unwrap(),
            ram_regions: Vec::new(),
            verbose: false,
        }
    }
}

thread_local! {
    static CB_STATE: RefCell<CallbackState> = RefCell::new(CallbackState::default());
}

unsafe extern "C" fn on_gizlet_layers(
    slices: *const GizletLayerSliceRaw,
    slice_count: usize,
    fallback_2d_hint: u8,
) {
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.suppress_video {
            return;
        }
        st.layers.frame_seq = st.layers.frame_seq.wrapping_add(1);
        st.layers_dirty = true;
        st.layers.fallback_2d = fallback_2d_hint != 0;
        let drained: Vec<LayerSlice> = st.layers.slices.drain(..).collect();
        for s in drained {
            if st.layer_buf_pool.len() < 12 {
                st.layer_buf_pool.push(s.rgba);
            }
        }
        if fallback_2d_hint != 0 || slices.is_null() || slice_count == 0 {
            return;
        }
        let capped = slice_count.min(8);
        let raw_slices = unsafe { std::slice::from_raw_parts(slices, capped) };
        for raw in raw_slices {
            let Some(kind) = LayerKind::from_raw(raw.kind) else {
                continue;
            };
            if raw.rgba.is_null() || raw.width == 0 || raw.height == 0 {
                continue;
            }
            let w = raw.width as usize;
            let h = raw.height as usize;
            let stride = (raw.stride_px as usize).max(w);
            let byte_len = w * h * 4;
            let mut out = st.layer_buf_pool.pop().unwrap_or_default();
            out.clear();
            if stride == w {
                let all_bytes = unsafe { std::slice::from_raw_parts(raw.rgba as *const u8, byte_len) };
                out.extend_from_slice(all_bytes);
            } else {
                out.reserve(byte_len);
                for y in 0..h {
                    let row_ptr = unsafe { raw.rgba.add(y * stride) };
                    let row_bytes = unsafe { std::slice::from_raw_parts(row_ptr as *const u8, w * 4) };
                    out.extend_from_slice(row_bytes);
                }
            }
            st.layers.slices.push(LayerSlice {
                kind,
                width: raw.width,
                height: raw.height,
                depth_hint: raw.depth_hint,
                cast_shadow: raw.cast_shadow != 0,
                rgba: out,
            });
        }
    });
}

unsafe extern "C" fn on_rumble(port: c_uint, effect: c_uint, strength: u16) -> bool {
    if port != 0 {
        return false;
    }
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        let val = strength as f32 / 65535.0;
        match effect {
            RETRO_RUMBLE_STRONG => st.rumble.strong = val,
            RETRO_RUMBLE_WEAK => st.rumble.weak = val,
            _ => return,
        }
        st.rumble.dirty = true;
    });
    true
}

unsafe extern "C" fn on_environment(cmd: c_uint, data: *mut c_void) -> bool {
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        match cmd {
            RETRO_ENVIRONMENT_GIZLET_SET_LAYER_CALLBACK => {
                if !data.is_null() {
                    let out = data as *mut Option<GizletLayerFrameCb>;
                    unsafe {
                        *out = if st.layers_requested && !st.suppress_video {
                            Some(on_gizlet_layers)
                        } else {
                            None
                        };
                    }
                }
                true
            }
            RETRO_ENVIRONMENT_SET_PIXEL_FORMAT => {
                if data.is_null() {
                    return false;
                }
                let fmt = unsafe { *(data as *const c_int) };
                if matches!(
                    fmt,
                    RETRO_PIXEL_FORMAT_0RGB1555 | RETRO_PIXEL_FORMAT_XRGB8888 | RETRO_PIXEL_FORMAT_RGB565
                ) {
                    st.pixel_format = fmt;
                    true
                } else {
                    false
                }
            }
            RETRO_ENVIRONMENT_GET_CAN_DUPE => {
                if !data.is_null() {
                    unsafe { *(data as *mut bool) = true };
                }
                true
            }
            RETRO_ENVIRONMENT_GET_OVERSCAN => {
                if !data.is_null() {
                    unsafe { *(data as *mut bool) = false };
                }
                true
            }
            RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY => {
                if !data.is_null() {
                    unsafe { *(data as *mut *const c_char) = st.system_dir.as_ptr() };
                }
                true
            }
            RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY => {
                if !data.is_null() {
                    unsafe { *(data as *mut *const c_char) = st.save_dir.as_ptr() };
                }
                true
            }
            RETRO_ENVIRONMENT_GET_VARIABLE => {
                if data.is_null() {
                    return false;
                }
                let var = unsafe { &mut *(data as *mut RetroVariable) };
                if var.key.is_null() {
                    return false;
                }
                let key = unsafe { CStr::from_ptr(var.key) }.to_string_lossy();
                if let Some(val) = st.vars.get(key.as_ref()) {
                    var.value = val.as_ptr();
                    true
                } else {
                    var.value = std::ptr::null();
                    false
                }
            }
            RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE => {
                if !data.is_null() {
                    unsafe { *(data as *mut bool) = st.vars_dirty };
                }
                st.vars_dirty = false;
                true
            }
            RETRO_ENVIRONMENT_GET_INPUT_BITMASKS => true,
            // Returning version 0 directs cores to register v0 options via SET_VARIABLES so our
            // SET_VARIABLES handler captures their default values automatically.
            RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION => {
                if !data.is_null() {
                    unsafe { *(data as *mut c_uint) = 0 };
                }
                true
            }
            RETRO_ENVIRONMENT_GET_LOG_INTERFACE => {
                #[cfg(not(target_os = "emscripten"))]
                {
                    if data.is_null() {
                        return false;
                    }
                    unsafe {
                        (*(data as *mut RetroLogCallback)).log = Some(on_retro_log);
                    }
                    true
                }
                #[cfg(target_os = "emscripten")]
                {
                    false
                }
            }
            RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE => {
                if !data.is_null() {
                    unsafe {
                        (*(data as *mut RetroRumbleInterface)).set_rumble_state = Some(on_rumble);
                    }
                }
                true
            }
            RETRO_ENVIRONMENT_SET_GEOMETRY => {
                if !data.is_null() {
                    st.av_info.geometry = unsafe { *(data as *const RetroGameGeometry) };
                    st.av_changed = true;
                }
                true
            }
            RETRO_ENVIRONMENT_SET_SYSTEM_AV_INFO => {
                if !data.is_null() {
                    st.av_info = unsafe { *(data as *const RetroSystemAvInfo) };
                    st.av_changed = true;
                }
                true
            }
            RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE => {
                if !data.is_null() {
                    // Bit 0 = video, Bit 1 = audio.
                    let mask: c_int =
                        (if !st.suppress_video { 1 } else { 0 }) | (if !st.suppress_audio { 2 } else { 0 });
                    unsafe { *(data as *mut c_int) = mask };
                }
                true
            }
            RETRO_ENVIRONMENT_SET_VARIABLES => {
                if !data.is_null() {
                    let mut ptr = data as *const RetroVariable;
                    while !unsafe { (*ptr).key }.is_null() {
                        let var = unsafe { &*ptr };
                        if !var.value.is_null() {
                            let key = unsafe { CStr::from_ptr(var.key) }.to_string_lossy();
                            let desc = unsafe { CStr::from_ptr(var.value) }.to_string_lossy();
                            if let Some((_, opts)) = desc.split_once(';') {
                                let default_val = opts.split('|').next().unwrap_or("").trim();
                                if !default_val.is_empty() && !st.vars.contains_key(key.as_ref()) {
                                    if let Ok(cs) = CString::new(default_val) {
                                        st.vars.insert(key.into_owned(), cs);
                                    }
                                }
                            }
                        }
                        ptr = unsafe { ptr.add(1) };
                    }
                }
                true
            }
            RETRO_ENVIRONMENT_GET_LANGUAGE => {
                if !data.is_null() {
                    // 0 = RETRO_LANGUAGE_ENGLISH
                    unsafe { *(data as *mut c_uint) = 0 };
                }
                true
            }
            RETRO_ENVIRONMENT_SET_MEMORY_MAPS => {
                st.ram_regions.clear();
                if !data.is_null() {
                    let map = unsafe { &*(data as *const RetroMemoryMap) };
                    if !map.descriptors.is_null() && map.num_descriptors > 0 {
                        let count = (map.num_descriptors as usize).min(256);
                        let descs = unsafe { std::slice::from_raw_parts(map.descriptors, count) };
                        for d in descs {
                            if (d.flags & RETRO_MEMDESC_SYSTEM_RAM) != 0
                                && !d.ptr.is_null()
                                && d.len > 0
                            {
                                let base = unsafe { (d.ptr as *mut u8).add(d.offset) };
                                st.ram_regions.push(RamRegion { base, len: d.len });
                            }
                        }
                    }
                }
                true
            }
            RETRO_ENVIRONMENT_SET_CORE_OPTIONS
            | RETRO_ENVIRONMENT_SET_CORE_OPTIONS_INTL
            | RETRO_ENVIRONMENT_SET_CORE_OPTIONS_DISPLAY
            | RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2
            | RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2_INTL
            | RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS
            | RETRO_ENVIRONMENT_SET_CONTROLLER_INFO
            | RETRO_ENVIRONMENT_SET_SUPPORT_NO_GAME
            | RETRO_ENVIRONMENT_SET_PERFORMANCE_LEVEL
            | RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS
            | RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE
            | RETRO_ENVIRONMENT_SET_MINIMUM_AUDIO_LATENCY
            | RETRO_ENVIRONMENT_SET_MESSAGE => true,
            // Returning false tells cores such as beetle-wswan to perform software rotation.
            RETRO_ENVIRONMENT_SET_ROTATION => false,
            _ => false,
        }
    })
}

unsafe extern "C" fn on_video_refresh(
    data: *const c_void,
    width: c_uint,
    height: c_uint,
    pitch: usize,
) {
    if data.is_null() || width == 0 || height == 0 {
        return;
    }
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.suppress_video {
            return;
        }
        // In HD-2D mode when layers already succeeded and no 2D thumbnail is needed this frame,
        // skip the redundant 245 KiB XRGB/RGB565 -> RGBA conversion (massive DDR3 win on RK3326).
        if st.skip_2d_when_layers
            && st.layers_requested
            && !st.layers.fallback_2d
            && !st.layers.slices.is_empty()
            && st.video.width > 0
        {
            return;
        }
        let w = width as usize;
        let h = height as usize;
        let fmt = st.pixel_format;
        let out_len = w * h * 4;
        if st.video.rgba.len() != out_len {
            st.video.rgba.resize(out_len, 0);
        }
        st.video.width = width;
        st.video.height = height;
        st.video.frame_seq = st.video.frame_seq.wrapping_add(1);
        st.video_dirty = true;

        let src_bytes = data as *const u8;
        match fmt {
            RETRO_PIXEL_FORMAT_XRGB8888 => {
                for y in 0..h {
                    let row = unsafe { std::slice::from_raw_parts(src_bytes.add(y * pitch) as *const u32, w) };
                    let dst = &mut st.video.rgba[y * w * 4..(y + 1) * w * 4];
                    for (x, &px) in row.iter().enumerate() {
                        let o = x * 4;
                        dst[o] = ((px >> 16) & 0xFF) as u8;
                        dst[o + 1] = ((px >> 8) & 0xFF) as u8;
                        dst[o + 2] = (px & 0xFF) as u8;
                        dst[o + 3] = 255;
                    }
                }
            }
            RETRO_PIXEL_FORMAT_RGB565 => {
                for y in 0..h {
                    let row = unsafe { std::slice::from_raw_parts(src_bytes.add(y * pitch) as *const u16, w) };
                    let dst = &mut st.video.rgba[y * w * 4..(y + 1) * w * 4];
                    for (x, &px) in row.iter().enumerate() {
                        let r = ((px >> 11) & 0x1F) as u8;
                        let g = ((px >> 5) & 0x3F) as u8;
                        let b = (px & 0x1F) as u8;
                        let o = x * 4;
                        dst[o] = (r << 3) | (r >> 2);
                        dst[o + 1] = (g << 2) | (g >> 4);
                        dst[o + 2] = (b << 3) | (b >> 2);
                        dst[o + 3] = 255;
                    }
                }
            }
            _ => {
                // 0RGB1555
                for y in 0..h {
                    let row = unsafe { std::slice::from_raw_parts(src_bytes.add(y * pitch) as *const u16, w) };
                    let dst = &mut st.video.rgba[y * w * 4..(y + 1) * w * 4];
                    for (x, &px) in row.iter().enumerate() {
                        let r = ((px >> 10) & 0x1F) as u8;
                        let g = ((px >> 5) & 0x1F) as u8;
                        let b = (px & 0x1F) as u8;
                        let o = x * 4;
                        dst[o] = (r << 3) | (r >> 2);
                        dst[o + 1] = (g << 3) | (g >> 2);
                        dst[o + 2] = (b << 3) | (b >> 2);
                        dst[o + 3] = 255;
                    }
                }
            }
        }
    });
}

unsafe extern "C" fn on_audio_sample(left: i16, right: i16) {
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.suppress_audio {
            return;
        }
        if st.audio.len() < 192_000 {
            st.audio.push(left);
            st.audio.push(right);
        }
    });
}

unsafe extern "C" fn on_audio_sample_batch(data: *const i16, frames: usize) -> usize {
    if data.is_null() || frames == 0 {
        return 0;
    }
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if !st.suppress_audio && st.audio.len() < 192_000 {
            let samples = unsafe { std::slice::from_raw_parts(data, frames * 2) };
            st.audio.extend_from_slice(samples);
        }
    });
    frames
}

unsafe extern "C" fn on_input_poll() {}

unsafe extern "C" fn on_input_state(
    port: c_uint,
    device: c_uint,
    index: c_uint,
    id: c_uint,
) -> i16 {
    if port >= 2 || (device & 0xFF) != RETRO_DEVICE_JOYPAD || index != 0 {
        return 0;
    }
    CB_STATE.with(|cell| {
        let st = cell.borrow();
        let bits = st.input_bits[port as usize];
        if id == RETRO_DEVICE_ID_JOYPAD_MASK {
            bits as i16
        } else if id < 16 {
            if (bits & (1u16 << id)) != 0 { 1 } else { 0 }
        } else {
            0
        }
    })
}

// ---------------------------------------------------------------------------
// CoreBackend abstraction (dynamic native vs static Emscripten)
// ---------------------------------------------------------------------------

struct CoreFns {
    init: unsafe extern "C" fn(),
    deinit: unsafe extern "C" fn(),
    set_environment: unsafe extern "C" fn(RetroEnvironmentCb),
    set_video_refresh: unsafe extern "C" fn(RetroVideoRefreshCb),
    set_audio_sample: unsafe extern "C" fn(RetroAudioSampleCb),
    set_audio_sample_batch: unsafe extern "C" fn(RetroAudioSampleBatchCb),
    set_input_poll: unsafe extern "C" fn(RetroInputPollCb),
    set_input_state: unsafe extern "C" fn(RetroInputStateCb),
    get_system_info: unsafe extern "C" fn(*mut RetroSystemInfo),
    get_system_av_info: unsafe extern "C" fn(*mut RetroSystemAvInfo),
    set_controller_port_device: unsafe extern "C" fn(c_uint, c_uint),
    reset: unsafe extern "C" fn(),
    run: unsafe extern "C" fn(),
    serialize_size: unsafe extern "C" fn() -> usize,
    serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    cheat_reset: unsafe extern "C" fn(),
    cheat_set: unsafe extern "C" fn(c_uint, bool, *const c_char),
    load_game: unsafe extern "C" fn(*const RetroGameInfo) -> bool,
    unload_game: unsafe extern "C" fn(),
    get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
}

#[cfg(feature = "static-core")]
extern "C" {
    fn retro_init();
    fn retro_deinit();
    fn retro_set_environment(cb: RetroEnvironmentCb);
    fn retro_set_video_refresh(cb: RetroVideoRefreshCb);
    fn retro_set_audio_sample(cb: RetroAudioSampleCb);
    fn retro_set_audio_sample_batch(cb: RetroAudioSampleBatchCb);
    fn retro_set_input_poll(cb: RetroInputPollCb);
    fn retro_set_input_state(cb: RetroInputStateCb);
    fn retro_get_system_info(info: *mut RetroSystemInfo);
    fn retro_get_system_av_info(info: *mut RetroSystemAvInfo);
    fn retro_set_controller_port_device(port: c_uint, device: c_uint);
    fn retro_reset();
    fn retro_run();
    fn retro_serialize_size() -> usize;
    fn retro_serialize(data: *mut c_void, size: usize) -> bool;
    fn retro_unserialize(data: *const c_void, size: usize) -> bool;
    fn retro_cheat_reset();
    fn retro_cheat_set(index: c_uint, enabled: bool, code: *const c_char);
    fn retro_load_game(game: *const RetroGameInfo) -> bool;
    fn retro_unload_game();
    fn retro_get_memory_data(id: c_uint) -> *mut c_void;
    fn retro_get_memory_size(id: c_uint) -> usize;
}

pub struct LibretroCore {
    #[cfg(not(target_os = "emscripten"))]
    _lib: Option<libloading::Library>,
    fns: CoreFns,
    game_loaded: bool,
    /// Temporary extracted ROM file for cores requesting `need_fullpath`.
    temp_rom_file: Option<PathBuf>,
    pub library_name: String,
    pub library_version: String,
    pub need_fullpath: bool,
    pub av_info: RetroSystemAvInfo,
}

impl LibretroCore {
    /// Load a core dynamically from a shared library path (`.so` / `.dylib` / `.dll`).
    #[cfg(not(target_os = "emscripten"))]
    pub fn load_dynamic(
        lib_path: &Path,
        system_dir: &Path,
        save_dir: &Path,
        verbose: bool,
    ) -> Result<Self, String> {
        let lib = unsafe { libloading::Library::new(lib_path) }
            .map_err(|e| format!("failed to load libretro core {}: {e}", lib_path.display()))?;

        macro_rules! sym {
            ($name:literal, $ty:ty) => {
                *unsafe { lib.get::<$ty>($name) }
                    .map_err(|e| format!("core {} missing symbol: {e}", lib_path.display()))?
            };
        }

        let fns = CoreFns {
            init: sym!(b"retro_init\0", unsafe extern "C" fn()),
            deinit: sym!(b"retro_deinit\0", unsafe extern "C" fn()),
            set_environment: sym!(b"retro_set_environment\0", unsafe extern "C" fn(RetroEnvironmentCb)),
            set_video_refresh: sym!(b"retro_set_video_refresh\0", unsafe extern "C" fn(RetroVideoRefreshCb)),
            set_audio_sample: sym!(b"retro_set_audio_sample\0", unsafe extern "C" fn(RetroAudioSampleCb)),
            set_audio_sample_batch: sym!(b"retro_set_audio_sample_batch\0", unsafe extern "C" fn(RetroAudioSampleBatchCb)),
            set_input_poll: sym!(b"retro_set_input_poll\0", unsafe extern "C" fn(RetroInputPollCb)),
            set_input_state: sym!(b"retro_set_input_state\0", unsafe extern "C" fn(RetroInputStateCb)),
            get_system_info: sym!(b"retro_get_system_info\0", unsafe extern "C" fn(*mut RetroSystemInfo)),
            get_system_av_info: sym!(b"retro_get_system_av_info\0", unsafe extern "C" fn(*mut RetroSystemAvInfo)),
            set_controller_port_device: sym!(b"retro_set_controller_port_device\0", unsafe extern "C" fn(c_uint, c_uint)),
            reset: sym!(b"retro_reset\0", unsafe extern "C" fn()),
            run: sym!(b"retro_run\0", unsafe extern "C" fn()),
            serialize_size: sym!(b"retro_serialize_size\0", unsafe extern "C" fn() -> usize),
            serialize: sym!(b"retro_serialize\0", unsafe extern "C" fn(*mut c_void, usize) -> bool),
            unserialize: sym!(b"retro_unserialize\0", unsafe extern "C" fn(*const c_void, usize) -> bool),
            cheat_reset: sym!(b"retro_cheat_reset\0", unsafe extern "C" fn()),
            cheat_set: sym!(b"retro_cheat_set\0", unsafe extern "C" fn(c_uint, bool, *const c_char)),
            load_game: sym!(b"retro_load_game\0", unsafe extern "C" fn(*const RetroGameInfo) -> bool),
            unload_game: sym!(b"retro_unload_game\0", unsafe extern "C" fn()),
            get_memory_data: sym!(b"retro_get_memory_data\0", unsafe extern "C" fn(c_uint) -> *mut c_void),
            get_memory_size: sym!(b"retro_get_memory_size\0", unsafe extern "C" fn(c_uint) -> usize),
        };

        Self::init_with_fns(Some(lib), fns, system_dir, save_dir, verbose)
    }

    /// Connect to the statically linked libretro core (WASM single-core build).
    #[cfg(feature = "static-core")]
    pub fn load_static(
        system_dir: &Path,
        save_dir: &Path,
        verbose: bool,
    ) -> Result<Self, String> {
        let fns = CoreFns {
            init: retro_init,
            deinit: retro_deinit,
            set_environment: retro_set_environment,
            set_video_refresh: retro_set_video_refresh,
            set_audio_sample: retro_set_audio_sample,
            set_audio_sample_batch: retro_set_audio_sample_batch,
            set_input_poll: retro_set_input_poll,
            set_input_state: retro_set_input_state,
            get_system_info: retro_get_system_info,
            get_system_av_info: retro_get_system_av_info,
            set_controller_port_device: retro_set_controller_port_device,
            reset: retro_reset,
            run: retro_run,
            serialize_size: retro_serialize_size,
            serialize: retro_serialize,
            unserialize: retro_unserialize,
            cheat_reset: retro_cheat_reset,
            cheat_set: retro_cheat_set,
            load_game: retro_load_game,
            unload_game: retro_unload_game,
            get_memory_data: retro_get_memory_data,
            get_memory_size: retro_get_memory_size,
        };
        #[cfg(not(target_os = "emscripten"))]
        {
            Self::init_with_fns(None, fns, system_dir, save_dir, verbose)
        }
        #[cfg(target_os = "emscripten")]
        {
            Self::init_with_fns(fns, system_dir, save_dir, verbose)
        }
    }

    fn init_with_fns(
        #[cfg(not(target_os = "emscripten"))] lib: Option<libloading::Library>,
        fns: CoreFns,
        system_dir: &Path,
        save_dir: &Path,
        verbose: bool,
    ) -> Result<Self, String> {
        let sys_c = CString::new(system_dir.to_string_lossy().as_bytes())
            .unwrap_or_else(|_| CString::new(".").unwrap());
        let save_c = CString::new(save_dir.to_string_lossy().as_bytes())
            .unwrap_or_else(|_| CString::new(".").unwrap());

        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            *st = CallbackState::default();
            st.system_dir = sys_c;
            st.save_dir = save_c;
            st.verbose = verbose;
        });

        let mut sys_info = RetroSystemInfo {
            library_name: std::ptr::null(),
            library_version: std::ptr::null(),
            valid_extensions: std::ptr::null(),
            need_fullpath: false,
            block_extract: false,
        };

        unsafe {
            (fns.set_environment)(on_environment);
            (fns.set_video_refresh)(on_video_refresh);
            (fns.set_audio_sample)(on_audio_sample);
            (fns.set_audio_sample_batch)(on_audio_sample_batch);
            (fns.set_input_poll)(on_input_poll);
            (fns.set_input_state)(on_input_state);
            (fns.init)();
            (fns.get_system_info)(&mut sys_info);
        }

        let library_name = if sys_info.library_name.is_null() {
            "unknown".to_string()
        } else {
            unsafe { CStr::from_ptr(sys_info.library_name) }
                .to_string_lossy()
                .into_owned()
        };
        let library_version = if sys_info.library_version.is_null() {
            "0.0".to_string()
        } else {
            unsafe { CStr::from_ptr(sys_info.library_version) }
                .to_string_lossy()
                .into_owned()
        };

        Ok(Self {
            #[cfg(not(target_os = "emscripten"))]
            _lib: lib,
            fns,
            game_loaded: false,
            temp_rom_file: None,
            library_name,
            library_version,
            need_fullpath: sys_info.need_fullpath,
            av_info: RetroSystemAvInfo::default(),
        })
    }

    pub fn set_variable(&mut self, key: &str, value: &str) {
        if let Ok(val) = CString::new(value) {
            CB_STATE.with(|cell| {
                let mut st = cell.borrow_mut();
                st.vars.insert(key.to_string(), val);
                st.vars_dirty = true;
            });
        }
    }

    pub fn set_layers_enabled(&mut self, enabled: bool) {
        CB_STATE.with(|cell| {
            cell.borrow_mut().layers_requested = enabled;
        });
    }

    pub fn load_game(
        &mut self,
        source_path: &Path,
        rom_filename: &str,
        rom_bytes: &[u8],
        extracted_from_zip: bool,
        staging_dir: &Path,
    ) -> Result<(), String> {
        let mut path_for_core = if !extracted_from_zip && source_path.is_file() {
            source_path.to_string_lossy().into_owned()
        } else {
            rom_filename.to_string()
        };
        let mut temp_file = None;

        if self.need_fullpath {
            if extracted_from_zip || !source_path.is_file() {
                let _ = std::fs::create_dir_all(staging_dir);
                let sanitized: String = rom_filename
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
                    .collect();
                let dest = staging_dir.join(format!("staged_{sanitized}"));
                std::fs::write(&dest, rom_bytes)
                    .map_err(|e| format!("failed staging ROM {}: {e}", dest.display()))?;
                path_for_core = dest.to_string_lossy().into_owned();
                temp_file = Some(dest);
            }
        }

        let c_path = CString::new(path_for_core.as_bytes())
            .unwrap_or_else(|_| CString::new("rom.bin").unwrap());
        let info = RetroGameInfo {
            path: c_path.as_ptr(),
            data: if self.need_fullpath || rom_bytes.is_empty() {
                std::ptr::null()
            } else {
                rom_bytes.as_ptr() as *const c_void
            },
            size: if self.need_fullpath { 0 } else { rom_bytes.len() },
            meta: std::ptr::null(),
        };

        CB_STATE.with(|cell| {
            cell.borrow_mut().ram_regions.clear();
        });
        let ok = unsafe { (self.fns.load_game)(&info) };
        if !ok {
            if let Some(tf) = temp_file {
                let _ = std::fs::remove_file(tf);
            }
            return Err(format!("core {} rejected ROM {rom_filename}", self.library_name));
        }

        self.game_loaded = true;
        self.temp_rom_file = temp_file;
        unsafe {
            (self.fns.get_system_av_info)(&mut self.av_info);
            (self.fns.set_controller_port_device)(0, RETRO_DEVICE_JOYPAD);
            (self.fns.set_controller_port_device)(1, RETRO_DEVICE_JOYPAD);
        }
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            st.av_info = self.av_info;
            st.av_changed = false;
        });
        Ok(())
    }

    /// Run one emulated frame with joypad bitmask `p1_bits` (standard libretro JOYPAD bit order).
    /// Video and audio callbacks can be suppressed independently (e.g. fast-forward skips
    /// intermediate video copies while still collecting every frame's audio for WSOLA).
    pub fn run_frame(&mut self, p1_bits: u16, suppress_video: bool, suppress_audio: bool) {
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            st.input_bits[0] = p1_bits;
            st.suppress_video = suppress_video;
            st.suppress_audio = suppress_audio;
        });
        unsafe {
            (self.fns.run)();
        }
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            st.suppress_video = false;
            st.suppress_audio = false;
            if st.av_changed {
                self.av_info = st.av_info;
                st.av_changed = false;
            }
        });
    }

    pub fn clear_audio(&self) {
        CB_STATE.with(|cell| {
            cell.borrow_mut().audio.clear();
        });
    }

    pub fn reset(&mut self) {
        unsafe { (self.fns.reset)() };
    }

    pub fn serialize(&self) -> Option<Vec<u8>> {
        let size = unsafe { (self.fns.serialize_size)() };
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size];
        let ok = unsafe { (self.fns.serialize)(buf.as_mut_ptr() as *mut c_void, size) };
        if ok { Some(buf) } else { None }
    }

    pub fn unserialize(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        unsafe { (self.fns.unserialize)(data.as_ptr() as *const c_void, data.len()) }
    }

    pub fn read_sram(&self) -> Option<Vec<u8>> {
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_SAVE_RAM) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_SAVE_RAM) };
        if size == 0 || ptr.is_null() {
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) };
        Some(slice.to_vec())
    }

    pub fn write_sram(&mut self, data: &[u8]) -> bool {
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_SAVE_RAM) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_SAVE_RAM) };
        if size == 0 || ptr.is_null() {
            return false;
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, size) };
        let n = size.min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        true
    }

    pub fn read_rtc(&self) -> Option<Vec<u8>> {
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_RTC) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_RTC) };
        if size == 0 || ptr.is_null() {
            return None;
        }
        let slice = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) };
        Some(slice.to_vec())
    }

    pub fn write_rtc(&mut self, data: &[u8]) -> bool {
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_RTC) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_RTC) };
        if size == 0 || ptr.is_null() {
            return false;
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, size) };
        let n = size.min(data.len());
        dst[..n].copy_from_slice(&data[..n]);
        true
    }

    pub fn apply_cheats(&mut self, cheats: &[(String, bool)]) {
        unsafe { (self.fns.cheat_reset)() };
        for (idx, (code, enabled)) in cheats.iter().enumerate() {
            if let Ok(c_code) = CString::new(code.as_str()) {
                unsafe { (self.fns.cheat_set)(idx as c_uint, *enabled, c_code.as_ptr()) };
            }
        }
    }

    /// True when this core exposes writable system RAM via `RETRO_ENVIRONMENT_SET_MEMORY_MAPS`
    /// or `retro_get_memory_data(RETRO_MEMORY_SYSTEM_RAM)` for `handler=1` RetroArch RAM cheats.
    pub fn supports_ram_cheats(&self) -> bool {
        if !self.game_loaded {
            return false;
        }
        let has_mmaps = CB_STATE.with(|cell| !cell.borrow().ram_regions.is_empty());
        if has_mmaps {
            return true;
        }
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_SYSTEM_RAM) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_SYSTEM_RAM) };
        size > 0 && !ptr.is_null()
    }

    /// Total writable system RAM size exposed to `handler=1` RetroArch RAM cheats.
    pub fn system_ram_size(&self) -> usize {
        if !self.game_loaded {
            return 0;
        }
        let mmap_total: usize = CB_STATE.with(|cell| {
            cell.borrow()
                .ram_regions
                .iter()
                .fold(0usize, |acc, r| acc.saturating_add(r.len))
        });
        if mmap_total > 0 {
            return mmap_total;
        }
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_SYSTEM_RAM) };
        if ptr.is_null() {
            return 0;
        }
        unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_SYSTEM_RAM) }
    }

    /// Read a byte from the linear RAM address space used by `handler=1` cheats (for testing/inspection).
    pub fn read_system_ram_byte(&self, address: usize) -> Option<u8> {
        let regions = self.collect_ram_regions();
        let (base, offset) = seek_ram_region(&regions, address, 1)?;
        Some(unsafe { *base.add(offset) })
    }

    /// Apply all enabled `handler=1` RetroArch RAM cheats directly against the core's RAM regions.
    /// Returns the number of RAM write operations performed.
    pub fn apply_retro_cheats(&mut self, cheats: &CheatSet) -> usize {
        if !self.game_loaded || !cheats.has_enabled_retro_cheats() {
            return 0;
        }
        let regions = self.collect_ram_regions();
        if regions.is_empty() {
            return 0;
        }
        unsafe { apply_retro_cheats_raw(cheats, &regions) }
    }

    fn collect_ram_regions(&self) -> Vec<RamRegion> {
        let mapped = CB_STATE.with(|cell| cell.borrow().ram_regions.clone());
        if !mapped.is_empty() {
            return mapped;
        }
        let size = unsafe { (self.fns.get_memory_size)(RETRO_MEMORY_SYSTEM_RAM) };
        let ptr = unsafe { (self.fns.get_memory_data)(RETRO_MEMORY_SYSTEM_RAM) };
        if size > 0 && !ptr.is_null() {
            vec![RamRegion { base: ptr as *mut u8, len: size }]
        } else {
            Vec::new()
        }
    }

    pub fn set_skip_2d_when_layers(&self, skip: bool) {
        CB_STATE.with(|cell| {
            cell.borrow_mut().skip_2d_when_layers = skip;
        });
    }

    pub fn copy_video_frame(&self, dst: &mut VideoFrame) -> bool {
        copy_video_frame_from_cb(dst)
    }

    pub fn copy_layer_frame(&self, dst: &mut LayerFrame) -> bool {
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            if !st.layers_dirty {
                return false;
            }
            st.layers_dirty = false;
            dst.frame_seq = dst.frame_seq.wrapping_add(1);
            dst.fallback_2d = st.layers.fallback_2d;
            // O(1) zero-copy swap: old dst slices return to st.layers to be recycled on next frame!
            std::mem::swap(&mut dst.slices, &mut st.layers.slices);
            true
        })
    }

    pub fn take_audio(&self, out: &mut Vec<i16>) {
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            out.extend_from_slice(&st.audio);
            st.audio.clear();
        });
    }

    pub fn take_rumble(&self) -> Option<(f32, f32)> {
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            if !st.rumble.dirty {
                return None;
            }
            st.rumble.dirty = false;
            Some((st.rumble.strong, st.rumble.weak))
        })
    }
}

fn copy_video_frame_from_cb(dst: &mut VideoFrame) -> bool {
    CB_STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        if !st.video_dirty || st.video.rgba.is_empty() {
            return false;
        }
        st.video_dirty = false;
        dst.width = st.video.width;
        dst.height = st.video.height;
        // Advance consumer generation independently of callback sequence so synthesized
        // frames (e.g. HD-2D layer compositing or guard restore) never suppress fresh callbacks.
        dst.frame_seq = dst.frame_seq.wrapping_add(1);
        std::mem::swap(&mut dst.rgba, &mut st.video.rgba);
        true
    })
}

impl Drop for LibretroCore {
    fn drop(&mut self) {
        CB_STATE.with(|cell| {
            cell.borrow_mut().ram_regions.clear();
        });
        unsafe {
            if self.game_loaded {
                (self.fns.unload_game)();
            }
            (self.fns.deinit)();
        }
        if let Some(tf) = self.temp_rom_file.take() {
            let _ = std::fs::remove_file(tf);
        }
    }
}

fn search_meta(memory_search_size: u8) -> (usize, u32, u8) {
    match memory_search_size {
        0 => (1, 0x01, 1),
        1 => (1, 0x03, 2),
        2 => (1, 0x0F, 4),
        3 => (1, 0xFF, 8),
        4 => (2, 0xFFFF, 8),
        5 => (4, 0xFFFF_FFFF, 8),
        _ => (1, 0xFF, 8),
    }
}

fn seek_ram_region(regions: &[RamRegion], address: usize, size: usize) -> Option<(*mut u8, usize)> {
    let mut start = 0usize;
    for r in regions {
        if let Some(rel) = address.checked_sub(start) {
            if rel < r.len {
                if size <= r.len - rel {
                    return Some((r.base, rel));
                }
                return None;
            }
        }
        start = start.saturating_add(r.len);
    }
    None
}

fn extract_subbyte(byte: u8, addr_mask: u8) -> u32 {
    let mut out = 0u32;
    let mut out_bit = 0u32;
    for bitpos in 0..8u8 {
        if ((addr_mask >> bitpos) & 1) != 0 {
            if ((byte >> bitpos) & 1) != 0 {
                out |= 1u32 << out_bit;
            }
            out_bit += 1;
        }
    }
    out
}

fn insert_subbyte(mut cur: u8, addr_mask: u8, val: u32) -> u8 {
    let mut val_bit = 0u32;
    for bitpos in 0..8u8 {
        if ((addr_mask >> bitpos) & 1) != 0 {
            cur &= !(1u8 << bitpos);
            if ((val >> val_bit) & 1) != 0 {
                cur |= 1u8 << bitpos;
            }
            val_bit += 1;
        }
    }
    cur
}

unsafe fn apply_retro_cheats_raw(cheats: &CheatSet, regions: &[RamRegion]) -> usize {
    let total_size: usize = regions.iter().fold(0usize, |acc, r| acc.saturating_add(r.len));
    if total_size == 0 {
        return 0;
    }

    let mut writes = 0usize;
    let mut run_cheat = true;

    for entry in &cheats.entries {
        if entry.handler != CheatHandler::Retro || !entry.enabled {
            continue;
        }
        if !run_cheat {
            run_cheat = true;
            continue;
        }

        let (bytes_per_item, mask, bits) = search_meta(entry.memory_search_size);
        let mut idx = entry.address as usize;
        let Some((base, rel)) = seek_ram_region(regions, idx, bytes_per_item) else {
            if matches!(
                entry.cheat_type,
                CheatOp::RunNextIfEq
                    | CheatOp::RunNextIfNeq
                    | CheatOp::RunNextIfLt
                    | CheatOp::RunNextIfGt
            ) {
                run_cheat = false;
            }
            continue;
        };

        let mut addr_mask = entry.address_bit_position;
        if bits < 8 && addr_mask == 0 {
            addr_mask = mask as u8;
        }

        let curr_val: u32 = match bytes_per_item {
            2 => {
                let b0 = unsafe { *base.add(rel) } as u32;
                let b1 = unsafe { *base.add(rel + 1) } as u32;
                if entry.big_endian { (b0 << 8) | b1 } else { b0 | (b1 << 8) }
            }
            4 => {
                let b0 = unsafe { *base.add(rel) } as u32;
                let b1 = unsafe { *base.add(rel + 1) } as u32;
                let b2 = unsafe { *base.add(rel + 2) } as u32;
                let b3 = unsafe { *base.add(rel + 3) } as u32;
                if entry.big_endian {
                    (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
                } else {
                    b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
                }
            }
            _ => {
                let raw = unsafe { *base.add(rel) };
                if bits < 8 {
                    extract_subbyte(raw, addr_mask)
                } else {
                    u32::from(raw)
                }
            }
        };

        let mut set_value = false;
        let mut value_to_set = 0u32;
        match entry.cheat_type {
            CheatOp::Disabled => {}
            CheatOp::SetToValue => {
                set_value = true;
                value_to_set = entry.value;
            }
            CheatOp::IncreaseValue => {
                set_value = true;
                value_to_set = curr_val.wrapping_add(entry.value);
            }
            CheatOp::DecreaseValue => {
                set_value = true;
                value_to_set = curr_val.wrapping_sub(entry.value);
            }
            CheatOp::RunNextIfEq => {
                if curr_val != entry.value {
                    run_cheat = false;
                }
            }
            CheatOp::RunNextIfNeq => {
                if curr_val == entry.value {
                    run_cheat = false;
                }
            }
            CheatOp::RunNextIfLt => {
                // RetroArch semantics: RUN_NEXT_IF_LT holds when cheat.value < curr_val.
                if !(entry.value < curr_val) {
                    run_cheat = false;
                }
            }
            CheatOp::RunNextIfGt => {
                // RetroArch semantics: RUN_NEXT_IF_GT holds when cheat.value > curr_val.
                if !(entry.value > curr_val) {
                    run_cheat = false;
                }
            }
        }

        if !set_value {
            continue;
        }
        if mask != 0 && mask != u32::MAX {
            value_to_set &= mask;
        }

        let repeats = entry.repeat_count.clamp(1, 1024);

        for _ in 0..repeats {
            let Some((wbase, wrel)) = seek_ram_region(regions, idx, bytes_per_item) else {
                break;
            };
            match bytes_per_item {
                2 => {
                    if entry.big_endian {
                        unsafe {
                            *wbase.add(wrel) = ((value_to_set >> 8) & 0xFF) as u8;
                            *wbase.add(wrel + 1) = (value_to_set & 0xFF) as u8;
                        }
                    } else {
                        unsafe {
                            *wbase.add(wrel) = (value_to_set & 0xFF) as u8;
                            *wbase.add(wrel + 1) = ((value_to_set >> 8) & 0xFF) as u8;
                        }
                    }
                }
                4 => {
                    if entry.big_endian {
                        unsafe {
                            *wbase.add(wrel) = ((value_to_set >> 24) & 0xFF) as u8;
                            *wbase.add(wrel + 1) = ((value_to_set >> 16) & 0xFF) as u8;
                            *wbase.add(wrel + 2) = ((value_to_set >> 8) & 0xFF) as u8;
                            *wbase.add(wrel + 3) = (value_to_set & 0xFF) as u8;
                        }
                    } else {
                        unsafe {
                            *wbase.add(wrel) = (value_to_set & 0xFF) as u8;
                            *wbase.add(wrel + 1) = ((value_to_set >> 8) & 0xFF) as u8;
                            *wbase.add(wrel + 2) = ((value_to_set >> 16) & 0xFF) as u8;
                            *wbase.add(wrel + 3) = ((value_to_set >> 24) & 0xFF) as u8;
                        }
                    }
                }
                _ => {
                    if bits < 8 {
                        let cur = unsafe { *wbase.add(wrel) };
                        unsafe { *wbase.add(wrel) = insert_subbyte(cur, addr_mask, value_to_set) };
                    } else {
                        unsafe { *wbase.add(wrel) = (value_to_set & 0xFF) as u8 };
                    }
                }
            }
            writes += 1;

            value_to_set = value_to_set.wrapping_add_signed(entry.repeat_add_to_value);
            if mask != 0 && mask != u32::MAX {
                value_to_set &= mask;
            }
            if bits < 8 {
                let shift = bits as u32;
                for _ in 0..entry.repeat_add_to_address.min(64) {
                    addr_mask = addr_mask.wrapping_shl(shift);
                    if addr_mask == 0 {
                        addr_mask = mask as u8;
                        idx = idx.saturating_add(1);
                    }
                }
            } else {
                idx = idx.saturating_add(
                    (entry.repeat_add_to_address as usize).saturating_mul(bytes_per_item),
                );
            }
            idx %= total_size;
        }
    }
    writes
}

/// Safe slice-based wrapper around the RetroArch `handler=1` RAM engine (used by unit tests).
pub fn apply_retro_cheats_to_slices(cheats: &CheatSet, slices: &mut [&mut [u8]]) -> usize {
    let regions: Vec<RamRegion> = slices
        .iter_mut()
        .filter(|s| !s.is_empty())
        .map(|s| RamRegion { base: s.as_mut_ptr(), len: s.len() })
        .collect();
    if regions.is_empty() {
        return 0;
    }
    unsafe { apply_retro_cheats_raw(cheats, &regions) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_2d_when_layers_still_updates_layers_every_frame() {
        CB_STATE.with(|cell| {
            *cell.borrow_mut() = CallbackState::default();
            let mut st = cell.borrow_mut();
            st.pixel_format = RETRO_PIXEL_FORMAT_XRGB8888;
            st.layers_requested = true;
            st.skip_2d_when_layers = true;
            st.video.width = 4;
            st.video.height = 4;
            st.video.rgba = vec![255; 4 * 4 * 4];
            st.video.frame_seq = 1;
        });

        let px = [0xFFFF_FFFFu32; 16];
        let raw_slice = GizletLayerSliceRaw {
            kind: 0,
            rgba: px.as_ptr(),
            width: 4,
            height: 4,
            stride_px: 4,
            depth_hint: -0.6,
            cast_shadow: 0,
        };
        let video_buf = [0x00FF_0000u32; 16];

        for expected_seq in 1..=5u64 {
            unsafe {
                on_gizlet_layers(&raw_slice, 1, 0);
                on_video_refresh(video_buf.as_ptr() as *const c_void, 4, 4, 4 * 4);
            }
            CB_STATE.with(|cell| {
                let st = cell.borrow();
                assert_eq!(st.layers.frame_seq, expected_seq, "layers must update every frame");
                assert_eq!(st.video.frame_seq, 1, "2D video conversion should be skipped while layers are active");
            });
        }

        // On 2D fallback (e.g. Mode 7), 2D video conversion must resume immediately.
        unsafe {
            on_gizlet_layers(std::ptr::null(), 0, 1);
            on_video_refresh(video_buf.as_ptr() as *const c_void, 4, 4, 4 * 4);
        }
        CB_STATE.with(|cell| {
            let st = cell.borrow();
            assert!(st.layers.fallback_2d);
            assert_eq!(st.video.frame_seq, 2, "2D video conversion must run on fallback_2d");
        });
    }

    #[test]
    fn synthesized_frame_seq_never_suppresses_fresh_video_callback() {
        CB_STATE.with(|cell| {
            *cell.borrow_mut() = CallbackState::default();
            cell.borrow_mut().pixel_format = RETRO_PIXEL_FORMAT_XRGB8888;
        });

        let mut dst = VideoFrame::default();
        let frame1 = [0x0011_2233u32; 4];
        let frame2 = [0x00AA_BBCCu32; 4];

        // Callback #1 -> consumed into dst (dst.frame_seq becomes 1).
        unsafe { on_video_refresh(frame1.as_ptr() as *const c_void, 2, 2, 8) };
        assert!(copy_video_frame_from_cb(&mut dst));
        assert_eq!(dst.frame_seq, 1);

        // Simulate HD-2D screenshot compositing bumping dst.frame_seq to 2 while callback seq stays 1.
        dst.frame_seq = dst.frame_seq.wrapping_add(1);
        assert_eq!(dst.frame_seq, 2);

        // Callback #2 (e.g. next rewind capture) bumps callback seq to 2; must STILL be consumed!
        unsafe { on_video_refresh(frame2.as_ptr() as *const c_void, 2, 2, 8) };
        CB_STATE.with(|cell| assert_eq!(cell.borrow().video.frame_seq, 2));
        assert!(
            copy_video_frame_from_cb(&mut dst),
            "fresh callback must not be suppressed by synthesized frame_seq"
        );
        assert_eq!(dst.frame_seq, 3);
        assert_eq!(&dst.rgba[0..4], &[0xAA, 0xBB, 0xCC, 255]);
    }

    #[test]
    fn set_variables_registers_defaults_without_overwriting_overrides() {
        CB_STATE.with(|cell| {
            let mut st = cell.borrow_mut();
            *st = CallbackState::default();
            st.vars.insert("snes9x_2010_region".to_string(), CString::new("pal").unwrap());
        });

        let k1 = CString::new("snes9x_2010_overclock").unwrap();
        let v1 = CString::new("SuperFX Overclock; disabled|enabled").unwrap();
        let k2 = CString::new("snes9x_2010_region").unwrap();
        let v2 = CString::new("Region; auto|ntsc|pal").unwrap();
        let k3 = CString::new("wswan_rotate_display").unwrap();
        let v3 = CString::new("Display Rotation;manual|landscape|portrait").unwrap();
        let vars = [
            RetroVariable { key: k1.as_ptr(), value: v1.as_ptr() },
            RetroVariable { key: k2.as_ptr(), value: v2.as_ptr() },
            RetroVariable { key: k3.as_ptr(), value: v3.as_ptr() },
            RetroVariable { key: std::ptr::null(), value: std::ptr::null() },
        ];
        unsafe {
            assert!(on_environment(RETRO_ENVIRONMENT_SET_VARIABLES, vars.as_ptr() as *mut c_void));
            let mut q1 = RetroVariable { key: k1.as_ptr(), value: std::ptr::null() };
            assert!(on_environment(RETRO_ENVIRONMENT_GET_VARIABLE, &mut q1 as *mut _ as *mut c_void));
            assert_eq!(CStr::from_ptr(q1.value).to_str().unwrap(), "disabled");

            let mut q2 = RetroVariable { key: k2.as_ptr(), value: std::ptr::null() };
            assert!(on_environment(RETRO_ENVIRONMENT_GET_VARIABLE, &mut q2 as *mut _ as *mut c_void));
            assert_eq!(CStr::from_ptr(q2.value).to_str().unwrap(), "pal");

            let mut q3 = RetroVariable { key: k3.as_ptr(), value: std::ptr::null() };
            assert!(on_environment(RETRO_ENVIRONMENT_GET_VARIABLE, &mut q3 as *mut _ as *mut c_void));
            assert_eq!(CStr::from_ptr(q3.value).to_str().unwrap(), "manual");

            assert!(!on_environment(RETRO_ENVIRONMENT_SET_ROTATION, std::ptr::null_mut()));
        }
    }

    #[test]
    fn retro_ram_cheats_patch_multi_region_bit_width_endian_repeat_and_conditionals() {
        let mut r0 = vec![0u8; 32];
        let mut r1 = vec![0u8; 32];
        r0[4] = 0xA0; // high nibble 0xA, low nibble 0x0
        r0[10] = 5;   // condition target

        let cht = r#"
cheats = 6
cheat0_desc = "4-bit low nibble"
cheat0_handler = 1
cheat0_address = 4
cheat0_value = 9
cheat0_memory_search_size = 2
cheat0_address_bit_position = 15
cheat0_enable = true
cheat1_desc = "16-bit big endian in region 1"
cheat1_handler = 1
cheat1_address = 34
cheat1_value = 0x1234
cheat1_memory_search_size = 4
cheat1_big_endian = true
cheat1_enable = true
cheat2_desc = "Repeat 3x 8-bit"
cheat2_handler = 1
cheat2_address = 16
cheat2_value = 10
cheat2_memory_search_size = 3
cheat2_repeat_count = 3
cheat2_repeat_add_to_address = 2
cheat2_repeat_add_to_value = 5
cheat2_enable = true
cheat3_desc = "Conditional false (skip next)"
cheat3_handler = 1
cheat3_address = 10
cheat3_value = 99
cheat3_cheat_type = 4
cheat3_enable = true
cheat4_desc = "Should be skipped"
cheat4_handler = 1
cheat4_address = 11
cheat4_value = 77
cheat4_enable = true
cheat5_desc = "Out of bounds must not crash"
cheat5_handler = 1
cheat5_address = 9999
cheat5_value = 1
cheat5_enable = true
"#;
        let cs = CheatSet::parse(cht);
        let writes = apply_retro_cheats_to_slices(&cs, &mut [&mut r0, &mut r1]);
        assert_eq!(writes, 5);
        assert_eq!(r0[4], 0xA9, "high nibble preserved, low nibble set to 9");
        assert_eq!(&r1[2..4], &[0x12, 0x34], "16-bit big-endian across second region");
        assert_eq!((r0[16], r0[18], r0[20]), (10, 15, 20), "repeat stride and value delta");
        assert_eq!(r0[11], 0, "cheat4 must be skipped when cheat3 condition is false");
    }

    #[test]
    fn retro_ram_subbyte_high_nibble_repeats_arithmetic_and_conditionals() {
        let mut ram = vec![0u8; 16];
        ram[0] = 0x0A; // high nibble 0x0, low nibble 0xA -> set high nibble to 9 => 0x9A
        ram[1] = 0x00; // 4-bit repeat x3 across low nibble, high nibble, next byte low nibble
        ram[2] = 0xB0; // next byte high nibble 0xB must be preserved => 0xB9
        ram[4] = 0xA9; // low nibble == 9 (with non-zero high nibble 0xA)
        ram[5] = 0x4C; // high nibble == 4 -> increase by 2 => 0x6C
        ram[6] = 0x00; // 1-bit repeat x2 starting at bit 3 (0x08) => 0x18

        let cht = r#"
cheats = 8
cheat0_desc = "4-bit high nibble set"
cheat0_handler = 1
cheat0_address = 0
cheat0_value = 9
cheat0_memory_search_size = 2
cheat0_address_bit_position = 240
cheat0_enable = true
cheat1_desc = "4-bit consecutive repeat across nibbles and byte boundary"
cheat1_handler = 1
cheat1_address = 1
cheat1_value = 9
cheat1_memory_search_size = 2
cheat1_address_bit_position = 15
cheat1_repeat_count = 3
cheat1_repeat_add_to_address = 1
cheat1_enable = true
cheat2_desc = "4-bit low nibble conditional EQ matches 0xA9"
cheat2_handler = 1
cheat2_address = 4
cheat2_value = 9
cheat2_memory_search_size = 2
cheat2_address_bit_position = 15
cheat2_cheat_type = 4
cheat2_enable = true
cheat3_desc = "Runs because low nibble == 9"
cheat3_handler = 1
cheat3_address = 8
cheat3_value = 0x55
cheat3_enable = true
cheat4_desc = "4-bit high nibble conditional EQ matches 0xA9"
cheat4_handler = 1
cheat4_address = 4
cheat4_value = 10
cheat4_memory_search_size = 2
cheat4_address_bit_position = 240
cheat4_cheat_type = 4
cheat4_enable = true
cheat5_desc = "4-bit high nibble arithmetic IncreaseValue 4 + 2 = 6"
cheat5_handler = 1
cheat5_address = 5
cheat5_value = 2
cheat5_memory_search_size = 2
cheat5_address_bit_position = 240
cheat5_cheat_type = 2
cheat5_enable = true
cheat6_desc = "4-bit high nibble conditional false skips next"
cheat6_handler = 1
cheat6_address = 4
cheat6_value = 9
cheat6_memory_search_size = 2
cheat6_address_bit_position = 240
cheat6_cheat_type = 4
cheat6_enable = true
cheat7_desc = "Must be skipped"
cheat7_handler = 1
cheat7_address = 9
cheat7_value = 0xEE
cheat7_enable = true
"#;
        let cs = CheatSet::parse(cht);
        apply_retro_cheats_to_slices(&cs, &mut [&mut ram]);
        assert_eq!(ram[0], 0x9A, "high nibble must shift value into 0xF0 preserving low nibble");
        assert_eq!(ram[1], 0x99, "4-bit repeat x2 must write 0x99 across low and high nibbles");
        assert_eq!(ram[2], 0xB9, "3rd 4-bit repeat must wrap to next byte low nibble preserving 0xB0");
        assert_eq!(ram[8], 0x55, "low-nibble conditional == 9 must match byte 0xA9");
        assert_eq!(ram[5], 0x6C, "high-nibble IncreaseValue 4+2 must yield 0x6C");
        assert_eq!(ram[9], 0x00, "high-nibble conditional == 9 must be false on byte 0xA9");

        // Verify 1-bit repeat shifts normalized bit value across bit positions.
        let cht_1bit = r#"
cheats = 1
cheat0_desc = "1-bit repeat x2 at bit 3"
cheat0_handler = 1
cheat0_address = 6
cheat0_value = 1
cheat0_memory_search_size = 0
cheat0_address_bit_position = 8
cheat0_repeat_count = 2
cheat0_repeat_add_to_address = 1
cheat0_enable = true
"#;
        let cs1 = CheatSet::parse(cht_1bit);
        apply_retro_cheats_to_slices(&cs1, &mut [&mut ram]);
        assert_eq!(ram[6], 0x18, "1-bit repeat at 0x08 then 0x10 must write 0x18");
    }

    #[test]
    fn memory_map_callback_records_only_system_ram_descriptors() {
        CB_STATE.with(|cell| *cell.borrow_mut() = CallbackState::default());
        let mut sys_buf = [0u8; 64];
        let mut vram_buf = [0u8; 64];
        let descs = [
            RetroMemoryDescriptor {
                flags: RETRO_MEMDESC_SYSTEM_RAM,
                ptr: sys_buf.as_mut_ptr() as *mut c_void,
                offset: 8,
                start: 0,
                select: 0,
                disconnect: 0,
                len: 32,
                addrspace: std::ptr::null(),
            },
            RetroMemoryDescriptor {
                flags: 1 << 4, // VIDEO_RAM (must be ignored)
                ptr: vram_buf.as_mut_ptr() as *mut c_void,
                offset: 0,
                start: 0,
                select: 0,
                disconnect: 0,
                len: 64,
                addrspace: std::ptr::null(),
            },
        ];
        let map = RetroMemoryMap {
            descriptors: descs.as_ptr(),
            num_descriptors: descs.len() as c_uint,
        };
        unsafe {
            assert!(on_environment(
                RETRO_ENVIRONMENT_SET_MEMORY_MAPS,
                &map as *const _ as *mut c_void
            ));
        }
        CB_STATE.with(|cell| {
            let st = cell.borrow();
            assert_eq!(st.ram_regions.len(), 1);
            assert_eq!(st.ram_regions[0].len, 32);
            assert_eq!(st.ram_regions[0].base, unsafe { sys_buf.as_mut_ptr().add(8) });
        });
        CB_STATE.with(|cell| cell.borrow_mut().ram_regions.clear());
    }
}
