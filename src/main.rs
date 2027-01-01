//! RAG · Retro Again (`io.gizlet.runtime-rag`)
//!
//! Cross-platform native retro game runtime for Gizlet OS (ARM64), macOS, Windows, and WASM.

use gizlet_device_input::Button as GButton;
use rag_core::libretro::{
    RETRO_DEVICE_ID_JOYPAD_A, RETRO_DEVICE_ID_JOYPAD_B, RETRO_DEVICE_ID_JOYPAD_DOWN,
    RETRO_DEVICE_ID_JOYPAD_L, RETRO_DEVICE_ID_JOYPAD_LEFT, RETRO_DEVICE_ID_JOYPAD_R,
    RETRO_DEVICE_ID_JOYPAD_RIGHT, RETRO_DEVICE_ID_JOYPAD_SELECT, RETRO_DEVICE_ID_JOYPAD_START,
    RETRO_DEVICE_ID_JOYPAD_UP, RETRO_DEVICE_ID_JOYPAD_X, RETRO_DEVICE_ID_JOYPAD_Y,
};
use rag_core::rom::load_rom_file;
use rag_core::wsola::OUTPUT_SAMPLE_RATE;
use rag_core::{
    AspectMode, CheatsDb, CoreId, DisplayModeId, EmulatorSession, GbPaletteId, Hd2dViewPreset,
    NesPaletteId, PlayMode, R2Action,
};
use rag_render::{mode_short_label, view_preset_label, RenderParams, StageRenderer};
use rag_ui::{
    apply_overlay_msg_with_cheats, rag_theme, HudTimeline, OverlayMsg, OverlayView, PowerLease,
    RagControls, UiStrings, CHEATS_TAB_INDEX,
};
use raylib_sys::{self as ffi, ConfigFlags as F};
use rayui::paint::Painter;
use rayui::platform::fonts::{Fonts, Weight};
#[cfg(target_os = "emscripten")]
use std::collections::VecDeque;
use std::ffi::{c_void, CString};
use std::path::PathBuf;
#[cfg(not(target_os = "emscripten"))]
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "emscripten"))]
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const KMS: bool = cfg!(feature = "gizlet-os");
const VERSION: &str = match option_env!("GIZLET_APP_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

static STOP_SIGNAL: AtomicBool = AtomicBool::new(false);

#[cfg(all(unix, not(target_os = "emscripten")))]
extern "C" fn on_term_signal(_sig: libc::c_int) {
    STOP_SIGNAL.store(true, Ordering::SeqCst);
}

#[cfg(all(unix, not(target_os = "emscripten")))]
fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGTERM, on_term_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_term_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        libc::signal(libc::SIGTTIN, libc::SIG_IGN);
    }
}

#[cfg(not(all(unix, not(target_os = "emscripten"))))]
fn install_signal_handlers() {}

#[derive(Clone, Debug)]
struct ScriptAction {
    start_frame: u64,
    end_frame: u64,
    bits: u16,
}

#[derive(Clone, Debug)]
struct CliOpts {
    rom_path: PathBuf,
    core_override: Option<CoreId>,
    cores_dir: Option<PathBuf>,
    save_dir: Option<PathBuf>,
    cheats_db_path: Option<PathBuf>,
    headless: bool,
    hidden: bool,
    max_frames: Option<u64>,
    capture_path: Option<PathBuf>,
    mode_override: Option<DisplayModeId>,
    aspect_override: Option<AspectMode>,
    view_override: Option<Hd2dViewPreset>,
    gb_palette: Option<GbPaletteId>,
    nes_palette: Option<NesPaletteId>,
    hd2d_tilt: Option<(f32, f32)>,
    open_overlay_at: Option<u64>,
    overlay_tab: usize,
    open_rewind_at: Option<u64>,
    bullet_time: bool,
    no_auto_resume: bool,
    mute: bool,
    verbose: bool,
    profile: bool,
    window_size: Option<(i32, i32)>,
    script: Vec<ScriptAction>,
}

fn parse_display_mode(s: &str) -> Option<DisplayModeId> {
    match s.trim().to_ascii_lowercase().as_str() {
        "sharp" | "pixel" | "sharp-pixel" => Some(DisplayModeId::SharpPixel),
        "crt" | "light-crt" => Some(DisplayModeId::LightCrt),
        "gb" | "gb-glass" | "gb-micro-relief" => Some(DisplayModeId::GbMicroRelief),
        "gba" | "gba-lcd" => Some(DisplayModeId::GbaLcd),
        "green" | "retro-green" | "retro-green-lcd" | "gba-green" => Some(DisplayModeId::RetroGreenLcd),
        "amber" | "pocket-amber" | "pocket-amber-lcd" => Some(DisplayModeId::PocketAmberLcd),
        "hd2d" | "hd2d-dynamic" => Some(DisplayModeId::Hd2dDynamic),
        "hd2d-static" => Some(DisplayModeId::Hd2dStatic),
        _ => None,
    }
}

fn parse_aspect_mode(s: &str) -> Option<AspectMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "native" | "core" | "auto" => Some(AspectMode::Native),
        "4:3" | "4x3" | "4-3" | "four-three" => Some(AspectMode::Ratio4x3),
        "full" | "stretch" | "fill" => Some(AspectMode::Full),
        "integer" | "int" | "pixel" => Some(AspectMode::Integer),
        _ => None,
    }
}

fn parse_hd2d_view(s: &str) -> Option<Hd2dViewPreset> {
    match s.trim().to_ascii_lowercase().as_str() {
        "auto" | "front" | "theater" => Some(Hd2dViewPreset::Auto),
        "top" | "diorama" | "diorama-top" => Some(Hd2dViewPreset::DioramaTop),
        "left" | "left-3d" | "left3d" => Some(Hd2dViewPreset::Left3d),
        "right" | "right-3d" | "right3d" => Some(Hd2dViewPreset::Right3d),
        "wide" | "stage" | "wide-stage" => Some(Hd2dViewPreset::WideStage),
        _ => None,
    }
}

fn parse_gb_palette(s: &str) -> Option<GbPaletteId> {
    match s.trim().to_ascii_lowercase().as_str() {
        "dmg" | "dmg-green" => Some(GbPaletteId::DmgGreen),
        "pocket" | "pocket-olive" => Some(GbPaletteId::PocketOlive),
        "light" | "gb-light" | "gb-light-cyan" => Some(GbPaletteId::GbLightCyan),
        "gray" | "classic-gray" => Some(GbPaletteId::ClassicGray),
        _ => None,
    }
}

fn parse_nes_palette(s: &str) -> Option<NesPaletteId> {
    match s.trim().to_ascii_lowercase().as_str() {
        "canonical" => Some(NesPaletteId::Canonical),
        "consumer" => Some(NesPaletteId::Consumer),
        "rgb" | "pvm" | "pvm-rgb" => Some(NesPaletteId::PvmRgb),
        "sony" | "cxa" | "sony-cxa" => Some(NesPaletteId::SonyCxa),
        _ => None,
    }
}

/// Parse scripted button holds like `start@40+10,right+a@120+45` into frame ranges.
fn parse_script(spec: &str) -> Vec<ScriptAction> {
    let mut out = Vec::new();
    for item in spec.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let Some((btns_s, timing)) = item.split_once('@') else {
            continue;
        };
        let (start_s, dur_s) = timing.split_once('+').unwrap_or((timing, "10"));
        let Ok(start_frame) = start_s.parse::<u64>() else { continue };
        let Ok(dur) = dur_s.parse::<u64>() else { continue };
        let mut bits = 0u16;
        for b in btns_s.split('+') {
            let id = match b.trim().to_ascii_lowercase().as_str() {
                "a" => Some(RETRO_DEVICE_ID_JOYPAD_A),
                "b" => Some(RETRO_DEVICE_ID_JOYPAD_B),
                "x" => Some(RETRO_DEVICE_ID_JOYPAD_X),
                "y" => Some(RETRO_DEVICE_ID_JOYPAD_Y),
                "up" => Some(RETRO_DEVICE_ID_JOYPAD_UP),
                "down" => Some(RETRO_DEVICE_ID_JOYPAD_DOWN),
                "left" => Some(RETRO_DEVICE_ID_JOYPAD_LEFT),
                "right" => Some(RETRO_DEVICE_ID_JOYPAD_RIGHT),
                "start" => Some(RETRO_DEVICE_ID_JOYPAD_START),
                "select" => Some(RETRO_DEVICE_ID_JOYPAD_SELECT),
                "l" | "l1" => Some(RETRO_DEVICE_ID_JOYPAD_L),
                "r" | "r1" => Some(RETRO_DEVICE_ID_JOYPAD_R),
                _ => None,
            };
            if let Some(bit) = id {
                bits |= 1u16 << bit;
            }
        }
        if bits != 0 {
            out.push(ScriptAction {
                start_frame,
                end_frame: start_frame.saturating_add(dur.max(1)),
                bits,
            });
        }
    }
    out
}

