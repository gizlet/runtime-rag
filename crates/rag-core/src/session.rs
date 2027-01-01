//! High-level emulator session uniting libretro core, Rewind ring, Highlight Replay,
//! Run-Ahead, WSOLA audio stretching, battery SRAM, screenshot save slots, and cheats.

use crate::cheats::{CheatEntry, CheatHandler, CheatSet, CheatSourceMeta};
use crate::core_id::CoreId;
use crate::libretro::{LayerFrame, LibretroCore, VideoFrame};
use crate::replay::{write_png_rgba, ReplayPlayback, ReplayRecorder, SEGMENT_FRAMES};
use crate::rewind::RewindBuffer;
use crate::rom::{LoadedRom, RomFingerprint};
use crate::saves::{now_unix, DisplayModeId, GameMeta, RagConfig, SaveStore, MANUAL_SLOTS};
use crate::wsola::{StereoResampler, WsolaStretcher, OUTPUT_SAMPLE_RATE};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMode {
    Live,
    Paused,
    RewindScrub,
    Replay,
}

/// Elapsed-time frame pacer decoupling emulated core FPS (50 Hz PAL, 59.73 Hz GB/GBA,
/// 60.1 Hz NES) and speed multipliers from host display refresh rate (60/120/144 Hz).
#[derive(Clone, Debug, Default)]
pub struct FramePacer {
    accum: f64,
}

impl FramePacer {
    pub fn new() -> Self {
        Self { accum: 0.0 }
    }

    pub fn reset(&mut self) {
        self.accum = 0.0;
    }

    pub fn advance(&mut self, dt_secs: f64, core_fps: f64, speed: f64) -> u32 {
        let dt = if dt_secs.is_finite() { dt_secs.clamp(0.0, 0.1) } else { 0.0 };
        let fps = if core_fps.is_finite() && (20.0..=120.0).contains(&core_fps) {
            core_fps
        } else {
            60.0
        };
        let spd = if speed.is_finite() { speed.clamp(0.25, 4.0) } else { 1.0 };
        self.accum += dt * fps * spd;
        let max_steps = ((spd.ceil() as u32) * 4).max(4);
        let steps = ((self.accum + 1e-9).floor() as u32).min(max_steps);
        self.accum = (self.accum - steps as f64).max(0.0);
        if self.accum > max_steps as f64 {
            self.accum = 0.0;
        }
        steps
    }
}

/// Resample accumulated core stereo PCM to 48 kHz and apply WSOLA time-scaling at `speed`.
pub fn process_audio_stream(
    resampler: &mut StereoResampler,
    wsola: &mut WsolaStretcher,
    raw: &[i16],
    speed: f32,
    resampled_scratch: &mut Vec<i16>,
    out: &mut Vec<i16>,
) {
    if raw.is_empty() {
        return;
    }
    resampled_scratch.clear();
    resampler.process(raw, resampled_scratch);
    wsola.process(resampled_scratch, speed, out);
}

/// Saved live emulator snapshot held while viewing a non-destructive historical mode
/// (Highlight Replay or Rewind Timeline scrub) so cancel/exit never commits a rollback.
#[derive(Clone, Debug, Default)]
pub struct LiveSnapshotGuard {
    pub state: Option<Vec<u8>>,
    pub sram: Option<Vec<u8>>,
    pub rtc: Option<Vec<u8>>,
    pub video_rgba: Vec<u8>,
    pub video_width: u32,
    pub video_height: u32,
}

impl LiveSnapshotGuard {
    pub fn capture(
        state: Option<Vec<u8>>,
        sram: Option<Vec<u8>>,
        rtc: Option<Vec<u8>>,
        video: &VideoFrame,
    ) -> Self {
        Self {
            state,
            sram,
            rtc,
            video_rgba: video.rgba.clone(),
            video_width: video.width,
            video_height: video.height,
        }
    }

    pub fn is_active(&self) -> bool {
        self.state.is_some() || self.sram.is_some() || self.rtc.is_some()
    }

    pub fn take(&mut self) -> Option<Self> {
        if !self.is_active() {
            return None;
        }
        Some(std::mem::take(self))
    }

    pub fn clear(&mut self) {
        self.state = None;
        self.sram = None;
        self.rtc = None;
        self.video_rgba.clear();
        self.video_width = 0;
        self.video_height = 0;
    }
}

pub struct EmulatorSession {
    pub core_id: CoreId,
    pub rom: LoadedRom,
    pub core: LibretroCore,
    pub store: SaveStore,
    pub config: RagConfig,
    /// When set, launch and in-game display changes belong only to this session.
    session_display_mode: Option<DisplayModeId>,
    pub meta: GameMeta,
    pub cheats: CheatSet,
    /// True once `cheats` has been loaded from or saved to `/save/cheats/<stem>.cht`.
    /// Auto-matched built-in packs start in memory (`false`) until the player mutates them.
    pub cheats_persisted: bool,
    rom_fingerprint: RomFingerprint,
    pub rewind: RewindBuffer,
    pub replay_rec: ReplayRecorder,
    pub replay_play: Option<ReplayPlayback>,
    pub resampler: StereoResampler,
    pub wsola: WsolaStretcher,
    pub video: VideoFrame,
    pub layers: LayerFrame,
    pub audio_out: Vec<i16>,
    raw_audio_scratch: Vec<i16>,
    resampled_scratch: Vec<i16>,
    pub mode: PlayMode,
    pub frame_count: u64,
    pub session_start_unix: u64,
    /// Active speed multiplier (`0.25..=4.0`). `1.0` = normal, `< 1.0` = Bullet Time, `> 1.0` = Fast Forward.
    pub active_speed: f32,
    audio_rate_nudge: f64,
    /// True only when the latest emulated frame skipped 2D `video_cb` conversion in HD-2D mode
    /// and therefore needs on-demand layer compositing before 2D consumers read `self.video`.
    video_skipped_in_hd2d: bool,
    pacer: FramePacer,
    sram_dirty_frames: u32,
    last_sram_hash: u64,
    last_rtc_hash: u64,
    /// Live snapshot saved before entering RewindScrub or Replay so cancel/shutdown never rolls back progress.
    scrub_guard: LiveSnapshotGuard,
    replay_guard: LiveSnapshotGuard,
    /// Set if archiving an incompatible legacy state fails so auto-save / meta updates never clobber it.
    auto_save_locked: bool,
    pub scrub_index: usize,
}

/// Terminate any active historical mode (`Replay` / `RewindScrub`) on manual state load
/// so replay inputs never apply to the loaded state and cancel/shutdown never restores the old guard.
fn finish_manual_load_transition(
    mode: &mut PlayMode,
    replay_play: &mut Option<ReplayPlayback>,
    replay_guard: &mut LiveSnapshotGuard,
    scrub_guard: &mut LiveSnapshotGuard,
) {
    *replay_play = None;
    replay_guard.clear();
    scrub_guard.clear();
    *mode = PlayMode::Live;
}

/// Invalidate prior replay recording when cheat configuration changes so highlight playback
/// cannot execute historical inputs under mismatched cheat state.
fn finish_cheat_toggle_transition(cheats: &mut CheatSet, idx: usize, replay_rec: &mut ReplayRecorder) -> bool {
    if let Some(c) = cheats.entries.get_mut(idx) {
        c.enabled = !c.enabled;
        replay_rec.clear();
        true
    } else {
        false
    }
}

/// Locate a read-only package-bundled `.cht` file under `<rom_dir>/cheats/` or `/run/content/cheats/`.
fn load_bundled_cheats(rom_path: &Path, rom_stem: &str) -> Option<CheatSet> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = rom_path.parent() {
        if !parent.as_os_str().is_empty() {
            dirs.push(parent.join("cheats"));
        }
    }
    let content_cheats = PathBuf::from("/run/content/cheats");
    if !dirs.iter().any(|d| d == &content_cheats) {
        dirs.push(content_cheats.clone());
    }

    let exact_name = format!("{rom_stem}.cht");
    for dir in dirs {
        let allow_generic_name = dir == content_cheats;
        if let Some(cs) = load_matching_bundled_cheat_from_dir(&dir, &exact_name, allow_generic_name) {
            return Some(cs);
        }
    }
    None
}

fn load_matching_bundled_cheat_from_dir(
    dir: &Path,
    exact_name: &str,
    allow_generic_name: bool,
) -> Option<CheatSet> {
    if !dir.is_dir() {
        return None;
    }
    let exact = dir.join(exact_name);
    if exact.is_file() {
        if let Some(mut cs) = CheatSet::load_file(&exact) {
            for e in &mut cs.entries {
                e.enabled = false;
            }
            cs.source = CheatSourceMeta::Bundled;
            return Some(cs);
        }
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    entries.sort();

    // Case-insensitive `<rom_stem>.cht` match (never pick another game's `.cht`).
    for cand in &entries {
        if cand
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(exact_name))
        {
            if let Some(mut cs) = CheatSet::load_file(cand) {
                for e in &mut cs.entries {
                    e.enabled = false;
                }
                cs.source = CheatSourceMeta::Bundled;
                return Some(cs);
            }
        }
    }

    // Only inside single-cartridge `/run/content/cheats/`, also accept explicit `cheats.cht`.
    if allow_generic_name {
        for cand in &entries {
            if cand
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("cheats.cht"))
            {
                if let Some(mut cs) = CheatSet::load_file(cand) {
                    for e in &mut cs.entries {
                        e.enabled = false;
                    }
                    cs.source = CheatSourceMeta::Bundled;
                    return Some(cs);
                }
            }
        }
    }
    None
}