fn print_usage() {
    eprintln!(
        "RAG · Retro Again (io.gizlet.runtime-rag {VERSION})\n\
         Usage:\n\
           rag run [OPTIONS] <rom_path>\n\
           rag --version | --help\n\n\
         Options:\n\
           --core <nestopia|gambatte|mgba|snes9x2010|beetle_pce_fast|beetle_wswan|genesis_plus_gx|picodrive|stella2014|mednafen_ngp|handy|mednafen_vb|gw|bluemsx|fake08>  Select core (default: auto-infer)\n\
           --cores-dir <dir>                               Directory containing *_libretro cores\n\
           --save <dir>                                    Save directory (default: $GIZLET_SAVE_DIR)\n\
           --cheats-db <path>                              Offline cheats.ragdb path (default: auto-locate)\n\
           --mode <sharp-pixel|light-crt|gb-micro-relief|gba-lcd|retro-green-lcd|pocket-amber-lcd|hd2d-static|hd2d-dynamic>\n\
           --aspect <native|4:3|full|integer>              Viewport aspect / scaling mode\n\
           --view <auto|top|left|right|wide>               HD-2D 3D camera angle preset\n\
           --gb-palette <dmg-green|pocket-olive|gb-light-cyan|classic-gray>\n\
           --nes-palette <canonical|consumer|pvm-rgb|sony-cxa>\n\
           --headless                                      Run without GPU/window/audio (CI smoke)\n\
           --hidden                                        Run with hidden window (macOS screenshot tests)\n\
           --max-frames <N>                                Exit after N emulated frames\n\
           --capture <out.png>                             Capture rendered GPU frame at --max-frames\n\
           --script <btn@frame+dur,...>                    Scripted button inputs for testing\n\
           --tilt <x,y>                                    Force HD-2D tilt for deterministic capture\n\
           --open-overlay-at <frame>                       Open native rayui L2 overlay at frame\n\
           --open-rewind-at <frame>                        Open visual rewind timeline at frame\n\
           --bullet-time                                   Run in 0.35x WSOLA Bullet Time\n\
           --window <WxH>                                  Desktop window size (default: 960x720)\n\
           --no-auto-resume                                Skip loading auto.state on startup\n\
           --mute                                          Disable audio output\n\
           --verbose                                       Enable verbose core and runtime logs"
    );
}

fn parse_cli() -> Result<Option<CliOpts>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        #[cfg(target_os = "emscripten")]
        {
            return Ok(Some(CliOpts {
                rom_path: PathBuf::from("/rom/rom.bin"),
                core_override: None,
                cores_dir: None,
                save_dir: Some(PathBuf::from("/save")),
                cheats_db_path: None,
                headless: false,
                hidden: false,
                max_frames: None,
                capture_path: None,
                mode_override: None,
                aspect_override: None,
                view_override: None,
                gb_palette: None,
                nes_palette: None,
                hd2d_tilt: None,
                open_overlay_at: None,
                overlay_tab: 0,
                open_rewind_at: None,
                bullet_time: false,
                no_auto_resume: false,
                mute: false,
                verbose: false,
                profile: false,
                window_size: None,
                script: Vec::new(),
            }));
        }
        #[cfg(not(target_os = "emscripten"))]
        {
            print_usage();
            return Ok(None);
        }
    }

    let mut i = 0;
    if args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        print_usage();
        return Ok(None);
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("io.gizlet.runtime-rag {VERSION}");
        return Ok(None);
    }
    if args[0] == "run" {
        i = 1;
    }

    let mut opts = CliOpts {
        rom_path: PathBuf::new(),
        core_override: None,
        cores_dir: std::env::var_os("RAG_CORES_DIR").map(PathBuf::from),
        save_dir: std::env::var_os("GIZLET_SAVE_DIR").map(PathBuf::from),
        cheats_db_path: std::env::var_os("RAG_CHEATS_DB").map(PathBuf::from),
        headless: false,
        hidden: std::env::var("RAG_HIDDEN").is_ok_and(|v| v == "1"),
        max_frames: None,
        capture_path: None,
        mode_override: None,
        aspect_override: None,
        view_override: None,
        gb_palette: None,
        nes_palette: None,
        hd2d_tilt: None,
        open_overlay_at: None,
        overlay_tab: 0,
        open_rewind_at: None,
        bullet_time: false,
        no_auto_resume: false,
        mute: std::env::var("RAG_MUTE").is_ok_and(|v| v == "1"),
        verbose: false,
        profile: std::env::var("RAG_PROFILE").is_ok_and(|v| v == "1"),
        window_size: None,
        script: Vec::new(),
    };

    while i < args.len() {
        let a = args[i].as_str();
        let next_val = |idx: &mut usize, flag: &str| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        if a == "--help" || a == "-h" {
            print_usage();
            return Ok(None);
        } else if a == "--version" || a == "-V" {
            println!("io.gizlet.runtime-rag {VERSION}");
            return Ok(None);
        } else if a == "--headless" {
            opts.headless = true;
        } else if a == "--hidden" {
            opts.hidden = true;
        } else if a == "--bullet-time" {
            opts.bullet_time = true;
        } else if a == "--no-auto-resume" {
            opts.no_auto_resume = true;
        } else if a == "--mute" {
            opts.mute = true;
        } else if a == "--verbose" || a == "-v" {
            opts.verbose = true;
        } else if a == "--profile" {
            opts.profile = true;
        } else if let Some(val) = a.strip_prefix("--core=") {
            opts.core_override = Some(CoreId::parse_alias(val).ok_or_else(|| format!("unknown --core {val}"))?);
        } else if a == "--core" {
            let val = next_val(&mut i, "--core")?;
            opts.core_override = Some(CoreId::parse_alias(&val).ok_or_else(|| format!("unknown --core {val}"))?);
        } else if let Some(val) = a.strip_prefix("--cores-dir=") {
            opts.cores_dir = Some(PathBuf::from(val));
        } else if a == "--cores-dir" {
            opts.cores_dir = Some(PathBuf::from(next_val(&mut i, "--cores-dir")?));
        } else if let Some(val) = a.strip_prefix("--save=") {
            opts.save_dir = Some(PathBuf::from(val));
        } else if a == "--save" {
            opts.save_dir = Some(PathBuf::from(next_val(&mut i, "--save")?));
        } else if let Some(val) = a.strip_prefix("--cheats-db=") {
            opts.cheats_db_path = Some(PathBuf::from(val));
        } else if a == "--cheats-db" {
            opts.cheats_db_path = Some(PathBuf::from(next_val(&mut i, "--cheats-db")?));
        } else if let Some(val) = a.strip_prefix("--max-frames=") {
            opts.max_frames = Some(val.parse().map_err(|_| format!("invalid --max-frames {val}"))?);
        } else if a == "--max-frames" {
            let val = next_val(&mut i, "--max-frames")?;
            opts.max_frames = Some(val.parse().map_err(|_| format!("invalid --max-frames {val}"))?);
        } else if let Some(val) = a.strip_prefix("--capture=") {
            opts.capture_path = Some(PathBuf::from(val));
        } else if a == "--capture" {
            opts.capture_path = Some(PathBuf::from(next_val(&mut i, "--capture")?));
        } else if let Some(val) = a.strip_prefix("--mode=") {
            opts.mode_override = Some(parse_display_mode(val).ok_or_else(|| format!("unknown --mode {val}"))?);
        } else if a == "--mode" {
            let val = next_val(&mut i, "--mode")?;
            opts.mode_override = Some(parse_display_mode(&val).ok_or_else(|| format!("unknown --mode {val}"))?);
        } else if let Some(val) = a.strip_prefix("--aspect=") {
            opts.aspect_override = Some(parse_aspect_mode(val).ok_or_else(|| format!("unknown --aspect {val}"))?);
        } else if a == "--aspect" {
            let val = next_val(&mut i, "--aspect")?;
            opts.aspect_override = Some(parse_aspect_mode(&val).ok_or_else(|| format!("unknown --aspect {val}"))?);
        } else if let Some(val) = a.strip_prefix("--view=") {
            opts.view_override = Some(parse_hd2d_view(val).ok_or_else(|| format!("unknown --view {val}"))?);
        } else if a == "--view" {
            let val = next_val(&mut i, "--view")?;
            opts.view_override = Some(parse_hd2d_view(&val).ok_or_else(|| format!("unknown --view {val}"))?);
        } else if let Some(val) = a.strip_prefix("--gb-palette=") {
            opts.gb_palette = Some(parse_gb_palette(val).ok_or_else(|| format!("unknown --gb-palette {val}"))?);
        } else if a == "--gb-palette" {
            let val = next_val(&mut i, "--gb-palette")?;
            opts.gb_palette = Some(parse_gb_palette(&val).ok_or_else(|| format!("unknown --gb-palette {val}"))?);
        } else if let Some(val) = a.strip_prefix("--nes-palette=") {
            opts.nes_palette = Some(parse_nes_palette(val).ok_or_else(|| format!("unknown --nes-palette {val}"))?);
        } else if a == "--nes-palette" {
            let val = next_val(&mut i, "--nes-palette")?;
            opts.nes_palette = Some(parse_nes_palette(&val).ok_or_else(|| format!("unknown --nes-palette {val}"))?);
        } else if let Some(val) = a.strip_prefix("--script=") {
            opts.script = parse_script(val);
        } else if a == "--script" {
            opts.script = parse_script(&next_val(&mut i, "--script")?);
        } else if let Some(val) = a.strip_prefix("--tilt=") {
            let (xs, ys) = val.split_once(',').ok_or_else(|| format!("invalid --tilt {val}"))?;
            opts.hd2d_tilt = Some((xs.parse().unwrap_or(0.0), ys.parse().unwrap_or(0.0)));
        } else if a == "--tilt" {
            let val = next_val(&mut i, "--tilt")?;
            let (xs, ys) = val.split_once(',').ok_or_else(|| format!("invalid --tilt {val}"))?;
            opts.hd2d_tilt = Some((xs.parse().unwrap_or(0.0), ys.parse().unwrap_or(0.0)));
        } else if let Some(val) = a.strip_prefix("--open-overlay-at=") {
            opts.open_overlay_at = Some(val.parse().map_err(|_| format!("invalid --open-overlay-at {val}"))?);
        } else if a == "--open-overlay-at" {
            let val = next_val(&mut i, "--open-overlay-at")?;
            opts.open_overlay_at = Some(val.parse().map_err(|_| format!("invalid --open-overlay-at {val}"))?);
        } else if let Some(val) = a.strip_prefix("--overlay-tab=") {
            opts.overlay_tab = val.parse().map_err(|_| format!("invalid --overlay-tab {val}"))?;
        } else if a == "--overlay-tab" {
            let val = next_val(&mut i, "--overlay-tab")?;
            opts.overlay_tab = val.parse().map_err(|_| format!("invalid --overlay-tab {val}"))?;
        } else if let Some(val) = a.strip_prefix("--open-rewind-at=") {
            opts.open_rewind_at = Some(val.parse().map_err(|_| format!("invalid --open-rewind-at {val}"))?);
        } else if a == "--open-rewind-at" {
            let val = next_val(&mut i, "--open-rewind-at")?;
            opts.open_rewind_at = Some(val.parse().map_err(|_| format!("invalid --open-rewind-at {val}"))?);
        } else if let Some(val) = a.strip_prefix("--window=") {
            let (ws, hs) = val.split_once('x').ok_or_else(|| format!("invalid --window {val}"))?;
            opts.window_size = Some((ws.parse().unwrap_or(960), hs.parse().unwrap_or(720)));
        } else if a == "--window" {
            let val = next_val(&mut i, "--window")?;
            let (ws, hs) = val.split_once('x').ok_or_else(|| format!("invalid --window {val}"))?;
            opts.window_size = Some((ws.parse().unwrap_or(960), hs.parse().unwrap_or(720)));
        } else if a == "--" {
            i += 1;
            continue;
        } else if a.starts_with('-') {
            return Err(format!("unknown option: {a}"));
        } else if opts.rom_path.as_os_str().is_empty() {
            opts.rom_path = PathBuf::from(a);
        } else {
            return Err(format!("unexpected positional argument: {a}"));
        }
        i += 1;
    }

    if opts.rom_path.as_os_str().is_empty() {
        return Err("missing <rom_path>".to_string());
    }
    Ok(Some(opts))
}

#[cfg(not(target_os = "emscripten"))]
fn find_core_library(core: CoreId, explicit_dir: Option<&Path>) -> Result<PathBuf, String> {
    let fname = core.lib_filename();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = explicit_dir {
        candidates.push(dir.join(&fname));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&fname));
            candidates.push(dir.join("cores").join(&fname));
            candidates.push(dir.join("../lib/libretro").join(&fname));
            candidates.push(dir.join("../lib/aarch64-linux-gnu/libretro").join(&fname));
        }
    }
    candidates.push(PathBuf::from("/usr/lib/aarch64-linux-gnu/libretro").join(&fname));
    candidates.push(PathBuf::from("cores/build").join(&fname));
    candidates.push(PathBuf::from(&fname));

    for cand in &candidates {
        if cand.is_file() {
            return Ok(cand.clone());
        }
    }
    let tried: Vec<String> = candidates.iter().map(|p| p.display().to_string()).collect();
    Err(format!(
        "could not locate libretro core {} (searched: {})",
        fname,
        tried.join(", ")
    ))
}

fn scripted_bits_at(script: &[ScriptAction], frame: u64) -> u16 {
    let mut bits = 0u16;
    for a in script {
        if frame >= a.start_frame && frame < a.end_frame {
            bits |= a.bits;
        }
    }
    bits
}

fn open_session(opts: &CliOpts) -> Result<EmulatorSession, String> {
    #[cfg(target_os = "emscripten")]
    unsafe {
        extern "C" {
            fn rag_web_restore_saves();
        }
        rag_web_restore_saves();
    }

    let rom = load_rom_file(&opts.rom_path, opts.core_override)?;
    let static_core_id: Option<CoreId> = {
        #[cfg(feature = "core-nestopia")]
        { Some(CoreId::Nestopia) }
        #[cfg(feature = "core-gambatte")]
        { Some(CoreId::Gambatte) }
        #[cfg(feature = "core-mgba")]
        { Some(CoreId::Mgba) }
        #[cfg(not(any(feature = "core-nestopia", feature = "core-gambatte", feature = "core-mgba")))]
        { None }
    };
    let core_id = static_core_id
        .or(opts.core_override)
        .or(rom.inferred_core)
        .ok_or_else(|| {
            if CoreId::is_ambiguous_cue_path(&opts.rom_path) {
                format!(
                    "ambiguous disc image {}: pass --core genesis_plus_gx (Sega CD), --core beetle_pce_fast (PCE-CD), or --core picodrive",
                    opts.rom_path.display()
                )
            } else {
                format!("cannot infer core for {}; pass --core", opts.rom_path.display())
            }
        })?;

    let save_dir = opts.save_dir.clone().unwrap_or_else(|| {
        PathBuf::from("save").join(&rom.stem)
    });

    let allow_auto_resume = !opts.no_auto_resume && !opts.headless && opts.capture_path.is_none();
    // Gizlet OS launchers choose the opening effect, even for existing saves.
    let session_display_mode = KMS.then_some(opts.mode_override.unwrap_or(DisplayModeId::SharpPixel));

    #[cfg(feature = "static-core")]
    let mut session = EmulatorSession::open_static(
        core_id,
        rom,
        save_dir,
        opts.verbose,
        allow_auto_resume,
        session_display_mode,
    )?;

    #[cfg(not(feature = "static-core"))]
    let mut session = {
        let lib_path = find_core_library(core_id, opts.cores_dir.as_deref())?;
        EmulatorSession::open_dynamic(
            core_id,
            &lib_path,
            rom,
            save_dir,
            opts.verbose,
            allow_auto_resume,
            session_display_mode,
        )?
    };

    // Desktop and web keep their existing persistent --mode behavior.
    if let (None, Some(mode)) = (session_display_mode, opts.mode_override) {
        session.set_display_mode(mode);
    }
    if KMS && opts.verbose {
        eprintln!("[RAG] Mode: {}", session.display_mode().as_str());
    }
    if let Some(a) = opts.aspect_override {
        session.config.aspect_mode = a;
    }
    if let Some(v) = opts.view_override {
        session.config.hd2d_view = v;
    }
    if let Some(p) = opts.gb_palette {
        session.config.gb_palette = p;
    }
    if let Some(p) = opts.nes_palette {
        session.config.nes_palette = p;
        session.apply_palette_vars();
    }
    Ok(session)
}