/// Terminate active Highlight Replay when the player explicitly takes over live play at a
/// historical point, discarding the pre-replay live guard and abandoning future rewind snapshots.
fn finish_takeover_replay_transition(
    mode: &mut PlayMode,
    replay_play: &mut Option<ReplayPlayback>,
    replay_guard: &mut LiveSnapshotGuard,
    rewind: &mut RewindBuffer,
    replay_rec: &mut ReplayRecorder,
) {
    *replay_play = None;
    replay_guard.clear();
    rewind.clear();
    replay_rec.clear();
    *mode = PlayMode::Live;
}

/// Populate `dst` from `src` inside a merged per-session system directory.
#[cfg(not(target_os = "emscripten"))]
fn link_or_copy_firmware(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        if let Ok(abs_src) = std::fs::canonicalize(src) {
            if std::os::unix::fs::symlink(&abs_src, dst).is_ok() {
                return Ok(());
            }
        }
    }
    if std::fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    std::fs::copy(src, dst).map(|_| ())
}

/// Resolve the libretro `RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY` path for `core_id`.
///
/// Priority order (applied per firmware file so an unrelated BIOS in a higher-priority
/// directory never hides the required BIOS in a lower-priority directory):
/// 1. `<save_dir>/system` (`/save/system`)
/// 2. `<rom_dir>/bios` and `/run/content/bios`
/// 3. `<rom_dir>` and `/run/content`
/// 4. For `bluemsx` only: bundled open-source C-BIOS fallback (`system/bluemsx` beside cores or
///    `/usr/share/libretro/system/bluemsx`) containing zero proprietary BIOS ROMs.
/// 5. Fallback: `<save_dir>/system`.
#[cfg(not(target_os = "emscripten"))]
pub fn resolve_system_dir_with_staging(
    core_id: CoreId,
    save_system_dir: &Path,
    rom_path: &Path,
    core_lib_path: Option<&Path>,
    staging_dir: &Path,
) -> PathBuf {
    let rom_dir: Option<&Path> = rom_path.parent().map(|p| {
        if p.as_os_str().is_empty() {
            Path::new(".")
        } else {
            p
        }
    });
    let mut candidates: Vec<PathBuf> = vec![save_system_dir.to_path_buf()];
    if let Some(dir) = rom_dir {
        candidates.push(dir.join("bios"));
    }
    candidates.push(PathBuf::from("/run/content/bios"));
    if let Some(dir) = rom_dir {
        candidates.push(dir.to_path_buf());
    }
    candidates.push(PathBuf::from("/run/content"));

    if core_id == CoreId::Bluemsx {
        if let Some(lib_dir) = core_lib_path.and_then(|p| p.parent()) {
            candidates.push(lib_dir.join("system").join("bluemsx"));
            candidates.push(lib_dir.join("..").join("system").join("bluemsx"));
            candidates.push(lib_dir.join("../../../share/libretro/system/bluemsx"));
        }
        candidates.push(PathBuf::from("/usr/share/libretro/system/bluemsx"));
        for cand in candidates {
            if cand.join("Machines").is_dir() {
                return cand;
            }
        }
        return save_system_dir.to_path_buf();
    }

    let markers: &[&str] = match core_id {
        CoreId::BeetlePceFast => &["syscard3.pce", "syscard2.pce", "syscard1.pce", "gexpress.pce"],
        CoreId::GenesisPlusGx | CoreId::Picodrive => {
            &["bios_CD_U.bin", "bios_CD_E.bin", "bios_CD_J.bin"]
        }
        CoreId::Handy => &["lynxboot.img"],
        _ => &[],
    };
    if markers.is_empty() {
        return save_system_dir.to_path_buf();
    }

    // Resolve each firmware file independently so higher-priority directories override
    // matching filenames without hiding distinct required BIOS files in later directories.
    let mut resolved: Vec<(&str, PathBuf, PathBuf)> = Vec::new();
    for &marker in markers {
        for cand in &candidates {
            let file = cand.join(marker);
            if file.is_file() {
                resolved.push((marker, file, cand.clone()));
                break;
            }
        }
    }
    if resolved.is_empty() {
        return save_system_dir.to_path_buf();
    }
    let first_dir = &resolved[0].2;
    if resolved.iter().all(|(_, _, dir)| dir == first_dir) {
        return first_dir.clone();
    }

    let merged = staging_dir.join("system").join(core_id.canonical_name());
    let _ = std::fs::remove_dir_all(&merged);
    if std::fs::create_dir_all(&merged).is_ok() {
        let mut all_ok = true;
        for (marker, src, _) in &resolved {
            if link_or_copy_firmware(src, &merged.join(marker)).is_err() {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            return merged;
        }
    }
    first_dir.clone()
}

#[cfg(not(target_os = "emscripten"))]
pub fn resolve_system_dir(
    core_id: CoreId,
    save_system_dir: &Path,
    rom_path: &Path,
    core_lib_path: Option<&Path>,
) -> PathBuf {
    let staging = save_system_dir
        .parent()
        .unwrap_or(save_system_dir)
        .join("logs");
    resolve_system_dir_with_staging(core_id, save_system_dir, rom_path, core_lib_path, &staging)
}

/// When `system_dir` contains only open-source C-BIOS machine definitions (the bundled
/// blueMSX fallback without proprietary BIOS machines), pick an explicit C-BIOS machine
/// for cartridge formats so blueMSX never requests an unbundled proprietary machine.
pub fn bluemsx_cbios_machine_for(system_dir: &Path, rom_filename: &str) -> Option<&'static str> {
    let machines_dir = system_dir.join("Machines");
    let entries = std::fs::read_dir(&machines_dir).ok()?;
    let mut has_cbios = false;
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.eq_ignore_ascii_case("Shared Roms") {
            continue;
        }
        if name.contains("C-BIOS") {
            has_cbios = true;
        } else {
            // User-provided full machine definitions exist; let blueMSX Auto select normally.
            return None;
        }
    }
    if !has_cbios {
        return None;
    }

    let ext = Path::new(rom_filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    let preferred: &[&str] = match ext.as_deref() {
        Some("mx1") => &["MSX - C-BIOS", "MSX2 - C-BIOS", "MSX2+ - C-BIOS"],
        Some("mx2") => &["MSX2 - C-BIOS", "MSX2+ - C-BIOS", "MSX - C-BIOS"],
        // C-BIOS has no disk/tape/ColecoVision BIOS ROMs.
        Some("dsk") | Some("cas") | Some("col") => return None,
        _ => &["MSX2+ - C-BIOS", "MSX2 - C-BIOS", "MSX - C-BIOS"],
    };
    preferred
        .iter()
        .copied()
        .find(|m| machines_dir.join(m).is_dir())
}

impl EmulatorSession {
    #[cfg(not(target_os = "emscripten"))]
    pub fn open_dynamic(
        core_id: CoreId,
        core_lib_path: &Path,
        rom: LoadedRom,
        save_dir: PathBuf,
        verbose: bool,
        allow_auto_resume: bool,
        session_display_mode: Option<DisplayModeId>,
    ) -> Result<Self, String> {
        let store = SaveStore::new(save_dir, rom.stem.clone());
        let staging_dir = store.root.join("logs");
        let system_dir = resolve_system_dir_with_staging(
            core_id,
            &store.system_dir(),
            &rom.source_path,
            Some(core_lib_path),
            &staging_dir,
        );
        let core = LibretroCore::load_dynamic(
            core_lib_path,
            &system_dir,
            &store.saves_dir(),
            verbose,
        )?;
        Self::finish_open(
            core_id,
            core,
            rom,
            store,
            &system_dir,
            allow_auto_resume,
            session_display_mode,
        )
    }

    #[cfg(feature = "static-core")]
    pub fn open_static(
        core_id: CoreId,
        rom: LoadedRom,
        save_dir: PathBuf,
        verbose: bool,
        allow_auto_resume: bool,
        session_display_mode: Option<DisplayModeId>,
    ) -> Result<Self, String> {
        let store = SaveStore::new(save_dir, rom.stem.clone());
        let system_dir = store.system_dir();
        let core = LibretroCore::load_static(&system_dir, &store.saves_dir(), verbose)?;
        Self::finish_open(
            core_id,
            core,
            rom,
            store,
            &system_dir,
            allow_auto_resume,
            session_display_mode,
        )
    }