/// Pure CPU headless execution path for CI & QEMU Cortex-A35 120-frame verification.
fn run_headless(opts: &CliOpts) -> Result<(), String> {
    let mut session = open_session(opts)?;
    let limit = opts.max_frames.unwrap_or(120);
    let log_path = session.store.root.join("logs").join("rag.log");
    let mut log_lines = Vec::new();
    let header = format!(
        "[RAG] Core: {} ({}) | Geometry: {}x{} @ {:.2} Hz | Audio: {:.0} Hz",
        session.core.library_name,
        session.core.library_version,
        session.core.av_info.geometry.base_width,
        session.core.av_info.geometry.base_height,
        session.fps(),
        session.core.av_info.timing.sample_rate
    );
    eprintln!("{header}");
    log_lines.push(header);

    let speed = if opts.bullet_time { session.config.bullet_speed } else { 1.0 };
    let frame_dt = 1.0 / f64::from(session.fps());
    for f in 0..limit {
        if STOP_SIGNAL.load(Ordering::SeqCst) {
            break;
        }
        let bits = scripted_bits_at(&opts.script, f);
        session.step_display_tick(frame_dt, bits, speed);
    }

    let summary = format!(
        "[RAG] Content ran for {} frames | Video: {}x{} (seq {}) | Layers: {} slices (fallback={}) | Rewind: {} entries ({:.2} MiB)",
        session.frame_count,
        session.video.width,
        session.video.height,
        session.video.frame_seq,
        session.layers.slices.len(),
        session.layers.fallback_2d,
        session.rewind.len(),
        session.rewind.used_bytes() as f64 / (1024.0 * 1024.0)
    );
    eprintln!("{summary}");
    log_lines.push(summary);

    if let Some(ref cap) = opts.capture_path {
        session.ensure_video_synced();
        rag_core::replay::write_png_rgba(
            cap,
            session.video.width,
            session.video.height,
            &session.video.rgba,
        )?;
    }

    session.shutdown_save();
    let _ = std::fs::write(&log_path, log_lines.join("\n") + "\n");
    Ok(())
}

// ---------------------------------------------------------------------------
// Real-time audio streamer (48 kHz 16-bit stereo raylib AudioStream)
// ---------------------------------------------------------------------------

#[cfg(not(target_os = "emscripten"))]
mod audio_out {
    use super::*;

    /// Power-of-two ring capacity in stereo frames (16,384 frames ≈ 341 ms @ 48 kHz).
    const RING_FRAMES: usize = 16_384;
    const RING_MASK: usize = RING_FRAMES - 1;
    /// Pre-buffer before starting playback (~48 ms: absorbs ALSA 1536-frame period + first-frame shader compile).
    const PRIME_FRAMES: usize = 2_304;
    /// Steady-state DRC target fill (~50 ms: crisp latency with ample ALSA/Panfrost jitter margin).
    const TARGET_FRAMES: f64 = 2_400.0;
    /// Soft cap above which oldest excess audio is trimmed (~125 ms max latency).
    const MAX_LATENCY_FRAMES: usize = 6_000;

    struct AudioRing {
        buf: Vec<i16>,
        read: usize,
        write: usize,
        count: usize,
        primed: bool,
        active: bool,
        muted: bool,
        last_l: i16,
        last_r: i16,
        underruns: u64,
    }

    impl AudioRing {
        fn new() -> Self {
            Self {
                buf: vec![0i16; RING_FRAMES * 2],
                read: 0,
                write: 0,
                count: 0,
                primed: false,
                active: false,
                muted: false,
                last_l: 0,
                last_r: 0,
                underruns: 0,
            }
        }

        fn reset(&mut self) {
            self.read = 0;
            self.write = 0;
            self.count = 0;
            self.primed = false;
            self.underruns = 0;
        }

        fn push(&mut self, samples: &[i16]) {
            let frames = samples.len() / 2;
            if frames == 0 {
                return;
            }
            // Drop oldest frames if latency grows past soft cap.
            if self.count + frames > MAX_LATENCY_FRAMES {
                let target = TARGET_FRAMES as usize;
                let excess = (self.count + frames).saturating_sub(target);
                let drop_old = excess.min(self.count);
                self.read = (self.read + drop_old) & RING_MASK;
                self.count -= drop_old;
            }
            let free = RING_FRAMES.saturating_sub(self.count);
            let to_write = frames.min(free);
            let skip = frames - to_write;
            let src = &samples[skip * 2..];
            for i in 0..to_write {
                let dst_i = self.write * 2;
                self.buf[dst_i] = src[i * 2];
                self.buf[dst_i + 1] = src[i * 2 + 1];
                self.write = (self.write + 1) & RING_MASK;
            }
            self.count += to_write;
            if !self.primed && self.count >= PRIME_FRAMES {
                self.primed = true;
            }
        }

        fn pull(&mut self, out: &mut [i16]) {
            let frames = out.len() / 2;
            if !self.active || self.muted || !self.primed {
                // Smoothly decay last sample to 0 to eliminate click/pop on mute or pause.
                for i in 0..frames {
                    self.last_l = (self.last_l as i32 * 7 / 8) as i16;
                    self.last_r = (self.last_r as i32 * 7 / 8) as i16;
                    out[i * 2] = self.last_l;
                    out[i * 2 + 1] = self.last_r;
                }
                return;
            }

            let avail = self.count.min(frames);
            for i in 0..avail {
                let src_i = self.read * 2;
                let l = self.buf[src_i];
                let r = self.buf[src_i + 1];
                out[i * 2] = l;
                out[i * 2 + 1] = r;
                self.last_l = l;
                self.last_r = r;
                self.read = (self.read + 1) & RING_MASK;
            }
            self.count -= avail;

            if avail < frames {
                self.underruns += 1;
                self.primed = false;
                for i in avail..frames {
                    self.last_l = (self.last_l as i32 * 7 / 8) as i16;
                    self.last_r = (self.last_r as i32 * 7 / 8) as i16;
                    out[i * 2] = self.last_l;
                    out[i * 2 + 1] = self.last_r;
                }
            }
        }
    }

    static AUDIO_RING: OnceLock<Mutex<AudioRing>> = OnceLock::new();

    fn ring() -> &'static Mutex<AudioRing> {
        AUDIO_RING.get_or_init(|| Mutex::new(AudioRing::new()))
    }

    unsafe extern "C" fn audio_stream_cb(buffer_data: *mut c_void, frames: std::ffi::c_uint) {
        if buffer_data.is_null() || frames == 0 {
            return;
        }
        let out = unsafe {
            std::slice::from_raw_parts_mut(buffer_data as *mut i16, (frames as usize) * 2)
        };
        if let Ok(mut guard) = ring().lock() {
            guard.pull(out);
        } else {
            out.fill(0);
        }
    }

    pub struct AudioOutput {
        ready: bool,
        stream: ffi::AudioStream,
    }

    impl AudioOutput {
        pub fn open(muted: bool) -> Self {
            if muted {
                return Self::disabled();
            }
            unsafe {
                ffi::InitAudioDevice();
                if !ffi::IsAudioDeviceReady() {
                    return Self::disabled();
                }
                if let Ok(mut guard) = ring().lock() {
                    guard.reset();
                    guard.active = true;
                    guard.muted = false;
                }
                ffi::SetAudioStreamBufferSizeDefault(512);
                let stream = ffi::LoadAudioStream(OUTPUT_SAMPLE_RATE, 16, 2);
                ffi::SetAudioStreamCallback(stream, Some(audio_stream_cb));
                ffi::PlayAudioStream(stream);
                Self { ready: true, stream }
            }
        }

        pub fn disabled() -> Self {
            Self {
                ready: false,
                stream: ffi::AudioStream {
                    buffer: std::ptr::null_mut(),
                    processor: std::ptr::null_mut(),
                    sampleRate: 0,
                    sampleSize: 0,
                    channels: 0,
                },
            }
        }

        /// Push 48 kHz stereo samples and return a gentle Dynamic Rate Control multiplier
        /// (`0.996..=1.004`) plus `(fill_ms, underruns)` for diagnostics.
        pub fn push_and_pump(&mut self, samples: &[i16], muted: bool) -> (f64, f32, u64) {
            if !self.ready {
                return (1.0, 0.0, 0);
            }
            let Ok(mut guard) = ring().lock() else {
                return (1.0, 0.0, 0);
            };
            guard.muted = muted;
            if muted {
                guard.reset();
                return (1.0, 0.0, 0);
            }
            guard.push(samples);
            let fill = guard.count as f64;
            let underruns = guard.underruns;
            // Gentle proportional DRC (±2.0% max, matching RetroArch's timing skew range) keeps
            // the ring locked to TARGET_FRAMES (~50 ms) across 59.5–60.1 Hz & ALSA clock drift.
            let err = ((fill - TARGET_FRAMES) / TARGET_FRAMES).clamp(-1.0, 1.0);
            let nudge = 1.0 + err * 0.020;
            let fill_ms = (fill * 1000.0 / f64::from(OUTPUT_SAMPLE_RATE)) as f32;
            (nudge, fill_ms, underruns)
        }
    }

    impl Drop for AudioOutput {
        fn drop(&mut self) {
            if self.ready {
                if let Ok(mut guard) = ring().lock() {
                    guard.active = false;
                    guard.reset();
                }
                unsafe {
                    ffi::SetAudioStreamCallback(self.stream, None);
                    ffi::StopAudioStream(self.stream);
                    ffi::UnloadAudioStream(self.stream);
                    ffi::CloseAudioDevice();
                }
            }
        }
    }
}

#[cfg(target_os = "emscripten")]
mod audio_out {
    use super::*;

    // WebAudio ScriptProcessorNode uses 2048-frame periods; matching chunk size avoids raylib's
    // UpdateAudioStream zero-padding the tail of each sub-buffer.
    const AUDIO_CHUNK_FRAMES: usize = 2048;
    const AUDIO_QUEUE_MAX_SAMPLES: usize = OUTPUT_SAMPLE_RATE as usize;

    pub struct AudioOutput {
        ready: bool,
        stream: ffi::AudioStream,
        queue: VecDeque<i16>,
        chunk: Vec<i16>,
    }

    impl AudioOutput {
        pub fn open(muted: bool) -> Self {
            if muted {
                return Self::disabled();
            }
            unsafe {
                ffi::InitAudioDevice();
                if !ffi::IsAudioDeviceReady() {
                    return Self::disabled();
                }
                ffi::SetAudioStreamBufferSizeDefault(AUDIO_CHUNK_FRAMES as i32);
                let stream = ffi::LoadAudioStream(OUTPUT_SAMPLE_RATE, 16, 2);
                ffi::PlayAudioStream(stream);
                Self {
                    ready: true,
                    stream,
                    queue: VecDeque::with_capacity(AUDIO_CHUNK_FRAMES * 8),
                    chunk: vec![0i16; AUDIO_CHUNK_FRAMES * 2],
                }
            }
        }

        pub fn disabled() -> Self {
            Self {
                ready: false,
                stream: ffi::AudioStream {
                    buffer: std::ptr::null_mut(),
                    processor: std::ptr::null_mut(),
                    sampleRate: 0,
                    sampleSize: 0,
                    channels: 0,
                },
                queue: VecDeque::new(),
                chunk: Vec::new(),
            }
        }

        pub fn push_and_pump(&mut self, samples: &[i16], muted: bool) -> (f64, f32, u64) {
            if !self.ready {
                return (1.0, 0.0, 0);
            }
            if !muted {
                self.queue.extend(samples.iter().copied());
                while self.queue.len() > AUDIO_QUEUE_MAX_SAMPLES {
                    let drop_n = (self.queue.len() - AUDIO_QUEUE_MAX_SAMPLES / 2) & !1;
                    self.queue.drain(..drop_n);
                }
            } else {
                self.queue.clear();
            }

            let need = AUDIO_CHUNK_FRAMES * 2;
            unsafe {
                while ffi::IsAudioStreamProcessed(self.stream) {
                    if muted {
                        self.chunk.fill(0);
                    } else if self.queue.len() >= need {
                        for s in &mut self.chunk {
                            *s = self.queue.pop_front().unwrap_or(0);
                        }
                    } else {
                        // Never zero-pad partial live chunks (causes 46 Hz crackle); wait for next frame.
                        break;
                    }
                    ffi::UpdateAudioStream(
                        self.stream,
                        self.chunk.as_ptr() as *const c_void,
                        AUDIO_CHUNK_FRAMES as i32,
                    );
                }
            }
            let fill_ms = ((self.queue.len() / 2) as f32) * 1000.0 / (OUTPUT_SAMPLE_RATE as f32);
            (1.0, fill_ms, 0)
        }
    }

    impl Drop for AudioOutput {
        fn drop(&mut self) {
            if self.ready {
                unsafe {
                    ffi::StopAudioStream(self.stream);
                    ffi::UnloadAudioStream(self.stream);
                    ffi::CloseAudioDevice();
                }
            }
        }
    }
}

use audio_out::AudioOutput;

/// Guard placed as the VERY LAST field of `RagApp` so all GPU textures, shaders, fonts,
/// and audio streams drop cleanly BEFORE tearing down the render batch and closing the GL context.
struct WindowGuard {
    #[cfg(not(target_os = "emscripten"))]
    batch: Option<Box<ffi::rlRenderBatch>>,
}

impl Drop for WindowGuard {
    fn drop(&mut self) {
        #[cfg(not(target_os = "emscripten"))]
        if let Some(batch) = self.batch.take() {
            unsafe {
                ffi::rlSetRenderBatchActive(std::ptr::null_mut());
                ffi::rlUnloadRenderBatch(*batch);
            }
        }
        unsafe {
            if ffi::IsWindowReady() {
                ffi::CloseWindow();
            }
        }
    }
}

#[derive(Default)]
struct FrameProfiler {
    enabled: bool,
    frames: u32,
    ctrl_us: u64,
    emul_us: u64,
    upload_us: u64,
    draw_us: u64,
    end_us: u64,
    total_us: u64,
    worst_us: u64,
}