    fn finish_open(
        core_id: CoreId,
        mut core: LibretroCore,
        rom: LoadedRom,
        store: SaveStore,
        system_dir: &Path,
        allow_auto_resume: bool,
        session_display_mode: Option<DisplayModeId>,
    ) -> Result<Self, String> {
        let config = store.load_config(core_id);
        let prev_core = store
            .read_raw_meta()
            .map(|m| m.core)
            .filter(|c| !c.is_empty());
        let mut auto_save_locked = false;
        if let Some(prev) = prev_core.as_deref() {
            if prev != core_id.canonical_name() {
                let all_slots: Vec<usize> = (0..=MANUAL_SLOTS).collect();
                match store.archive_states_for_core(prev, &all_slots) {
                    Ok(Some(dir)) => {
                        eprintln!(
                            "[RAG] core changed ({prev} -> {}); archived legacy save states to {} and starting from battery SRAM",
                            core_id.canonical_name(),
                            dir.display()
                        );
                    }
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!(
                            "[RAG] warning: failed archiving legacy {prev} save states ({e}); disabling auto-save to preserve them"
                        );
                        auto_save_locked = true;
                    }
                }
            }
        }

        let mut meta = store.load_meta(&rom.stem, core_id);
        meta.launch_count = meta.launch_count.saturating_add(1);
        meta.last_played_unix = now_unix();
        if !auto_save_locked {
            let _ = store.save_meta(&meta);
        }

        // Apply initial core variables before load_game.
        if core_id == CoreId::Nestopia {
            core.set_variable("nestopia_palette", config.nes_palette.nestopia_option_value());
            core.set_variable("nestopia_blargg_ntsc_filter", "disabled");
        } else if core_id == CoreId::Gambatte {
            core.set_variable("gambatte_gb_colorization", "disabled");
        } else if core_id == CoreId::BeetleWswan {
            core.set_variable(
                "wswan_rotate_display",
                config.wswan_rotation.wswan_option_value(),
            );
        } else if core_id == CoreId::Bluemsx {
            if let Some(cbios_machine) = bluemsx_cbios_machine_for(system_dir, &rom.filename) {
                core.set_variable("bluemsx_msxtype", cbios_machine);
            }
        }
        core.set_layers_enabled(
            core_id.supports_hd2d_layers()
                && session_display_mode.unwrap_or(config.display_mode).is_hd2d(),
        );

        let staging_dir = store.root.join("logs");
        core.load_game(
            &rom.source_path,
            &rom.filename,
            &rom.data,
            rom.extracted_from_zip,
            &staging_dir,
        )?;

        // Restore RetroArch-compatible `/save/saves/<stem>.srm` battery SRAM and `.rtc` clock data.
        let sram_initial = store.load_sram();
        let mut last_sram_hash = 0u64;
        if let Some(ref sram) = sram_initial {
            if core.write_sram(sram) {
                last_sram_hash = fnv1a_64(sram);
            }
        }
        let rtc_initial = store.load_rtc();
        let mut last_rtc_hash = 0u64;
        if let Some(ref rtc) = rtc_initial {
            if core.write_rtc(rtc) {
                last_rtc_hash = fnv1a_64(rtc);
            }
        }

        // Load cheats: (1) user `/save/cheats/<stem>.cht`, (2) package-bundled `/run/content/cheats/`.
        let rom_fingerprint = rom.fingerprint(core_id);
        let (cheats, cheats_persisted) = if let Some(saved) = CheatSet::load_file(&store.cheats_path()) {
            (saved, true)
        } else if let Some(bundled) = load_bundled_cheats(&rom.source_path, &rom.stem) {
            (bundled, false)
        } else {
            (CheatSet::default(), false)
        };
        if core_id.supports_emu_cheats() && !cheats.entries.is_empty() {
            core.apply_cheats(&cheats.to_emu_pairs());
        }

        // Auto-resume from `/save/states/auto.state` when enabled. If the core rejects an
        // unrecognized/incompatible state (e.g. an orphaned state without meta.json), archive it
        // explicitly instead of letting shutdown_save silently overwrite it, then reset cleanly
        // back to battery SRAM.
        if allow_auto_resume && config.auto_resume && !auto_save_locked {
            if let Some(auto_state) = store.read_slot(0) {
                if !core.unserialize(&auto_state) {
                    match store.archive_states_for_core("incompatible", &[0]) {
                        Ok(Some(dir)) => {
                            eprintln!(
                                "[RAG] warning: {} rejected states/auto.state; archived incompatible state to {} and restarting from battery SRAM",
                                core_id.canonical_name(),
                                dir.display()
                            );
                        }
                        Ok(None) => {}
                        Err(e) => {
                            eprintln!(
                                "[RAG] warning: {} rejected states/auto.state and archiving failed ({e}); disabling auto-save to preserve it",
                                core_id.canonical_name()
                            );
                            auto_save_locked = true;
                        }
                    }
                    core.reset();
                    if let Some(ref sram) = sram_initial {
                        if core.write_sram(sram) {
                            last_sram_hash = fnv1a_64(sram);
                        }
                    }
                    if let Some(ref rtc) = rtc_initial {
                        if core.write_rtc(rtc) {
                            last_rtc_hash = fnv1a_64(rtc);
                        }
                    }
                    if core_id.supports_emu_cheats() && !cheats.entries.is_empty() {
                        core.apply_cheats(&cheats.to_emu_pairs());
                    }
                }
            }
        }

        let in_rate = core.av_info.timing.sample_rate;
        let resampler = StereoResampler::new(
            if in_rate >= 8000.0 { in_rate } else { 48_000.0 },
            OUTPUT_SAMPLE_RATE as f64,
        );