impl FrameProfiler {
    fn from_env() -> Self {
        Self {
            enabled: std::env::var("RAG_PROFILE").is_ok_and(|v| v == "1"),
            ..Self::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        ctrl_us: u64,
        emul_us: u64,
        upload_us: u64,
        draw_us: u64,
        end_us: u64,
        total_us: u64,
        audio_ms: f32,
        underruns: u64,
        draws: u32,
    ) {
        if !self.enabled {
            return;
        }
        self.frames += 1;
        self.ctrl_us += ctrl_us;
        self.emul_us += emul_us;
        self.upload_us += upload_us;
        self.draw_us += draw_us;
        self.end_us += end_us;
        self.total_us += total_us;
        self.worst_us = self.worst_us.max(total_us);
        if self.frames >= 120 {
            let n = f64::from(self.frames) * 1000.0;
            let avg_ms = self.total_us as f64 / n;
            let fps = if avg_ms > 0.01 { 1000.0 / avg_ms } else { 0.0 };
            eprintln!(
                "[RAG-PROF] {:.1} fps | total={:.2}ms worst={:.2}ms | ctrl={:.2} emul={:.2} up={:.2} draw={:.2} end={:.2} | draws={} audio={:.1}ms ur={}",
                fps,
                avg_ms,
                self.worst_us as f64 / 1000.0,
                self.ctrl_us as f64 / n,
                self.emul_us as f64 / n,
                self.upload_us as f64 / n,
                self.draw_us as f64 / n,
                self.end_us as f64 / n,
                draws,
                audio_ms,
                underruns,
            );
            self.frames = 0;
            self.ctrl_us = 0;
            self.emul_us = 0;
            self.upload_us = 0;
            self.draw_us = 0;
            self.end_us = 0;
            self.total_us = 0;
            self.worst_us = 0;
        }
    }
}

// ---------------------------------------------------------------------------
// Interactive / Graphical Runner (Gizlet OS, macOS, Windows, WASM)
// ---------------------------------------------------------------------------

struct RagApp {
    opts: CliOpts,
    session: EmulatorSession,
    cheats_db: Option<CheatsDb>,
    stage: StageRenderer,
    controls: RagControls,
    overlay: OverlayView,
    timeline: HudTimeline,
    painter: Painter,
    strings: UiStrings,
    audio: AudioOutput,
    power: PowerLease,
    profiler: FrameProfiler,
    bullet_toggled: bool,
    want_quit: bool,
    captured: bool,
    tick_index: u64,
    start_time: f64,
    last_tick_time: f64,
    /// MUST stay last so `CloseWindow()` runs strictly after all GPU resources drop!
    _window: WindowGuard,
}

impl RagApp {
    fn init(opts: CliOpts) -> Result<Self, String> {
        let mut session = open_session(&opts)?;
        let strings = UiStrings::from_env();

        let hidden = opts.hidden || opts.capture_path.is_some();
        let mut flags = F::FLAG_VSYNC_HINT as u32;
        if !KMS && !cfg!(target_os = "emscripten") {
            flags |= F::FLAG_WINDOW_RESIZABLE as u32 | F::FLAG_WINDOW_HIGHDPI as u32;
            if hidden {
                flags |= F::FLAG_WINDOW_HIDDEN as u32;
                // Keep macOS hidden capture/test processes completely off the Dock & menu bar!
                #[cfg(all(target_os = "macos", not(feature = "gizlet-os")))]
                unsafe {
                    extern "C" {
                        fn glfwInitHint(hint: std::ffi::c_int, value: std::ffi::c_int);
                    }
                    // GLFW_COCOA_MENUBAR = 0x00051002 -> GLFW_FALSE (0)
                    glfwInitHint(0x0005_1002, 0);
                }
            }
        }

        let title = CString::new(format!("RAG · {}", session.rom.stem)).unwrap_or_default();
        let (win_w, win_h) = if KMS {
            (0, 0)
        } else {
            #[cfg(target_os = "emscripten")]
            {
                browser_viewport_size()
            }
            #[cfg(not(target_os = "emscripten"))]
            {
                opts.window_size.unwrap_or((960, 720))
            }
        };

        let batch = unsafe {
            let level = if KMS {
                ffi::TraceLogLevel::LOG_INFO
            } else {
                ffi::TraceLogLevel::LOG_ERROR
            };
            ffi::SetTraceLogLevel(level as i32);
            ffi::SetConfigFlags(flags);
            ffi::InitWindow(win_w, win_h, title.as_ptr());
            if !ffi::IsWindowReady() || ffi::rlGetShaderIdDefault() == 0 {
                return Err("RAG: display/OpenGL context could not be initialized".to_string());
            }
            if KMS {
                ffi::SetTraceLogLevel(ffi::TraceLogLevel::LOG_ERROR as i32);
            }
            ffi::SetExitKey(0);
            if !cfg!(target_os = "emscripten") {
                // Gizlet OS DRM uses non-blocking 8-buffer GBM page-flips, so SetTargetFPS(60)
                // (backed by Linux 1ns hrtimer) is required to pace 60.00 FPS cleanly.
                ffi::SetTargetFPS(if hidden { 0 } else { 60 });
            }
            if !KMS && !cfg!(target_os = "emscripten") {
                ffi::SetWindowMinSize(320, 240);
            }
            #[cfg(not(target_os = "emscripten"))]
            {
                // 24-buffer render batch prevents Panfrost VBO sync stalls on Gizlet OS
                // and lets HD-2D multi-pass flushes run smoothly.
                // Use `rayui::paint::load_render_batch` so every VAO binds `vertexNormal` (loc 2),
                // which `rayui`'s analytical SDF UI shader relies on for per-shape parameters.
                let mut b = Box::new(rayui::paint::load_render_batch(24, 4096));
                ffi::rlSetRenderBatchActive(b.as_mut());
                Some(b)
            }
            #[cfg(target_os = "emscripten")]
            {
                ()
            }
        };
        #[cfg(target_os = "emscripten")]
        let _ = batch;

        let mut seed = strings.seed_text();
        seed.push(session.rom.stem.clone());
        let fonts = Fonts::new(seed.iter().map(String::as_str));
        let painter = Painter::new(fonts, rag_theme());
        let mut stage = StageRenderer::new();
        if let Some((tx, ty)) = opts.hd2d_tilt {
            stage.set_tilt_immediate(tx, ty);
        }

        let audio = AudioOutput::open(opts.mute || hidden);
        let bullet_toggled = opts.bullet_time;
        let profile_enabled = opts.profile;
        let start_time = unsafe { ffi::GetTime() };

        // Log geometry & core banner for diagnostics.
        if opts.verbose || KMS {
            eprintln!(
                "[RAG] Core: {} ({}) | Geometry: {}x{} @ {:.2} Hz",
                session.core.library_name,
                session.core.library_version,
                session.core.av_info.geometry.base_width,
                session.core.av_info.geometry.base_height,
                session.fps(),
            );
        }
        // Make sure layers flag matches active mode immediately.
        session.core.set_layers_enabled(session.display_mode().is_hd2d());

        let mut overlay = OverlayView::new();
        overlay.set_tab(opts.overlay_tab);

        let cheats_db = CheatsDb::locate(opts.cheats_db_path.as_deref())
            .and_then(|p| match CheatsDb::open(&p) {
                Ok(db) => {
                    if opts.verbose {
                        eprintln!(
                            "[RAG] Cheats DB: {} ({} packs)",
                            db.path().display(),
                            db.total_packs()
                        );
                    }
                    Some(db)
                }
                Err(e) => {
                    if opts.verbose {
                        eprintln!("[RAG] warning: ignoring {}: {e}", p.display());
                    }
                    None
                }
            });

        Ok(Self {
            opts,
            session,
            cheats_db,
            stage,
            controls: RagControls::new(),
            overlay,
            timeline: HudTimeline::new(),
            painter,
            strings,
            audio,
            power: PowerLease::new(),
            profiler: FrameProfiler { enabled: profile_enabled, ..FrameProfiler::from_env() },
            bullet_toggled,
            want_quit: false,
            captured: false,
            tick_index: 0,
            start_time,
            last_tick_time: 0.0,
            _window: WindowGuard {
                #[cfg(not(target_os = "emscripten"))]
                batch,
            },
        })
    }

    fn show_toast(&mut self, msg: impl Into<String>, now: f64) {
        let text = msg.into();
        self.painter.prewarm_text(&text, 17.0, Weight::Bold);
        self.timeline.show_toast(text, now);
    }