        Ok(Self {
            core_id,
            rom,
            core,
            store,
            config,
            session_display_mode,
            meta,
            cheats,
            cheats_persisted,
            rom_fingerprint,
            rewind: RewindBuffer::default(),
            replay_rec: ReplayRecorder::default(),
            replay_play: None,
            resampler,
            wsola: WsolaStretcher::new(OUTPUT_SAMPLE_RATE),
            video: VideoFrame::default(),
            layers: LayerFrame::default(),
            audio_out: Vec::with_capacity(4096),
            raw_audio_scratch: Vec::with_capacity(4096),
            resampled_scratch: Vec::with_capacity(4096),
            mode: PlayMode::Live,
            frame_count: 0,
            session_start_unix: now_unix(),
            active_speed: 1.0,
            audio_rate_nudge: 1.0,
            video_skipped_in_hd2d: false,
            pacer: FramePacer::new(),
            sram_dirty_frames: 0,
            last_sram_hash,
            last_rtc_hash,
            scrub_guard: LiveSnapshotGuard::default(),
            replay_guard: LiveSnapshotGuard::default(),
            auto_save_locked,
            scrub_index: 0,
        })
    }

    pub fn fps(&self) -> f32 {
        let f = self.core.av_info.timing.fps as f32;
        if f >= 20.0 && f <= 120.0 { f } else { 60.0 }
    }

    pub fn aspect_ratio(&self) -> f32 {
        let a = self.core.av_info.geometry.aspect_ratio;
        if a > 0.5 && a < 3.0 {
            a
        } else {
            self.core_id.default_aspect()
        }
    }

    /// Active frame pixel dimensions, falling back to libretro base geometry before the first frame.
    pub fn base_source_size(&self) -> (u32, u32) {
        if self.video.width > 0 && self.video.height > 0 {
            (self.video.width, self.video.height)
        } else {
            (
                self.core.av_info.geometry.base_width,
                self.core.av_info.geometry.base_height,
            )
        }
    }

    pub fn apply_palette_vars(&mut self) {
        if self.core_id == CoreId::Nestopia {
            self.core.set_variable(
                "nestopia_palette",
                self.config.nes_palette.nestopia_option_value(),
            );
        }
    }

    pub fn apply_wswan_rotation(&mut self) {
        if self.core_id == CoreId::BeetleWswan {
            self.core.set_variable(
                "wswan_rotate_display",
                self.config.wswan_rotation.wswan_option_value(),
            );
        }
    }

    pub fn display_mode(&self) -> DisplayModeId {
        self.session_display_mode.unwrap_or(self.config.display_mode)
    }

    pub fn set_display_mode(&mut self, mode: DisplayModeId) {
        if !mode.is_hd2d() {
            self.ensure_video_synced();
        }
        self.core
            .set_layers_enabled(self.core_id.supports_hd2d_layers() && mode.is_hd2d());
        if let Some(active) = &mut self.session_display_mode {
            *active = mode;
        } else {
            self.config.display_mode = mode;
            let _ = self.store.save_config(&self.config);
        }
    }

    /// Ensure `self.video` reflects the latest emulated frame even when HD-2D skipped per-frame
    /// 2D conversion (used by screenshots, save thumbnails, rewind/replay guards, and L1 switches).
    pub fn ensure_video_synced(&mut self) {
        if self.video_skipped_in_hd2d
            && !self.layers.fallback_2d
            && composite_layers_into_video(&self.layers, &mut self.video)
        {
            self.video_skipped_in_hd2d = false;
        }
    }

    pub fn is_dmg_gb(&self) -> bool {
        self.core_id == CoreId::Gambatte && self.rom.is_dmg_gb()
    }

    pub fn rom_fingerprint(&self) -> &RomFingerprint {
        &self.rom_fingerprint
    }

    pub fn supports_emu_cheats(&self) -> bool {
        self.core_id.supports_emu_cheats()
    }

    pub fn supports_ram_cheats(&self) -> bool {
        self.core.supports_ram_cheats()
    }

    fn sync_cheats_to_core(&mut self) {
        if self.core_id.supports_emu_cheats() {
            self.core.apply_cheats(&self.cheats.to_emu_pairs());
        }
        if self.cheats.has_enabled_retro_cheats() {
            let _ = self.core.apply_retro_cheats(&self.cheats);
        }
    }

    /// Bind an auto-matched built-in cheat pack in memory (all entries OFF) without touching
    /// `/save/cheats/` until the player toggles or edits a cheat.
    pub fn bind_preview_cheats(&mut self, mut set: CheatSet) {
        for e in &mut set.entries {
            e.enabled = false;
        }
        self.cheats = set;
        self.cheats_persisted = false;
    }

    /// Replace the active cheat pack (e.g. chosen from the offline library) and persist it.
    pub fn replace_cheats(&mut self, mut set: CheatSet) {
        for e in &mut set.entries {
            e.enabled = false;
        }
        self.cheats = set;
        self.cheats_persisted = true;
        self.replay_rec.clear();
        self.sync_cheats_to_core();
        let _ = self.store.save_cheats_file(&self.cheats);
    }

    /// Toggle cheat `idx`. Returns `Some(new_enabled)` if supported and toggled, or `None` if unsupported.
    pub fn toggle_cheat(&mut self, idx: usize) -> Option<bool> {
        let emu_ok = self.supports_emu_cheats();
        let ram_ok = self.supports_ram_cheats();
        if let Some(entry) = self.cheats.entries.get(idx) {
            if !entry.enabled && !entry.is_supported(emu_ok, ram_ok) {
                return None;
            }
        }
        if finish_cheat_toggle_transition(&mut self.cheats, idx, &mut self.replay_rec) {
            let enabled = self.cheats.entries[idx].enabled;
            self.cheats_persisted = true;
            if self.cheats.entries[idx].handler == CheatHandler::Emulator {
                if emu_ok {
                    self.core.apply_cheats(&self.cheats.to_emu_pairs());
                }
            } else if enabled {
                let _ = self.core.apply_retro_cheats(&self.cheats);
            }
            let _ = self.store.save_cheats_file(&self.cheats);
            Some(enabled)
        } else {
            None
        }
    }

    pub fn add_cheat(&mut self, mut entry: CheatEntry) {
        entry.custom = true;
        if self.cheats.source == CheatSourceMeta::None {
            self.cheats.source = CheatSourceMeta::Custom;
        }
        self.cheats.entries.push(entry);
        self.cheats_persisted = true;
        self.replay_rec.clear();
        self.sync_cheats_to_core();
        let _ = self.store.save_cheats_file(&self.cheats);
    }

    pub fn edit_cheat(&mut self, idx: usize, mut updated: CheatEntry) -> bool {
        let Some(slot) = self.cheats.entries.get_mut(idx) else {
            return false;
        };
        updated.custom = slot.custom;
        *slot = updated;
        self.cheats_persisted = true;
        self.replay_rec.clear();
        self.sync_cheats_to_core();
        let _ = self.store.save_cheats_file(&self.cheats);
        true
    }

    pub fn remove_cheat(&mut self, idx: usize) -> bool {
        if idx >= self.cheats.entries.len() {
            return false;
        }
        self.cheats.entries.remove(idx);
        self.cheats_persisted = true;
        self.replay_rec.clear();
        self.sync_cheats_to_core();
        if self.cheats.entries.is_empty() {
            let _ = std::fs::remove_file(self.store.cheats_path());
            self.cheats.source = CheatSourceMeta::None;
            self.cheats_persisted = false;
        } else {
            let _ = self.store.save_cheats_file(&self.cheats);
        }
        true
    }

    pub fn disable_all_cheats(&mut self) -> usize {
        let n = self.cheats.disable_all();
        if n > 0 {
            self.replay_rec.clear();
            if self.core_id.supports_emu_cheats() {
                self.core.apply_cheats(&self.cheats.to_emu_pairs());
            }
            if self.cheats_persisted {
                let _ = self.store.save_cheats_file(&self.cheats);
            }
        }
        n
    }

    pub fn clear_cheats(&mut self) {
        self.cheats = CheatSet::default();
        self.cheats_persisted = false;
        self.replay_rec.clear();
        if self.core_id.supports_emu_cheats() {
            self.core.apply_cheats(&[]);
        }
        let _ = std::fs::remove_file(self.store.cheats_path());
    }

    /// Adjust core audio resampling ratio gently (`0.975..=1.025`) for Dynamic Rate Control,
    /// keeping 48 kHz output permanently synchronized to a 60.00 Hz VSync display without clicks.
    pub fn set_audio_rate_nudge(&mut self, factor: f64) {
        if factor.is_finite() {
            self.audio_rate_nudge = factor.clamp(0.975, 1.025);
        }
    }

    /// Step the emulator for one host render tick covering `dt_secs` elapsed seconds.
    /// Produces updated `self.video`, `self.layers`, and 48 kHz stereo PCM in `self.audio_out`.
    pub fn step_display_tick(&mut self, dt_secs: f64, joypad_bits: u16, speed: f32) {
        self.step_display_tick_ex(dt_secs, joypad_bits, speed, false);
    }

    /// Like `step_display_tick`, with optional 1:1 VSync frame lock (`lock_one_step = true`)
    /// when running at 1.0× speed on a matching ~60 Hz hardware display so animation has zero
    /// 0-frame/2-frame pacing judder.
    pub fn step_display_tick_ex(
        &mut self,
        dt_secs: f64,
        joypad_bits: u16,
        speed: f32,
        lock_one_step: bool,
    ) {
        self.audio_out.clear();
        self.active_speed = speed.clamp(0.25, 4.0);
        self.core
            .set_layers_enabled(self.core_id.supports_hd2d_layers() && self.display_mode().is_hd2d());

        match self.mode {
            PlayMode::Paused | PlayMode::RewindScrub => return,
            PlayMode::Replay => {
                self.step_replay_tick(dt_secs);
                return;
            }
            PlayMode::Live => {}
        }

        let core_fps = f64::from(self.fps());
        let steps = schedule_live_steps(
            &mut self.pacer,
            dt_secs,
            core_fps,
            f64::from(self.active_speed),
            lock_one_step,
        );

        if steps > 0 {
            self.core.clear_audio();
            let mut last_skipped_2d = false;
            for s in 0..steps {
                let is_last = s + 1 == steps;
                let will_capture = self.config.rewind_enabled && self.rewind.will_capture_next();
                let suppress_video = !is_last && !will_capture;
                let allow_run_ahead = steps == 1 && is_last;
                let skip_2d = self.core_id.supports_hd2d_layers()
                    && self.display_mode().is_hd2d()
                    && !will_capture
                    && self.video.width > 0;
                if is_last {
                    last_skipped_2d = skip_2d;
                }
                self.core.set_skip_2d_when_layers(skip_2d);
                self.step_live_frame(joypad_bits, suppress_video, allow_run_ahead);
            }
            self.core.set_skip_2d_when_layers(false);
            self.video_skipped_in_hd2d = last_skipped_2d;
            self.collect_av(self.active_speed);
        }

        // Flush SRAM periodically (~every 5s of emulated frames) when changed.
        self.sram_dirty_frames += steps;
        if self.sram_dirty_frames >= 300 {
            self.sram_dirty_frames = 0;
            self.flush_sram_if_changed();
        }
    }

    /// Apply enabled RetroArch `handler=1` RAM cheats before advancing the core by one frame.
    #[inline]
    fn apply_retro_cheats_if_enabled(&mut self) {
        if self.cheats.has_enabled_retro_cheats() {
            let _ = self.core.apply_retro_cheats(&self.cheats);
        }
    }

    fn step_live_frame(&mut self, joypad_bits: u16, suppress_video: bool, allow_run_ahead: bool) {
        // Record replay keyframe + input stream before running the frame.
        if self.replay_rec.needs_keyframe() {
            if let Some(state) = self.core.serialize() {
                self.replay_rec.start_segment(self.frame_count, &state);
            }
        }
        self.replay_rec.push_input(joypad_bits);

        // 1-frame Run-Ahead (NES / GB / GBC when live at 1.0× speed and running a single step).
        let use_run_ahead = self.config.run_ahead
            && allow_run_ahead
            && !suppress_video
            && (self.active_speed - 1.0).abs() < 0.05
            && matches!(self.core_id, CoreId::Nestopia | CoreId::Gambatte);

        // Apply RetroArch handler=1 RAM cheats every frame when any are enabled (zero overhead when idle).
        self.apply_retro_cheats_if_enabled();

        if use_run_ahead {
            // Frame N (canonical state — suppress both video & audio so N+1 supplies A/V)
            self.core.run_frame(joypad_bits, true, true);
            if let Some(canonical) = self.core.serialize() {
                self.apply_retro_cheats_if_enabled();
                // Speculative Frame N+1 for display/audio (1 frame lower latency!)
                self.core.run_frame(joypad_bits, false, false);
                // Restore canonical Frame N so next tick advances cleanly without drift.
                let _ = self.core.unserialize(&canonical);
            }
        } else {
            // Never suppress audio during fast-forward: collect every frame's audio and let
            // WSOLA time-compress the complete stream once per display tick.
            self.core.run_frame(joypad_bits, suppress_video, false);
        }

        self.frame_count += 1;

        // Capture visual rewind snapshot every 0.5s (30 frames).
        if self.config.rewind_enabled && self.rewind.should_capture(self.frame_count) {
            if !suppress_video && self.core.copy_video_frame(&mut self.video) {
                self.video_skipped_in_hd2d = false;
            }
            if let Some(raw_state) = self.core.serialize() {
                self.rewind.push_snapshot(
                    self.frame_count,
                    &raw_state,
                    &self.video.rgba,
                    self.video.width,
                    self.video.height,
                );
            }
        }
    }

    fn step_replay_tick(&mut self, dt_secs: f64) {
        let Some(ref mut pb) = self.replay_play else {
            self.mode = PlayMode::Live;
            return;
        };
        let speed = pb.speed.clamp(0.25, 2.0);
        let steps = self
            .pacer
            .advance(dt_secs, f64::from(self.fps()), f64::from(speed));

        let mut finished = false;
        let mut ran = 0u32;
        if steps > 0 {
            self.core.clear_audio();
            for s in 0..steps {
                let Some(inp) = self.replay_play.as_mut().and_then(|p| p.next_input()) else {
                    finished = true;
                    break;
                };
                self.apply_retro_cheats_if_enabled();
                let is_last = s + 1 == steps;
                self.core.run_frame(inp, !is_last, false);
                ran += 1;
            }
            if ran > 0 {
                self.collect_av(speed);
            }
        }
        if finished {
            // End of highlight replay: restore exact live state & SRAM and resume live play.
            self.cancel_replay();
        }
    }

    fn collect_av(&mut self, speed: f32) {
        let in_rate = self.core.av_info.timing.sample_rate;
        if in_rate >= 8000.0 {
            self.resampler.set_in_rate(in_rate * self.audio_rate_nudge);
        }
        if self.core.copy_video_frame(&mut self.video) {
            self.video_skipped_in_hd2d = false;
        }
        self.core.copy_layer_frame(&mut self.layers);
        if self.layers.fallback_2d {
            self.video_skipped_in_hd2d = false;
        }

        self.raw_audio_scratch.clear();
        self.core.take_audio(&mut self.raw_audio_scratch);
        process_audio_stream(
            &mut self.resampler,
            &mut self.wsola,
            &self.raw_audio_scratch,
            speed,
            &mut self.resampled_scratch,
            &mut self.audio_out,
        );
    }

    fn restore_guard(&mut self, guard: LiveSnapshotGuard) {
        if let Some(st) = guard.state {
            let _ = self.core.unserialize(&st);
        }
        if let Some(sram) = guard.sram {
            let _ = self.core.write_sram(&sram);
        }
        if let Some(rtc) = guard.rtc {
            let _ = self.core.write_rtc(&rtc);
        }
        if !guard.video_rgba.is_empty() && guard.video_width > 0 && guard.video_height > 0 {
            self.video.rgba = guard.video_rgba;
            self.video.width = guard.video_width;
            self.video.height = guard.video_height;
            self.video.frame_seq = self.video.frame_seq.wrapping_add(1);
            self.video_skipped_in_hd2d = false;
        }
    }

    /// Enter visual Rewind Timeline scrubbing mode.
    pub fn enter_rewind(&mut self) -> bool {
        if self.rewind.is_empty() {
            return false;
        }
        self.ensure_video_synced();
        self.scrub_guard = LiveSnapshotGuard::capture(
            self.core.serialize(),
            self.core.read_sram(),
            self.core.read_rtc(),
            &self.video,
        );
        self.scrub_index = self.rewind.len() - 1;
        self.mode = PlayMode::RewindScrub;
        self.wsola.reset();
        true
    }

    /// Confirm rewind to `self.scrub_index` (press A on timeline) and resume live play!
    pub fn confirm_rewind(&mut self) -> bool {
        let Some(state) = self.rewind.reconstruct(self.scrub_index) else {
            return false;
        };
        if !self.core.unserialize(&state) {
            return false;
        }
        self.rewind.truncate_after(self.scrub_index, &state);
        self.replay_rec.clear();
        self.scrub_guard.clear();
        self.mode = PlayMode::Live;
        self.pacer.reset();
        self.wsola.reset();
        // Run one silent/visible frame with zero input so screen & layers immediately reflect restored state.
        self.core.clear_audio();
        self.apply_retro_cheats_if_enabled();
        self.core.run_frame(0, false, false);
        self.collect_av(1.0);
        true
    }

    /// Cancel rewind (press B on timeline) and return to exact present state.
    pub fn cancel_rewind(&mut self) {
        if let Some(guard) = self.scrub_guard.take() {
            self.restore_guard(guard);
        }
        self.mode = PlayMode::Live;
        self.pacer.reset();
        self.wsola.reset();
    }

    /// Start Instant Highlight Replay of the last `seconds` (e.g. 15 or 30s) at `speed` (0.5× or 1.0×).
    pub fn start_highlight_replay(&mut self, seconds: usize, speed: f32) -> bool {
        let window_frames = (seconds * 60).clamp(60, SEGMENT_FRAMES * 2);
        let Some((mut pb, skip_inside)) = self.replay_rec.build_playback(window_frames, speed) else {
            return false;
        };
        self.ensure_video_synced();
        let live_guard = LiveSnapshotGuard::capture(
            self.core.serialize(),
            self.core.read_sram(),
            self.core.read_rtc(),
            &self.video,
        );
        if !self.core.unserialize(&pb.keyframe_raw) {
            return false;
        }
        // Silently advance to exact start of the highlight window.
        for _ in 0..skip_inside {
            if let Some(inp) = pb.next_input() {
                self.apply_retro_cheats_if_enabled();
                self.core.run_frame(inp, true, true);
            }
        }
        self.replay_guard = live_guard;
        self.replay_play = Some(pb);
        self.mode = PlayMode::Replay;
        self.pacer.reset();
        self.wsola.reset();
        true
    }

    /// Exit highlight replay without taking over, restoring the live progress captured before replay.
    pub fn cancel_replay(&mut self) {
        self.replay_play = None;
        if let Some(guard) = self.replay_guard.take() {
            self.restore_guard(guard);
        }
        self.mode = PlayMode::Live;
        self.pacer.reset();
        self.wsola.reset();
    }

    /// Take over live control mid-replay (press A during highlight replay)!
    pub fn takeover_replay(&mut self) {
        finish_takeover_replay_transition(
            &mut self.mode,
            &mut self.replay_play,
            &mut self.replay_guard,
            &mut self.rewind,
            &mut self.replay_rec,
        );
        self.pacer.reset();
        self.wsola.reset();
    }

    pub fn save_slot(&mut self, slot: usize) -> Result<(), String> {
        self.ensure_video_synced();
        let state = self
            .core
            .serialize()
            .ok_or_else(|| "core does not support save states".to_string())?;
        self.store
            .write_slot(slot, &state, &self.video.rgba, self.video.width, self.video.height)
    }

    /// Clear historical playback (`Replay` / `RewindScrub`) state and guards on manual state load.
    fn clear_historical_playback(&mut self) {
        finish_manual_load_transition(
            &mut self.mode,
            &mut self.replay_play,
            &mut self.replay_guard,
            &mut self.scrub_guard,
        );
    }

    pub fn load_slot(&mut self, slot: usize) -> Result<(), String> {
        let state = self
            .store
            .read_slot(slot)
            .ok_or_else(|| format!("slot {slot} is empty"))?;
        if !self.core.unserialize(&state) {
            return Err(format!("core rejected state from slot {slot}"));
        }
        self.clear_historical_playback();
        self.rewind.clear();
        self.replay_rec.clear();
        self.pacer.reset();
        self.wsola.reset();
        self.core.clear_audio();
        self.apply_retro_cheats_if_enabled();
        self.core.run_frame(0, false, false);
        self.collect_av(1.0);
        Ok(())
    }

    /// Persist live progress (`auto.state`, battery SRAM, config, metadata) without interrupting
    /// active playback — used by browser `pagehide`/`visibilitychange` and periodic checkpoints.
    /// If currently viewing a non-destructive Replay or RewindScrub, persists the preserved live
    /// snapshot guard instead of the historical preview frame!
    pub fn checkpoint_live_progress(&mut self) {
        match self.mode {
            PlayMode::Replay => {
                if let Some(ref sram) = self.replay_guard.sram {
                    let h = fnv1a_64(sram);
                    if h != self.last_sram_hash && self.store.save_sram(sram).is_ok() {
                        self.last_sram_hash = h;
                    }
                }
                if let Some(ref rtc) = self.replay_guard.rtc {
                    let h = fnv1a_64(rtc);
                    if h != self.last_rtc_hash && self.store.save_rtc(rtc).is_ok() {
                        self.last_rtc_hash = h;
                    }
                }
                if self.config.auto_resume && !self.auto_save_locked && self.frame_count > 0 {
                    if let Some(ref st) = self.replay_guard.state {
                        let _ = self.store.write_slot(
                            0,
                            st,
                            &self.replay_guard.video_rgba,
                            self.replay_guard.video_width,
                            self.replay_guard.video_height,
                        );
                    }
                }
            }
            PlayMode::RewindScrub => {
                if let Some(ref sram) = self.scrub_guard.sram {
                    let h = fnv1a_64(sram);
                    if h != self.last_sram_hash && self.store.save_sram(sram).is_ok() {
                        self.last_sram_hash = h;
                    }
                }
                if let Some(ref rtc) = self.scrub_guard.rtc {
                    let h = fnv1a_64(rtc);
                    if h != self.last_rtc_hash && self.store.save_rtc(rtc).is_ok() {
                        self.last_rtc_hash = h;
                    }
                }
                if self.config.auto_resume && !self.auto_save_locked && self.frame_count > 0 {
                    if let Some(ref st) = self.scrub_guard.state {
                        let _ = self.store.write_slot(
                            0,
                            st,
                            &self.scrub_guard.video_rgba,
                            self.scrub_guard.video_width,
                            self.scrub_guard.video_height,
                        );
                    }
                }
            }
            PlayMode::Live | PlayMode::Paused => {
                self.flush_sram_if_changed();
                if self.config.auto_resume && !self.auto_save_locked && self.frame_count > 0 {
                    let _ = self.save_slot(0);
                }
            }
        }
        if let Err(e) = self.store.save_config(&self.config) {
            eprintln!("[RAG] warning: {e}");
        }
        let now = now_unix();
        let elapsed = now.saturating_sub(self.session_start_unix);
        if elapsed > 0 {
            self.meta.play_seconds = self.meta.play_seconds.saturating_add(elapsed);
            self.session_start_unix = now;
        }
        self.meta.last_played_unix = now;
        if !self.auto_save_locked {
            if let Err(e) = self.store.save_meta(&self.meta) {
                eprintln!("[RAG] warning: {e}");
            }
        }
    }

    pub fn export_screenshot(&mut self) -> Result<PathBuf, String> {
        self.ensure_video_synced();
        let path = self.store.next_screenshot_path();
        write_png_rgba(&path, self.video.width, self.video.height, &self.video.rgba)?;
        Ok(path)
    }

    pub fn export_replay(&self) -> Result<PathBuf, String> {
        let path = self.store.next_replay_path();
        self.replay_rec.export_rgr(self.core_id, &path)?;
        Ok(path)
    }

    pub fn flush_sram_if_changed(&mut self) {
        if matches!(self.mode, PlayMode::Replay | PlayMode::RewindScrub) {
            return;
        }
        if let Some(sram) = self.core.read_sram() {
            let h = fnv1a_64(&sram);
            if h != self.last_sram_hash {
                if self.store.save_sram(&sram).is_ok() {
                    self.last_sram_hash = h;
                }
            }
        }
        if let Some(rtc) = self.core.read_rtc() {
            let h = fnv1a_64(&rtc);
            if h != self.last_rtc_hash {
                if self.store.save_rtc(&rtc).is_ok() {
                    self.last_rtc_hash = h;
                }
            }
        }
    }

    /// Graceful shutdown hook (exit or SIGTERM): restores any pre-replay/pre-scrub live state
    /// unless the player explicitly took over, then persists SRAM, RTC, `auto.state`, `rag.json`, and `meta.json`.
    pub fn shutdown_save(&mut self) {
        match self.mode {
            PlayMode::Replay => self.cancel_replay(),
            PlayMode::RewindScrub => self.cancel_rewind(),
            PlayMode::Live | PlayMode::Paused => {}
        }
        self.flush_sram_if_changed();
        if self.config.auto_resume && !self.auto_save_locked && self.frame_count > 0 {
            let _ = self.save_slot(0);
        }
        if let Err(e) = self.store.save_config(&self.config) {
            eprintln!("[RAG] warning: {e}");
        }
        let elapsed = now_unix().saturating_sub(self.session_start_unix);
        self.meta.play_seconds = self.meta.play_seconds.saturating_add(elapsed);
        self.meta.last_played_unix = now_unix();
        if !self.auto_save_locked {
            if let Err(e) = self.store.save_meta(&self.meta) {
                eprintln!("[RAG] warning: {e}");
            }
        }
    }
}