    fn frame(&mut self) -> bool {
        #[cfg(target_os = "emscripten")]
        let window_closing = false;
        #[cfg(not(target_os = "emscripten"))]
        let window_closing = unsafe { ffi::WindowShouldClose() };
        if STOP_SIGNAL.load(Ordering::SeqCst) || self.want_quit || window_closing {
            return false;
        }

        #[cfg(target_os = "emscripten")]
        {
            let (bw, bh) = browser_viewport_size();
            let cur = unsafe { (ffi::GetScreenWidth(), ffi::GetScreenHeight()) };
            if bw > 0 && bh > 0 && (bw, bh) != cur {
                unsafe { ffi::SetWindowSize(bw, bh) };
            }
        }

        let now = unsafe { ffi::GetTime() } - self.start_time;
        let core_dt = 1.0 / f64::from(self.session.fps());
        let step_dt = if self.opts.capture_path.is_some() || self.opts.hidden || self.tick_index == 0
        {
            core_dt
        } else {
            (now - self.last_tick_time).clamp(0.0, 0.1)
        };
        self.last_tick_time = now;
        let dt = step_dt.clamp(0.001, 0.05) as f32;

        // Trigger scripted UI overlay / rewind at requested frame for automated visual tests.
        if self.opts.open_overlay_at == Some(self.tick_index) {
            self.session.mode = PlayMode::Paused;
        }
        if self.opts.open_rewind_at == Some(self.tick_index) {
            if self.session.enter_rewind() && self.session.rewind.len() > 2 {
                self.session.scrub_index = self.session.rewind.len().saturating_sub(2);
            }
        }

        let t_frame = Instant::now();
        let hk = self.controls.poll(dt, now);
        let t_ctrl = Instant::now();

        // Respect Gizlet OS Fn system menu (`IsWindowFocused()` becomes false while Fn menu is open).
        let sys_focused = if self.opts.hidden || self.opts.capture_path.is_some() {
            true
        } else {
            #[cfg(target_os = "emscripten")]
            {
                browser_active()
            }
            #[cfg(not(target_os = "emscripten"))]
            {
                unsafe { ffi::IsWindowFocused() }
            }
        };

        // Handle hotkeys across modes (suppress L2/Esc drawer toggle while a modal/keyboard is open).
        let modal_open = self.session.mode == PlayMode::Paused
            && self.overlay.active_tab == CHEATS_TAB_INDEX
            && self.overlay.cheats_panel.has_modal();
        if hk.toggle_overlay && !modal_open {
            self.session.mode = match self.session.mode {
                PlayMode::Paused => PlayMode::Live,
                PlayMode::RewindScrub => {
                    self.session.cancel_rewind();
                    PlayMode::Paused
                }
                PlayMode::Replay => {
                    self.session.cancel_replay();
                    PlayMode::Paused
                }
                PlayMode::Live => PlayMode::Paused,
            };
        }
        if hk.open_rewind && self.session.mode == PlayMode::Live {
            if !self.session.enter_rewind() {
                self.show_toast(
                    if self.strings.zh { "回溯缓冲尚未积累历史帧" } else { "Rewind buffer empty" },
                    now,
                );
            }
        }
        if hk.start_replay && self.session.mode == PlayMode::Live {
            if !self.session.start_highlight_replay(15, 0.5) {
                self.show_toast(
                    if self.strings.zh { "尚无足够回放记录" } else { "Not enough replay history" },
                    now,
                );
            }
        }
        if hk.toggle_bullet {
            self.bullet_toggled = !self.bullet_toggled;
        }
        if hk.cycle_display && self.session.mode == PlayMode::Live {
            let next = self.session.display_mode().cycle_next(self.session.core_id);
            self.session.set_display_mode(next);
            self.show_toast(mode_short_label(next, self.strings.zh), now);
        }
        // Unified 3D camera angle cycling (R3 / desktop F9) across all cores,
        // keeping all original game buttons (including L1/R1/Select/Start) 100% untouched.
        if hk.cycle_view != 0 && self.session.mode == PlayMode::Live {
            if !self.session.display_mode().is_hd2d() {
                self.session.set_display_mode(DisplayModeId::Hd2dDynamic);
            }
            let next_v = self.session.config.hd2d_view.cycle(hk.cycle_view);
            self.session.config.hd2d_view = next_v;
            let _ = self.session.store.save_config(&self.session.config);
            let label = view_preset_label(next_v, self.strings.zh);
            self.show_toast(
                if self.strings.zh { format!("视角：{label}") } else { format!("View: {label}") },
                now,
            );
        }
        if hk.quick_save {
            if self.session.save_slot(1).is_ok() {
                self.painter.images.clear();
                self.show_toast(
                    if self.strings.zh { "已保存到槽位 1" } else { "Saved to Slot 1" },
                    now,
                );
            }
        }
        if hk.quick_load {
            if self.session.load_slot(1).is_ok() {
                self.show_toast(
                    if self.strings.zh { "已读取槽位 1" } else { "Loaded Slot 1" },
                    now,
                );
            }
        }
        if hk.take_screenshot {
            if let Ok(p) = self.session.export_screenshot() {
                self.show_toast(
                    format!("PNG: {}", p.file_name().unwrap_or_default().to_string_lossy()),
                    now,
                );
            }
        }

        // Mode-specific controls & emulation step.
        let t_emul_start = Instant::now();
        let mut active_speed = 1.0f32;
        let lock_vsync_1to1 = KMS
            && !self.opts.hidden
            && self.opts.capture_path.is_none()
            && (58.0..=62.0).contains(&self.session.fps());
        match self.session.mode {
            PlayMode::Live => {
                if hk.r2_pressed && self.session.config.r2_action == R2Action::Rewind {
                    let _ = self.session.enter_rewind();
                } else if sys_focused {
                    if self.bullet_toggled
                        || (hk.r2_held && self.session.config.r2_action == R2Action::BulletTime)
                    {
                        active_speed = self.session.config.bullet_speed;
                    } else if hk.r2_held && self.session.config.r2_action == R2Action::FastForward {
                        active_speed = self.session.config.fast_forward_speed;
                    }
                    let bits = self.controls.to_libretro_bits()
                        | scripted_bits_at(&self.opts.script, self.tick_index);
                    self.session.step_display_tick_ex(
                        step_dt,
                        bits,
                        active_speed,
                        lock_vsync_1to1,
                    );
                    if let Some((strong, weak)) = self.session.core.take_rumble() {
                        self.controls.rumble(strong, weak, 120);
                    }
                }
            }
            PlayMode::RewindScrub => {
                let n = self.session.rewind.len();
                if n > 0 {
                    if self.controls.nav(GButton::Left) {
                        self.session.scrub_index = self.session.scrub_index.saturating_sub(1);
                    }
                    if self.controls.nav(GButton::Right) {
                        self.session.scrub_index = (self.session.scrub_index + 1).min(n - 1);
                    }
                    // L1 / R1 jump ±5 seconds (~10 snapshots) just like Pocket Museum's Jump 5s.
                    if self.controls.pressed(GButton::L1) {
                        self.session.scrub_index = self.session.scrub_index.saturating_sub(10);
                    }
                    if self.controls.pressed(GButton::R1) {
                        self.session.scrub_index = (self.session.scrub_index + 10).min(n - 1);
                    }
                    if self.controls.pressed(GButton::A) {
                        let _ = self.session.confirm_rewind();
                    } else if self.controls.pressed(GButton::B) {
                        self.session.cancel_rewind();
                    }
                } else {
                    self.session.cancel_rewind();
                }
            }
            PlayMode::Replay => {
                if self.controls.pressed(GButton::A) {
                    self.session.takeover_replay();
                    self.show_toast(
                        if self.strings.zh { "已接管当前帧续打！" } else { "Took over live play!" },
                        now,
                    );
                } else if self.controls.pressed(GButton::B) {
                    self.session.cancel_replay();
                } else if self.controls.pressed(GButton::X) {
                    if let Some(pb) = self.session.replay_play.as_mut() {
                        pb.speed = if pb.speed < 0.75 { 1.0 } else { 0.5 };
                    }
                }
                if self.session.mode == PlayMode::Replay && sys_focused {
                    active_speed = self.session.replay_play.as_ref().map_or(1.0, |p| p.speed);
                    self.session.step_display_tick(step_dt, 0, active_speed);
                }
            }
            PlayMode::Paused => {}
        }
        let t_emul_end = Instant::now();

        // Hold Gizlet OS power awake lease only while actively playing/replaying.
        self.power.set_awake(
            sys_focused && matches!(self.session.mode, PlayMode::Live | PlayMode::Replay),
        );

        // Pump 48 kHz stereo audio stream and apply Dynamic Rate Control when VSync-locked.
        let mute_audio = !sys_focused || matches!(self.session.mode, PlayMode::Paused | PlayMode::RewindScrub);
        let (drc_nudge, audio_ms, audio_ur) =
            self.audio.push_and_pump(&self.session.audio_out, mute_audio);
        self.session
            .set_audio_rate_nudge(if lock_vsync_1to1 && (active_speed - 1.0).abs() < 0.02 {
                drc_nudge
            } else {
                1.0
            });

        // Pre-pass GPU texture uploads BEFORE BeginDrawing() (keeps Mali-G31 single render pass).
        let t_up_start = Instant::now();
        let active_mode = self.session.display_mode();
        if active_mode.is_hd2d() && !self.stage.hd2d_shader_ready() {
            self.session.ensure_video_synced();
        }
        if !self.stage.upload(
            &self.session.video,
            &self.session.layers,
            self.session.core_id,
            active_mode,
        ) && active_mode.is_hd2d()
        {
            self.session.ensure_video_synced();
            self.stage.upload_l1_video(&self.session.video, active_mode);
        }
        if self.session.mode == PlayMode::RewindScrub {
            self.timeline
                .prepare_rewind(&self.session.rewind, self.session.scrub_index);
        }
        self.painter.resize();
        self.painter.begin_frame();
        self.painter.images.poll(now);
        let t_up_end = Instant::now();

        let move_in = self.controls.parallax_move();
        let light_in = self.controls.light_vector(self.stage.last_viewport);
        if let Some((tx, ty)) = self.opts.hd2d_tilt {
            self.stage.set_tilt_immediate(tx, ty);
        }

        let render_params = RenderParams {
            core: self.session.core_id,
            mode: self.session.display_mode(),
            gb_palette: self.session.config.gb_palette,
            gb_is_dmg: self.session.is_dmg_gb(),
            hd2d_depth: self.session.config.hd2d_depth,
            hd2d_view: self.session.config.hd2d_view,
            lcd_ghosting: self.session.config.lcd_ghosting,
            aspect_ratio: self.session.aspect_ratio(),
            aspect_mode: self.session.config.aspect_mode,
            source_size: self.session.base_source_size(),
            move_input: move_in,
            light_input: light_in,
            menu_preview_tilt: self.session.mode == PlayMode::Paused
                && self.overlay.active_tab == 1,
            dt,
        };

        let mut overlay_msgs = Vec::new();
        let replay_progress = self
            .session
            .replay_play
            .as_ref()
            .map(|pb| (pb.progress(), pb.remaining_seconds(self.session.fps())));

        let t_draw_start = Instant::now();
        unsafe { ffi::BeginDrawing() };

        // 1. Game stage (L1 filters or L2 HD-2D layered theater)
        self.stage
            .draw(&self.session.video, &self.session.layers, render_params);

        // Lazily initialize offline cheat DB & prewarm newly encountered cheat glyphs when on Cheats tab.
        if self.session.mode == PlayMode::Paused
            && self.overlay.active_tab == CHEATS_TAB_INDEX
            && !self.overlay.cheats_panel.initialized
        {
            self.overlay
                .cheats_panel
                .ensure_initialized(&mut self.session, self.cheats_db.as_ref());
            for txt in self.overlay.cheats_panel.visible_prewarm_strings(&self.session) {
                self.painter.prewarm_text(&txt, 22.0, Weight::Regular);
                self.painter.prewarm_text(&txt, 19.0, Weight::Bold);
            }
        }

        // 2. Native rayui L2 overlay menu (when paused) OR lightweight HUD pills / Rewind Timeline
        if self.session.mode == PlayMode::Paused {
            let kb_open = self.overlay.active_tab == CHEATS_TAB_INDEX
                && self.overlay.cheats_panel.keyboard_open();
            let ui_in = self.controls.to_rayui_input(self.painter.scale, kb_open);
            overlay_msgs = self.overlay.process_and_draw(
                &mut self.painter,
                &self.session,
                &self.strings,
                &ui_in,
                self.controls.swap_ab,
                now,
                dt,
            );
        } else {
            self.timeline.draw(
                &mut self.painter,
                &self.strings,
                self.session.mode,
                &self.session.rewind,
                self.session.scrub_index,
                self.session.fps(),
                active_speed,
                replay_progress,
                self.stage.last_viewport,
            );
        }
        // Always draw floating toast notifications on top of both live gameplay and the L2 pause drawer.
        self.timeline.draw_toast(&mut self.painter, now);

        // Capture rendered framebuffer to PNG if requested at `--max-frames`.
        let reached_max = self
            .opts
            .max_frames
            .is_some_and(|m| self.tick_index + 1 >= m);
        if reached_max && !self.captured {
            if let Some(ref cap_path) = self.opts.capture_path {
                unsafe {
                    ffi::rlDrawRenderBatchActive();
                    let img = ffi::LoadImageFromScreen();
                    if let Some(parent) = cap_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Ok(c) = CString::new(cap_path.to_string_lossy().as_bytes()) {
                        ffi::ExportImage(img, c.as_ptr());
                    }
                    ffi::UnloadImage(img);
                }
                self.captured = true;
            }
        }

        let t_end_start = Instant::now();
        unsafe { ffi::EndDrawing() };
        let t_done = Instant::now();
        self.profiler.record(
            t_ctrl.duration_since(t_frame).as_micros() as u64,
            t_emul_end.duration_since(t_emul_start).as_micros() as u64,
            t_up_end.duration_since(t_up_start).as_micros() as u64,
            t_end_start.duration_since(t_draw_start).as_micros() as u64,
            t_done.duration_since(t_end_start).as_micros() as u64,
            t_done.duration_since(t_frame).as_micros() as u64,
            audio_ms,
            audio_ur,
            self.stage.last_draw_calls,
        );

        for msg in overlay_msgs {
            let is_save_slot = matches!(msg, OverlayMsg::SaveSlot(_));
            let is_cheat_change = matches!(msg, OverlayMsg::Cheat(_) | OverlayMsg::ToggleCheat(_));
            if let Some(toast) = apply_overlay_msg_with_cheats(
                msg,
                &mut self.session,
                &mut self.overlay.cheats_panel,
                self.cheats_db.as_ref(),
                &self.strings,
                &mut self.want_quit,
            ) {
                if is_save_slot {
                    self.painter.images.clear();
                }
                self.show_toast(toast, now);
            }
            if is_cheat_change {
                for txt in self.overlay.cheats_panel.visible_prewarm_strings(&self.session) {
                    self.painter.prewarm_text(&txt, 22.0, Weight::Regular);
                    self.painter.prewarm_text(&txt, 19.0, Weight::Bold);
                }
            }
        }

        #[cfg(target_os = "emscripten")]
        if self.tick_index == 0 {
            let core_c = CString::new(self.session.core_id.canonical_name()).unwrap_or_default();
            let mode_c = CString::new(self.session.display_mode().as_str()).unwrap_or_default();
            unsafe {
                extern "C" {
                    fn rag_web_notify_ready(
                        core: *const std::ffi::c_char,
                        mode: *const std::ffi::c_char,
                    );
                }
                rag_web_notify_ready(core_c.as_ptr(), mode_c.as_ptr());
            }
        }

        self.tick_index += 1;

        #[cfg(target_os = "emscripten")]
        if self.tick_index % 300 == 0 {
            self.browser_checkpoint();
        }

        if reached_max || self.want_quit {
            return false;
        }
        true
    }

    #[cfg(target_os = "emscripten")]
    fn browser_checkpoint(&mut self) {
        self.session.checkpoint_live_progress();
        unsafe {
            extern "C" {
                fn rag_web_flush_saves();
            }
            rag_web_flush_saves();
        }
    }

    fn shutdown(&mut self) {
        self.power.set_awake(false);
        self.session.shutdown_save();
        #[cfg(target_os = "emscripten")]
        unsafe {
            extern "C" {
                fn rag_web_flush_saves();
            }
            rag_web_flush_saves();
        }
    }
}

#[cfg(target_os = "emscripten")]
fn browser_viewport_size() -> (i32, i32) {
    extern "C" {
        fn rag_web_screen_pixels(axis: i32) -> i32;
    }
    unsafe { (rag_web_screen_pixels(0).max(320), rag_web_screen_pixels(1).max(240)) }
}

#[cfg(target_os = "emscripten")]
fn browser_active() -> bool {
    extern "C" {
        fn emscripten_run_script_int(script: *const std::ffi::c_char) -> i32;
    }
    let s = c"globalThis.gizletInput?.active ? (globalThis.gizletInput.active() ? 1 : 0) : 1";
    unsafe { emscripten_run_script_int(s.as_ptr()) == 1 }
}

#[cfg(target_os = "emscripten")]
mod em_loop {
    use super::RagApp;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::os::raw::c_int;

    thread_local! {
        static ACTIVE_APP: Cell<*mut RagApp> = const { Cell::new(std::ptr::null_mut()) };
        static IN_TICK: Cell<bool> = const { Cell::new(false) };
    }

    extern "C" {
        fn emscripten_cancel_main_loop();
        fn emscripten_set_main_loop_arg(
            func: extern "C" fn(*mut c_void),
            arg: *mut c_void,
            fps: c_int,
            simulate_infinite_loop: c_int,
        );
    }

    /// Invoked by browser `pagehide` / `visibilitychange` (hidden) listeners in `player.js`
    /// so ordinary page reloads and tab closes persist `auto.state` and SRAM synchronously.
    #[no_mangle]
    pub extern "C" fn rag_web_checkpoint() {
        if IN_TICK.with(|c| c.get()) {
            return;
        }
        ACTIVE_APP.with(|cell| {
            let ptr = cell.get();
            if !ptr.is_null() {
                let app = unsafe { &mut *ptr };
                app.browser_checkpoint();
            }
        });
    }

    extern "C" fn tick(arg: *mut c_void) {
        IN_TICK.with(|c| c.set(true));
        let app = unsafe { &mut *(arg as *mut RagApp) };
        let keep_going = app.frame();
        IN_TICK.with(|c| c.set(false));
        if !keep_going {
            ACTIVE_APP.with(|cell| cell.set(std::ptr::null_mut()));
            app.shutdown();
            unsafe {
                emscripten_cancel_main_loop();
                drop(Box::from_raw(arg as *mut RagApp));
            }
        }
    }

    pub fn run(app: RagApp) {
        let ptr = Box::into_raw(Box::new(app));
        ACTIVE_APP.with(|cell| cell.set(ptr));
        // Pass simulate_infinite_loop = 0 so Emscripten does not throw JS "unwind" through
        // Rust's Wasm-EH catch_all cleanup pads (which can prematurely drop/double-free
        // inlined main() locals). RagApp lives in the leaked Box and main() returns cleanly.
        unsafe { emscripten_set_main_loop_arg(tick, ptr as *mut c_void, 0, 0) };
    }
}

fn main() {
    install_signal_handlers();
    let opts = match parse_cli() {
        Ok(Some(o)) => o,
        Ok(None) => return,
        Err(e) => {
            eprintln!("rag: {e}");
            std::process::exit(2);
        }
    };

    if opts.headless {
        if let Err(e) = run_headless(&opts) {
            eprintln!("rag: {e}");
            std::process::exit(1);
        }
        return;
    }

    let app = match RagApp::init(opts) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("rag: {e}");
            std::process::exit(1);
        }
    };

    #[cfg(target_os = "emscripten")]
    {
        em_loop::run(app);
    }
    #[cfg(not(target_os = "emscripten"))]
    {
        let mut app = app;
        while app.frame() {}
        app.shutdown();
    }
}