impl SaveStore {
    pub fn save_cheats_file(&self, cheats: &CheatSet) -> Result<(), String> {
        cheats.save_file(&self.cheats_path())
    }
}

/// Schedule emulated frames for one host display tick.
/// When `lock_one_step` is true at 1.0× speed on a matching ~60 Hz display, apply a lossless
/// ±0.25-frame hysteresis deadband around 1.0 (`[0.75, 1.75)`) while ALWAYS preserving fractional
/// timing error in `pacer.accum`. On-time 60 Hz refreshes with minor jitter lock cleanly to 1 step
/// with zero 0/2-frame scroll judder, while any sustained overload (even mild 18 ms ticks) builds
/// debt and emits catch-up steps without losing emulation time or starving audio.
fn schedule_live_steps(
    pacer: &mut FramePacer,
    dt_secs: f64,
    core_fps: f64,
    speed: f64,
    lock_one_step: bool,
) -> u32 {
    if lock_one_step && (speed - 1.0).abs() < 0.02 {
        let dt = dt_secs.clamp(0.0, 0.1);
        let rate = core_fps.max(1.0) * speed.clamp(0.1, 8.0);
        pacer.accum = (pacer.accum + dt * rate).min(4.0);
        if pacer.accum >= 0.75 && pacer.accum < 1.75 {
            pacer.accum -= 1.0;
            1
        } else if pacer.accum >= 1.75 {
            let steps = (pacer.accum + 0.25).floor().min(4.0) as u32;
            pacer.accum -= f64::from(steps);
            steps
        } else {
            0
        }
    } else {
        pacer.advance(dt_secs, core_fps, speed)
    }
}

fn composite_layers_into_video(layers: &LayerFrame, video: &mut VideoFrame) -> bool {
    let Some(base) = layers.slices.first() else {
        return false;
    };
    let w = layers.slices.iter().map(|s| s.width as usize).max().unwrap_or(0);
    let h = layers.slices.iter().map(|s| s.height as usize).max().unwrap_or(0);
    let byte_len = w.saturating_mul(h).saturating_mul(4);
    if byte_len == 0 {
        return false;
    }
    video.width = w as u32;
    video.height = h as u32;
    video.rgba.clear();
    if base.width == 1 && base.height == 1 && base.rgba.len() >= 4 {
        let px = [base.rgba[0], base.rgba[1], base.rgba[2], 255];
        video.rgba.reserve(byte_len);
        for _ in 0..(w * h) {
            video.rgba.extend_from_slice(&px);
        }
    } else if base.width as usize == w && base.height as usize == h && base.rgba.len() >= byte_len {
        video.rgba.extend_from_slice(&base.rgba[..byte_len]);
        for px in video.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
    } else {
        return false;
    }
    for slice in layers.slices.iter().skip(1) {
        if slice.width as usize != w || slice.height as usize != h || slice.rgba.len() < byte_len {
            continue;
        }
        for (dst, src) in video.rgba.chunks_exact_mut(4).zip(slice.rgba[..byte_len].chunks_exact(4))
        {
            let a = src[3] as u16;
            if a == 0 {
                continue;
            }
            if a == 255 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                dst[3] = 255;
            } else {
                let inv = 255 - a;
                dst[0] = ((src[0] as u16 * a + dst[0] as u16 * inv + 127) / 255) as u8;
                dst[1] = ((src[1] as u16 * a + dst[1] as u16 * inv + 127) / 255) as u8;
                dst[2] = ((src[2] as u16 * a + dst[2] as u16 * inv + 127) / 255) as u8;
                dst[3] = 255;
            }
        }
    }
    video.frame_seq = video.frame_seq.wrapping_add(1);
    true
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_layers_into_video_blends_slices_back_to_front() {
        let layers = LayerFrame {
            slices: vec![
                crate::libretro::LayerSlice {
                    kind: crate::libretro::LayerKind::BgFar,
                    width: 2,
                    height: 1,
                    depth_hint: -0.6,
                    cast_shadow: false,
                    rgba: vec![10, 20, 30, 255, 100, 100, 100, 255],
                },
                crate::libretro::LayerSlice {
                    kind: crate::libretro::LayerKind::SprFront,
                    width: 2,
                    height: 1,
                    depth_hint: 0.5,
                    cast_shadow: true,
                    rgba: vec![0, 0, 0, 0, 200, 50, 0, 255],
                },
            ],
            fallback_2d: false,
            frame_seq: 42,
        };
        let mut video = VideoFrame::default();
        assert!(composite_layers_into_video(&layers, &mut video));
        assert_eq!((video.width, video.height), (2, 1));
        assert_eq!(video.rgba, vec![10, 20, 30, 255, 200, 50, 0, 255]);
        assert_eq!(video.frame_seq, 1);

        // Also verify 1x1 uniform BgFar fast-path expands cleanly onto full playfield resolution.
        let uniform_layers = LayerFrame {
            slices: vec![
                crate::libretro::LayerSlice {
                    kind: crate::libretro::LayerKind::BgFar,
                    width: 1,
                    height: 1,
                    depth_hint: -0.6,
                    cast_shadow: false,
                    rgba: vec![92, 148, 252, 255],
                },
                crate::libretro::LayerSlice {
                    kind: crate::libretro::LayerKind::SprFront,
                    width: 2,
                    height: 1,
                    depth_hint: 0.5,
                    cast_shadow: true,
                    rgba: vec![0, 0, 0, 0, 200, 50, 0, 255],
                },
            ],
            fallback_2d: false,
            frame_seq: 43,
        };
        assert!(composite_layers_into_video(&uniform_layers, &mut video));
        assert_eq!((video.width, video.height), (2, 1));
        assert_eq!(video.rgba, vec![92, 148, 252, 255, 200, 50, 0, 255]);
    }

    #[test]
    fn vsync_lock_catches_up_when_render_tick_misses_deadline() {
        let mut pacer = FramePacer::new();
        // Jittery 60 Hz refreshes around 16.67 ms lock cleanly to 1 step with zero 0/2-step judder.
        for i in 0..20 {
            let dt = if i % 2 == 0 { 0.0162 } else { 0.0171 };
            assert_eq!(schedule_live_steps(&mut pacer, dt, 60.0, 1.0, true), 1);
        }
        // Mild sustained overload (18 ms ticks = 55.6 Hz, inside ±10%) must preserve all timing
        // debt and emulate ~1,082 frames across 1,000 ticks at 60.1 Hz.
        let mut pacer_18ms = FramePacer::new();
        let mut total_18ms = 0u32;
        for _ in 0..1000 {
            total_18ms += schedule_live_steps(&mut pacer_18ms, 0.018, 60.1, 1.0, true);
        }
        assert!(
            (1080..=1084).contains(&total_18ms),
            "sustained 18 ms ticks must emulate ~1082 frames/18s at 60.1 Hz, got {total_18ms}"
        );
        // Heavier sustained overload (20 ms ticks = 50 Hz) must emulate ~60 frames across 1.0 s.
        let mut pacer_20ms = FramePacer::new();
        let mut total_20ms = 0u32;
        for _ in 0..50 {
            total_20ms += schedule_live_steps(&mut pacer_20ms, 0.020, 60.1, 1.0, true);
        }
        assert!(
            (59..=61).contains(&total_20ms),
            "sustained 20 ms ticks must maintain ~60 emulated frames/sec, got {total_20ms}"
        );
    }

    #[test]
    fn frame_pacer_matches_core_fps_across_display_rates() {
        // 120 Hz browser display driving a 60 Hz NTSC core must run 60 emulated frames/sec.
        let mut p120 = FramePacer::new();
        let total_120: u32 = (0..120).map(|_| p120.advance(1.0 / 120.0, 60.0, 1.0)).sum();
        assert_eq!(total_120, 60);

        // 60 Hz display driving a 50 Hz PAL core must run 50 emulated frames/sec.
        let mut p50 = FramePacer::new();
        let total_50: u32 = (0..60).map(|_| p50.advance(1.0 / 60.0, 50.0, 1.0)).sum();
        assert_eq!(total_50, 50);

        // 60 Hz display driving a 59.7275 Hz GBA core for 10 seconds -> 597 frames.
        let mut pgba = FramePacer::new();
        let total_gba: u32 = (0..600).map(|_| pgba.advance(1.0 / 60.0, 59.7275, 1.0)).sum();
        assert_eq!(total_gba, 597);

        // 60 Hz display at 3× fast-forward -> 180 emulated frames/sec.
        let mut pff = FramePacer::new();
        let total_ff: u32 = (0..60).map(|_| pff.advance(1.0 / 60.0, 60.0, 3.0)).sum();
        assert_eq!(total_ff, 180);

        // 60 Hz display at 0.35× bullet time -> 21 emulated frames/sec.
        let mut pbt = FramePacer::new();
        let total_bt: u32 = (0..60).map(|_| pbt.advance(1.0 / 60.0, 60.0, 0.35)).sum();
        assert_eq!(total_bt, 21);
    }

    #[test]
    fn fast_forward_3x_audio_preserves_full_output_rate() {
        let mut resampler = StereoResampler::new(48_000.0, OUTPUT_SAMPLE_RATE as f64);
        let mut wsola = WsolaStretcher::new(OUTPUT_SAMPLE_RATE);
        let mut resampled = Vec::new();
        let mut out = Vec::new();

        // Simulate 1 second of 60 Hz display ticks at 3× speed (3 emulated frames = 2400 stereo
        // frames per display tick collected from all advanced frames before WSOLA compression).
        let frames_per_emu_frame = (OUTPUT_SAMPLE_RATE / 60) as usize;
        let mut phase = 0.0f64;
        for _tick in 0..60 {
            let mut raw = Vec::with_capacity(frames_per_emu_frame * 3 * 2);
            for _ in 0..(frames_per_emu_frame * 3) {
                let s = ((phase * std::f64::consts::TAU * 440.0 / OUTPUT_SAMPLE_RATE as f64).sin()
                    * 16000.0) as i16;
                raw.push(s);
                raw.push(s);
                phase += 1.0;
            }
            process_audio_stream(&mut resampler, &mut wsola, &raw, 3.0, &mut resampled, &mut out);
        }

        let out_stereo_frames = out.len() / 2;
        // Full 1.0s at 48 kHz = 48,000 stereo frames (minus ~1 WSOLA window latency).
        assert!(
            out_stereo_frames >= 42_000 && out_stereo_frames <= 50_000,
            "3x fast-forward WSOLA should supply ~48000 stereo frames/sec, got {out_stereo_frames}"
        );
    }

    #[test]
    fn live_snapshot_guard_restores_until_cleared_by_takeover() {
        let vf = VideoFrame {
            width: 2,
            height: 2,
            rgba: vec![42; 16],
            frame_seq: 9,
        };
        let mut guard = LiveSnapshotGuard::capture(
            Some(vec![1, 2, 3]),
            Some(vec![9, 8]),
            Some(vec![4, 5, 6, 7]),
            &vf,
        );
        assert!(guard.is_active());
        // Shutdown / cancel takes back the preserved live snapshot.
        let taken = guard.take().expect("must preserve live state before takeover");
        assert_eq!(taken.state.as_deref(), Some(&[1, 2, 3][..]));
        assert_eq!(taken.sram.as_deref(), Some(&[9, 8][..]));
        assert_eq!(taken.rtc.as_deref(), Some(&[4, 5, 6, 7][..]));
        assert_eq!(taken.video_rgba.len(), 16);
        assert!(!guard.is_active());

        // Explicit takeover clears the guard so shutdown persists the new position.
        let mut guard2 = LiveSnapshotGuard::capture(Some(vec![4]), Some(vec![5]), Some(vec![6]), &vf);
        guard2.clear();
        assert!(guard2.take().is_none());
    }

    #[test]
    fn manual_load_terminates_replay_and_rewind_guards() {
        let vf = VideoFrame {
            width: 2,
            height: 2,
            rgba: vec![99; 16],
            frame_seq: 12,
        };
        // Case 1: manual load while in Highlight Replay.
        let mut mode = PlayMode::Replay;
        let mut replay_play = Some(ReplayPlayback {
            keyframe_raw: vec![1, 2, 3],
            inputs: vec![0x01, 0x02, 0x04],
            cursor: 1,
            speed: 0.5,
        });
        let mut replay_guard =
            LiveSnapshotGuard::capture(Some(vec![7, 8]), Some(vec![9]), None, &vf);
        let mut scrub_guard = LiveSnapshotGuard::default();

        finish_manual_load_transition(&mut mode, &mut replay_play, &mut replay_guard, &mut scrub_guard);
        assert_eq!(mode, PlayMode::Live);
        assert!(replay_play.is_none(), "replay playback must stop after manual load");
        assert!(!replay_guard.is_active(), "replay guard must be cleared so cancel/exit cannot overwrite load");

        // Case 2: manual load while scrubbing Rewind timeline.
        mode = PlayMode::RewindScrub;
        scrub_guard = LiveSnapshotGuard::capture(Some(vec![10, 11]), Some(vec![12]), None, &vf);
        finish_manual_load_transition(&mut mode, &mut replay_play, &mut replay_guard, &mut scrub_guard);
        assert_eq!(mode, PlayMode::Live);
        assert!(!scrub_guard.is_active(), "rewind guard must be cleared after manual load");
    }

    #[test]
    fn replay_takeover_discards_future_rewind_history() {
        let vf = VideoFrame {
            width: 2,
            height: 2,
            rgba: vec![77; 16],
            frame_seq: 42,
        };
        let mut mode = PlayMode::Replay;
        let mut replay_play = Some(ReplayPlayback {
            keyframe_raw: vec![1, 2, 3, 4],
            inputs: vec![0x01; 60],
            cursor: 15,
            speed: 0.5,
        });
        let mut replay_guard =
            LiveSnapshotGuard::capture(Some(vec![9, 9, 9]), Some(vec![5]), None, &vf);
        let mut rewind = RewindBuffer::new(256 * 1024);
        let mut replay_rec = ReplayRecorder::default();
        let frame_rgba = vec![0u8; 16 * 16 * 4];
        rewind.push_snapshot(300, &[1u8; 64], &frame_rgba, 16, 16);
        rewind.push_snapshot(330, &[2u8; 64], &frame_rgba, 16, 16);
        assert_eq!(rewind.len(), 2);

        finish_takeover_replay_transition(
            &mut mode,
            &mut replay_play,
            &mut replay_guard,
            &mut rewind,
            &mut replay_rec,
        );
        assert_eq!(mode, PlayMode::Live);
        assert!(replay_play.is_none());
        assert!(!replay_guard.is_active());
        assert!(rewind.is_empty(), "abandoned future rewind snapshots must be cleared on takeover");
    }

    #[test]
    fn cheat_toggle_clears_recorded_replay_history() {
        let mut cheats = CheatSet::default();
        cheats.entries.push(CheatEntry::new_emulator("Infinite Lives", "SXIOPO", false));
        let mut replay_rec = ReplayRecorder::default();
        replay_rec.start_segment(0, &[1, 2, 3, 4]);
        for _ in 0..90 {
            replay_rec.push_input(0x01);
        }
        assert!(replay_rec.build_playback(60, 0.5).is_some());

        assert!(finish_cheat_toggle_transition(&mut cheats, 0, &mut replay_rec));
        assert!(cheats.entries[0].enabled);
        assert!(
            replay_rec.build_playback(60, 0.5).is_none(),
            "replay recorder must be invalidated after toggling a cheat"
        );
    }

    #[cfg(not(target_os = "emscripten"))]
    #[test]
    fn bundled_cheat_lookup_ignores_other_games_files() {
        let dir = std::env::temp_dir().join(format!("rag-bundled-cht-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sample = "cheats = 1\ncheat0_desc = \"Mario Lives\"\ncheat0_code = \"SXIOPO\"\ncheat0_enable = true\n";
        std::fs::write(dir.join("Mario.cht"), sample).unwrap();

        // Unrelated game must NOT pick up Mario.cht.
        assert!(
            load_matching_bundled_cheat_from_dir(&dir, "Zelda.cht", false).is_none(),
            "unrelated game must not bind another game's .cht file"
        );
        assert!(
            load_matching_bundled_cheat_from_dir(&dir, "Zelda.cht", true).is_none(),
            "even with generic fallback enabled, another game's .cht must not match"
        );

        // Exact/case-insensitive match binds cleanly with entries forced OFF.
        let matched = load_matching_bundled_cheat_from_dir(&dir, "mario.cht", false)
            .expect("case-insensitive stem match must load");
        assert_eq!(matched.source, CheatSourceMeta::Bundled);
        assert_eq!(matched.entries.len(), 1);
        assert!(!matched.entries[0].enabled);

        // Explicit `cheats.cht` matches only when generic fallback is allowed (`/run/content/cheats`).
        std::fs::write(dir.join("cheats.cht"), sample).unwrap();
        assert!(load_matching_bundled_cheat_from_dir(&dir, "Zelda.cht", false).is_none());
        let generic = load_matching_bundled_cheat_from_dir(&dir, "Zelda.cht", true)
            .expect("explicit cheats.cht must load inside /run/content/cheats");
        assert_eq!(generic.source, CheatSourceMeta::Bundled);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_os = "emscripten"))]
    #[test]
    fn resolves_pce_cd_syscard_bios_priority() {
        let base = std::env::temp_dir().join(format!("rag-bios-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let save_sys = base.join("save/system");
        let content_dir = base.join("content");
        let content_bios = content_dir.join("bios");
        let rom_path = content_dir.join("game.cue");
        std::fs::create_dir_all(&save_sys).unwrap();
        std::fs::create_dir_all(&content_bios).unwrap();
        std::fs::write(&rom_path, b"FILE \"track01.bin\" BINARY\n").unwrap();

        // Fallback when no syscard exists anywhere
        assert_eq!(
            resolve_system_dir(CoreId::BeetlePceFast, &save_sys, &rom_path, None),
            save_sys
        );

        // Content root syscard3.pce
        std::fs::write(content_dir.join("syscard3.pce"), b"root-bios3").unwrap();
        assert_eq!(
            resolve_system_dir(CoreId::BeetlePceFast, &save_sys, &rom_path, None),
            content_dir
        );

        // <content>/bios/syscard3.pce takes priority over <content>/syscard3.pce
        std::fs::write(content_bios.join("syscard3.pce"), b"dir-bios3").unwrap();
        assert_eq!(
            resolve_system_dir(CoreId::BeetlePceFast, &save_sys, &rom_path, None),
            content_bios
        );

        // Unrelated syscard2.pce in /save/system must NOT hide <content>/bios/syscard3.pce
        std::fs::write(save_sys.join("syscard2.pce"), b"save-bios2").unwrap();
        let merged = resolve_system_dir(CoreId::BeetlePceFast, &save_sys, &rom_path, None);
        assert_eq!(std::fs::read(merged.join("syscard2.pce")).unwrap(), b"save-bios2");
        assert_eq!(std::fs::read(merged.join("syscard3.pce")).unwrap(), b"dir-bios3");

        // /save/system/syscard3.pce takes highest priority (and all markers now live in save_sys)
        std::fs::write(save_sys.join("syscard3.pce"), b"save-bios3").unwrap();
        let sys_dir = resolve_system_dir(CoreId::BeetlePceFast, &save_sys, &rom_path, None);
        assert_eq!(sys_dir, save_sys);
        assert_eq!(std::fs::read(sys_dir.join("syscard3.pce")).unwrap(), b"save-bios3");

        // Sega CD: Japanese BIOS in /save/system must NOT hide US BIOS in <content>/bios
        std::fs::write(save_sys.join("bios_CD_J.bin"), b"jp").unwrap();
        std::fs::write(content_bios.join("bios_CD_U.bin"), b"us").unwrap();
        let scd_dir = resolve_system_dir(CoreId::GenesisPlusGx, &save_sys, &rom_path, None);
        assert_eq!(std::fs::read(scd_dir.join("bios_CD_J.bin")).unwrap(), b"jp");
        assert_eq!(std::fs::read(scd_dir.join("bios_CD_U.bin")).unwrap(), b"us");

        // Relative paths + bare ROM filename must resolve without dangling symlinks
        let orig_cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(&content_dir).unwrap();
        let rel_save_sys = PathBuf::from("../save/system");
        let bare_rom = PathBuf::from("game.cue");
        let bare_resolved =
            resolve_system_dir(CoreId::GenesisPlusGx, &rel_save_sys, &bare_rom, None);
        assert_eq!(
            std::fs::read(bare_resolved.join("bios_CD_J.bin")).unwrap(),
            b"jp"
        );
        assert_eq!(
            std::fs::read(bare_resolved.join("bios_CD_U.bin")).unwrap(),
            b"us"
        );
        // Bare filename discovers ./bios/syscard3.pce when save/system has no syscard3.pce
        let empty_save_sys = PathBuf::from("../empty_save/system");
        std::fs::create_dir_all(&empty_save_sys).unwrap();
        let bare_pce =
            resolve_system_dir(CoreId::BeetlePceFast, &empty_save_sys, &bare_rom, None);
        assert_eq!(
            std::fs::read(bare_pce.join("syscard3.pce")).unwrap(),
            b"dir-bios3"
        );
        std::env::set_current_dir(&orig_cwd).unwrap();

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn selects_bluemsx_cbios_machine_only_for_cbios_fallback() {
        let base = std::env::temp_dir().join(format!("rag-cbios-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let machines = base.join("Machines");
        std::fs::create_dir_all(machines.join("MSX - C-BIOS")).unwrap();
        std::fs::create_dir_all(machines.join("MSX2 - C-BIOS")).unwrap();
        std::fs::create_dir_all(machines.join("MSX2+ - C-BIOS")).unwrap();

        assert_eq!(bluemsx_cbios_machine_for(&base, "game.mx1"), Some("MSX - C-BIOS"));
        assert_eq!(bluemsx_cbios_machine_for(&base, "game.mx2"), Some("MSX2 - C-BIOS"));
        assert_eq!(bluemsx_cbios_machine_for(&base, "game.rom"), Some("MSX2+ - C-BIOS"));
        assert_eq!(bluemsx_cbios_machine_for(&base, "disk.dsk"), None);
        assert_eq!(bluemsx_cbios_machine_for(&base, "tape.cas"), None);
        assert_eq!(bluemsx_cbios_machine_for(&base, "coleco.col"), None);

        // Once a user-provided non-C-BIOS machine exists, defer to blueMSX Auto.
        std::fs::create_dir_all(machines.join("MSX2")).unwrap();
        assert_eq!(bluemsx_cbios_machine_for(&base, "game.rom"), None);
        assert_eq!(bluemsx_cbios_machine_for(&base, "game.mx1"), None);

        let _ = std::fs::remove_dir_all(&base);
    }
}
