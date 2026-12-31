//! Per-game persistent storage layout under `/save` (`GIZLET_SAVE_DIR`):
//! - `/save/saves/<stem>.srm`       (RetroArch-compatible battery SRAM)
//! - `/save/states/auto.{state,png}` (exit auto-resume state + screenshot)
//! - `/save/states/slot1..4.{state,png,json}` (4 manual screenshot save slots)
//! - `/save/screenshots/*.png`
//! - `/save/replays/*.rgr`
//! - `/save/cheats/<stem>.cht`
//! - `/save/rag.json`               (per-game RAG display/audio/input config)
//! - `/save/meta.json`              (playtime & session telemetry)

use crate::core_id::CoreId;
use crate::replay::write_png_rgba;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MANUAL_SLOTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisplayModeId {
    SharpPixel,
    LightCrt,
    GbMicroRelief,
    GbaLcd,
    RetroGreenLcd,
    PocketAmberLcd,
    Hd2dStatic,
    Hd2dDynamic,
}

impl DisplayModeId {
    pub fn default_for(core: CoreId) -> Self {
        if core.supports_hd2d_layers() {
            DisplayModeId::Hd2dDynamic
        } else {
            DisplayModeId::SharpPixel
        }
    }

    pub fn is_hd2d(self) -> bool {
        matches!(self, DisplayModeId::Hd2dStatic | DisplayModeId::Hd2dDynamic)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DisplayModeId::SharpPixel => "sharp-pixel",
            DisplayModeId::LightCrt => "light-crt",
            DisplayModeId::GbMicroRelief => "gb-micro-relief",
            DisplayModeId::GbaLcd => "gba-lcd",
            DisplayModeId::RetroGreenLcd => "retro-green-lcd",
            DisplayModeId::PocketAmberLcd => "pocket-amber-lcd",
            DisplayModeId::Hd2dStatic => "hd2d-static",
            DisplayModeId::Hd2dDynamic => "hd2d-dynamic",
        }
    }

    pub fn cycle_next(self, core: CoreId) -> Self {
        let list = Self::modes_for(core);
        let pos = list.iter().position(|&m| m == self).unwrap_or(0);
        list[(pos + 1) % list.len()]
    }

    pub fn modes_for(core: CoreId) -> &'static [DisplayModeId] {
        match core {
            CoreId::Nestopia => &[
                DisplayModeId::Hd2dDynamic,
                DisplayModeId::Hd2dStatic,
                DisplayModeId::LightCrt,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
                DisplayModeId::SharpPixel,
            ],
            CoreId::Gambatte => &[
                DisplayModeId::Hd2dDynamic,
                DisplayModeId::Hd2dStatic,
                DisplayModeId::GbMicroRelief,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
                DisplayModeId::SharpPixel,
            ],
            CoreId::Mgba => &[
                DisplayModeId::Hd2dDynamic,
                DisplayModeId::Hd2dStatic,
                DisplayModeId::GbaLcd,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
                DisplayModeId::LightCrt,
                DisplayModeId::SharpPixel,
            ],
            CoreId::Snes9x2010 | CoreId::BeetlePceFast => &[
                DisplayModeId::Hd2dDynamic,
                DisplayModeId::Hd2dStatic,
                DisplayModeId::LightCrt,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
                DisplayModeId::SharpPixel,
            ],
            CoreId::BeetleWswan => &[
                DisplayModeId::Hd2dDynamic,
                DisplayModeId::Hd2dStatic,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
                DisplayModeId::LightCrt,
                DisplayModeId::SharpPixel,
            ],
            CoreId::GenesisPlusGx
            | CoreId::Picodrive
            | CoreId::Stella2014
            | CoreId::MednafenNgp
            | CoreId::Handy
            | CoreId::MednafenVb
            | CoreId::Gw
            | CoreId::Bluemsx
            | CoreId::Fake08 => &[
                DisplayModeId::SharpPixel,
                DisplayModeId::LightCrt,
                DisplayModeId::RetroGreenLcd,
                DisplayModeId::PocketAmberLcd,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GbPaletteId {
    DmgGreen,
    PocketOlive,
    GbLightCyan,
    ClassicGray,
}

impl GbPaletteId {
    pub const ALL: [GbPaletteId; 4] = [
        GbPaletteId::DmgGreen,
        GbPaletteId::PocketOlive,
        GbPaletteId::GbLightCyan,
        GbPaletteId::ClassicGray,
    ];

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NesPaletteId {
    Canonical,
    Consumer,
    PvmRgb,
    SonyCxa,
}

impl NesPaletteId {
    pub const ALL: [NesPaletteId; 4] = [
        NesPaletteId::Canonical,
        NesPaletteId::Consumer,
        NesPaletteId::PvmRgb,
        NesPaletteId::SonyCxa,
    ];

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn nestopia_option_value(self) -> &'static str {
        match self {
            NesPaletteId::Canonical => "canonical",
            NesPaletteId::Consumer => "consumer",
            NesPaletteId::PvmRgb => "rgb",
            NesPaletteId::SonyCxa => "cxa2025as",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum R2Action {
    FastForward,
    BulletTime,
    Rewind,
}

impl R2Action {
    pub fn next(self) -> Self {
        match self {
            R2Action::FastForward => R2Action::BulletTime,
            R2Action::BulletTime => R2Action::Rewind,
            R2Action::Rewind => R2Action::FastForward,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hd2dViewPreset {
    /// Full-bleed Pocket-Museum style theater (0° base angle, overscanned parallax, soft shadows,
    /// free Right-Stick 3D orbit).
    #[default]
    Auto,
    /// Octopath / tilt-shift tabletop diorama top-down angle.
    DioramaTop,
    /// Left-angle 3D shadow-box perspective revealing physical layer Z separation.
    Left3d,
    /// Right-angle 3D shadow-box perspective.
    Right3d,
    /// Pulled-back miniature floating 3D shadow-box stage inside a recessed dark theater frame.
    WideStage,
}

impl Hd2dViewPreset {
    pub const ALL: [Hd2dViewPreset; 5] = [
        Hd2dViewPreset::Auto,
        Hd2dViewPreset::DioramaTop,
        Hd2dViewPreset::Left3d,
        Hd2dViewPreset::Right3d,
        Hd2dViewPreset::WideStage,
    ];

    pub fn cycle(self, dir: i8) -> Self {
        let i = Self::ALL.iter().position(|&v| v == self).unwrap_or(0);
        let n = Self::ALL.len();
        let next = if dir < 0 { (i + n - 1) % n } else { (i + 1) % n };
        Self::ALL[next]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WswanRotation {
    #[default]
    Manual,
    Landscape,
    Portrait,
}

impl WswanRotation {
    pub const ALL: [WswanRotation; 3] = [
        WswanRotation::Manual,
        WswanRotation::Landscape,
        WswanRotation::Portrait,
    ];

    pub fn cycle(self, dir: i8) -> Self {
        let i = Self::ALL.iter().position(|&v| v == self).unwrap_or(0);
        let n = Self::ALL.len();
        let next = if dir < 0 { (i + n - 1) % n } else { (i + 1) % n };
        Self::ALL[next]
    }

    pub fn wswan_option_value(self) -> &'static str {
        match self {
            WswanRotation::Manual => "manual",
            WswanRotation::Landscape => "landscape",
            WswanRotation::Portrait => "portrait",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AspectMode {
    /// Core-reported native display aspect ratio (letterboxed / pillarboxed, centered).
    #[default]
    Native,
    /// Classic 4:3 frame (eliminates FC/SFC side black bars on 4:3 handheld displays).
    #[serde(rename = "4:3", alias = "4x3", alias = "4-3", alias = "four-three")]
    Ratio4x3,
    /// Stretch edge-to-edge to fill the entire display.
    Full,
    /// Largest pixel-exact integer multiple fitting inside the display (PAR-quantized for
    /// anamorphic hi-res / interlace / Atari 2600 frames; falls back safely when < 1×).
    Integer,
}

impl AspectMode {
    pub const ALL: [AspectMode; 4] = [
        AspectMode::Native,
        AspectMode::Ratio4x3,
        AspectMode::Full,
        AspectMode::Integer,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AspectMode::Native => "native",
            AspectMode::Ratio4x3 => "4:3",
            AspectMode::Full => "full",
            AspectMode::Integer => "integer",
        }
    }

    pub fn cycle(self, dir: i8) -> Self {
        let i = Self::ALL.iter().position(|&v| v == self).unwrap_or(0);
        let n = Self::ALL.len();
        let next = if dir < 0 { (i + n - 1) % n } else { (i + 1) % n };
        Self::ALL[next]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RagConfig {
    pub display_mode: DisplayModeId,
    pub aspect_mode: AspectMode,
    pub hd2d_depth: f32,
    pub hd2d_view: Hd2dViewPreset,
    pub gb_palette: GbPaletteId,
    pub nes_palette: NesPaletteId,
    pub wswan_rotation: WswanRotation,
    pub bullet_speed: f32,
    pub fast_forward_speed: f32,
    pub r2_action: R2Action,
    pub rewind_enabled: bool,
    pub run_ahead: bool,
    pub auto_resume: bool,
    pub lcd_ghosting: bool,
    pub volume: f32,
}

impl Default for RagConfig {
    fn default() -> Self {
        Self {
            display_mode: DisplayModeId::Hd2dDynamic,
            aspect_mode: AspectMode::Native,
            hd2d_depth: 1.6,
            hd2d_view: Hd2dViewPreset::Auto,
            gb_palette: GbPaletteId::DmgGreen,
            nes_palette: NesPaletteId::Canonical,
            wswan_rotation: WswanRotation::Manual,
            bullet_speed: 0.35,
            fast_forward_speed: 3.0,
            r2_action: R2Action::FastForward,
            rewind_enabled: true,
            run_ahead: true,
            auto_resume: true,
            lcd_ghosting: true,
            volume: 1.0,
        }
    }
}

impl RagConfig {
    pub fn default_for(core: CoreId) -> Self {
        Self {
            display_mode: DisplayModeId::default_for(core),
            run_ahead: core.default_run_ahead(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameMeta {
    pub rom_name: String,
    pub core: String,
    pub play_seconds: u64,
    pub launch_count: u64,
    pub last_played_unix: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotInfo {
    /// 0 = auto, 1..=4 = manual slots.
    pub slot: usize,
    pub exists: bool,
    pub updated_unix: u64,
    pub state_path: PathBuf,
    pub thumb_path: PathBuf,
}

pub struct SaveStore {
    pub root: PathBuf,
    pub rom_stem: String,
}

impl SaveStore {
    pub fn new(root: PathBuf, rom_stem: String) -> Self {
        let store = Self { root, rom_stem };
        store.ensure_dirs();
        store
    }

    pub fn ensure_dirs(&self) {
        for sub in ["saves", "states", "system", "screenshots", "replays", "cheats", "logs"] {
            let _ = std::fs::create_dir_all(self.root.join(sub));
        }
    }

    pub fn saves_dir(&self) -> PathBuf {
        self.root.join("saves")
    }

    pub fn system_dir(&self) -> PathBuf {
        self.root.join("system")
    }

    pub fn states_dir(&self) -> PathBuf {
        self.root.join("states")
    }

    pub fn screenshots_dir(&self) -> PathBuf {
        self.root.join("screenshots")
    }

    pub fn replays_dir(&self) -> PathBuf {
        self.root.join("replays")
    }

    pub fn srm_path(&self) -> PathBuf {
        self.saves_dir().join(format!("{}.srm", self.rom_stem))
    }

    pub fn rtc_path(&self) -> PathBuf {
        self.saves_dir().join(format!("{}.rtc", self.rom_stem))
    }

    pub fn cheats_path(&self) -> PathBuf {
        self.root.join("cheats").join(format!("{}.cht", self.rom_stem))
    }

    pub fn config_path(&self) -> PathBuf {
        self.root.join("rag.json")
    }

    pub fn meta_path(&self) -> PathBuf {
        self.root.join("meta.json")
    }

    pub fn state_path(&self, slot: usize) -> PathBuf {
        if slot == 0 {
            self.states_dir().join("auto.state")
        } else {
            self.states_dir().join(format!("slot{slot}.state"))
        }
    }

    pub fn thumb_path(&self, slot: usize) -> PathBuf {
        if slot == 0 {
            self.states_dir().join("auto.png")
        } else {
            self.states_dir().join(format!("slot{slot}.png"))
        }
    }

    pub fn load_config(&self, core: CoreId) -> RagConfig {
        std::fs::read_to_string(self.config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| RagConfig::default_for(core))
    }

    pub fn save_config(&self, cfg: &RagConfig) -> Result<(), String> {
        let json = serde_json::to_string_pretty(cfg)
            .map_err(|e| format!("failed serializing rag.json: {e}"))?;
        atomic_write(&self.config_path(), json.as_bytes())
    }

    pub fn read_raw_meta(&self) -> Option<GameMeta> {
        std::fs::read_to_string(self.meta_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn load_meta(&self, rom_name: &str, core: CoreId) -> GameMeta {
        let mut meta: GameMeta = self.read_raw_meta().unwrap_or_default();
        if meta.rom_name.is_empty() {
            meta.rom_name = rom_name.to_string();
        }
        meta.core = core.canonical_name().to_string();
        meta
    }

    /// Move existing state/thumbnail files for `slots` into `states/legacy/<label>/` so a core
    /// change or incompatible savestate never silently overwrites previous suspended progress.
    /// Returns `Ok(Some(archive_dir))` when at least one file was archived, or `Ok(None)` when
    /// none of the selected slots had files on disk.
    pub fn archive_states_for_core(
        &self,
        label: &str,
        slots: &[usize],
    ) -> Result<Option<PathBuf>, String> {
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for &slot in slots {
            for path in [self.state_path(slot), self.thumb_path(slot)] {
                if path.is_file() {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        files.push((path.clone(), name.to_string()));
                    }
                }
            }
        }
        if files.is_empty() {
            return Ok(None);
        }

        let safe_label: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let safe_label = if safe_label.trim_matches('_').is_empty() {
            "legacy".to_string()
        } else {
            safe_label
        };

        let base_dir = self.states_dir().join("legacy").join(&safe_label);
        let needs_subdir = files.iter().any(|(_, name)| base_dir.join(name).exists());
        let archive_dir = if !needs_subdir {
            base_dir
        } else {
            let ts = now_unix();
            let mut candidate = base_dir.join(ts.to_string());
            let mut seq = 1u32;
            while candidate.exists() {
                candidate = base_dir.join(format!("{ts}-{seq}"));
                seq = seq.saturating_add(1);
            }
            candidate
        };

        std::fs::create_dir_all(&archive_dir)
            .map_err(|e| format!("failed creating legacy state dir {}: {e}", archive_dir.display()))?;

        // Snapshot prior meta.json beside archived states so their origin core remains self-evident.
        let meta_src = self.meta_path();
        let meta_dst = archive_dir.join("meta.json");
        if meta_src.is_file() && !meta_dst.exists() {
            let _ = std::fs::copy(&meta_src, &meta_dst);
        }

        for (src, name) in files {
            let dst = archive_dir.join(&name);
            if let Err(rename_err) = std::fs::rename(&src, &dst) {
                std::fs::copy(&src, &dst).map_err(|copy_err| {
                    format!(
                        "failed archiving {} -> {} (rename: {rename_err}; copy: {copy_err})",
                        src.display(),
                        dst.display()
                    )
                })?;
                std::fs::remove_file(&src).map_err(|rm_err| {
                    format!("failed removing archived source {}: {rm_err}", src.display())
                })?;
            }
        }

        Ok(Some(archive_dir))
    }

    pub fn save_meta(&self, meta: &GameMeta) -> Result<(), String> {
        let json = serde_json::to_string_pretty(meta)
            .map_err(|e| format!("failed serializing meta.json: {e}"))?;
        atomic_write(&self.meta_path(), json.as_bytes())
    }

    pub fn load_sram(&self) -> Option<Vec<u8>> {
        std::fs::read(self.srm_path()).ok()
    }

    pub fn save_sram(&self, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        atomic_write(&self.srm_path(), data)
    }

    pub fn load_rtc(&self) -> Option<Vec<u8>> {
        std::fs::read(self.rtc_path()).ok()
    }

    pub fn save_rtc(&self, data: &[u8]) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        atomic_write(&self.rtc_path(), data)
    }

    pub fn write_slot(
        &self,
        slot: usize,
        raw_state: &[u8],
        frame_rgba: &[u8],
        w: u32,
        h: u32,
    ) -> Result<(), String> {
        let compressed = lz4_flex::compress_prepend_size(raw_state);
        atomic_write(&self.state_path(slot), &compressed)?;
        if w > 0 && h > 0 && frame_rgba.len() >= (w as usize) * (h as usize) * 4 {
            let _ = write_png_rgba(&self.thumb_path(slot), w, h, frame_rgba);
        }
        Ok(())
    }

    pub fn read_slot(&self, slot: usize) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.state_path(slot)).ok()?;
        lz4_flex::decompress_size_prepended(&bytes).ok().or(Some(bytes))
    }

    pub fn slot_info(&self, slot: usize) -> SlotInfo {
        let state_path = self.state_path(slot);
        let thumb_path = self.thumb_path(slot);
        let meta = std::fs::metadata(&state_path).ok();
        let exists = meta.as_ref().is_some_and(|m| m.is_file() && m.len() > 0);
        let updated_unix = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        SlotInfo {
            slot,
            exists,
            updated_unix,
            state_path,
            thumb_path,
        }
    }

    pub fn all_slots(&self) -> Vec<SlotInfo> {
        (0..=MANUAL_SLOTS).map(|s| self.slot_info(s)).collect()
    }

    pub fn next_screenshot_path(&self) -> PathBuf {
        let ts = now_unix();
        self.screenshots_dir().join(format!("{}-{ts}.png", self.rom_stem))
    }

    pub fn next_replay_path(&self) -> PathBuf {
        let ts = now_unix();
        self.replays_dir().join(format!("{}-{ts}.rgr", self.rom_stem))
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating dir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data).map_err(|e| format!("failed writing {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("failed renaming {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_use_vivid_hd2d_for_layered_cores_and_sharp_pixel_for_2d_cores() {
        for core in CoreId::ALL {
            let cfg = RagConfig::default_for(core);
            assert!((cfg.hd2d_depth - 1.6).abs() < 1e-6);
            if core.supports_hd2d_layers() {
                assert_eq!(cfg.display_mode, DisplayModeId::Hd2dDynamic);
                assert_eq!(DisplayModeId::modes_for(core)[0], DisplayModeId::Hd2dDynamic);
            } else {
                assert_eq!(cfg.display_mode, DisplayModeId::SharpPixel);
                assert_eq!(DisplayModeId::modes_for(core)[0], DisplayModeId::SharpPixel);
            }
        }
    }

    #[test]
    fn wswan_rotation_cycles_and_defaults_backwards_compatibly() {
        assert_eq!(WswanRotation::Manual.cycle(1), WswanRotation::Landscape);
        assert_eq!(WswanRotation::Landscape.cycle(1), WswanRotation::Portrait);
        assert_eq!(WswanRotation::Portrait.cycle(1), WswanRotation::Manual);
        assert_eq!(WswanRotation::Manual.cycle(-1), WswanRotation::Portrait);
        assert_eq!(WswanRotation::Portrait.wswan_option_value(), "portrait");

        let legacy: RagConfig = serde_json::from_str(r#"{"volume":0.75}"#).unwrap();
        assert_eq!(legacy.wswan_rotation, WswanRotation::Manual);
        assert_eq!(legacy.aspect_mode, AspectMode::Native);
        assert!((legacy.volume - 0.75).abs() < 1e-6);
    }

    #[test]
    fn aspect_mode_cycles_and_roundtrips_with_aliases() {
        assert_eq!(AspectMode::Native.cycle(1), AspectMode::Ratio4x3);
        assert_eq!(AspectMode::Ratio4x3.cycle(1), AspectMode::Full);
        assert_eq!(AspectMode::Full.cycle(1), AspectMode::Integer);
        assert_eq!(AspectMode::Integer.cycle(1), AspectMode::Native);
        assert_eq!(AspectMode::Native.cycle(-1), AspectMode::Integer);
        assert_eq!(AspectMode::Ratio4x3.cycle(-1), AspectMode::Native);

        for mode in AspectMode::ALL {
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(json, format!("\"{}\"", mode.as_str()));
            let parsed: AspectMode = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, mode);
        }
        for alias in [r#""4:3""#, r#""4x3""#, r#""4-3""#, r#""four-three""#] {
            let parsed: AspectMode = serde_json::from_str(alias).unwrap();
            assert_eq!(parsed, AspectMode::Ratio4x3);
        }
    }

    #[test]
    fn preserves_legacy_states_on_core_migration_without_overwriting_backups() {
        let root = std::env::temp_dir().join(format!(
            "rag-legacy-state-test-{}-{}",
            std::process::id(),
            now_unix()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let store = SaveStore::new(root.clone(), "game".to_string());

        let old_meta = GameMeta {
            rom_name: "game".to_string(),
            core: "bsnes_mercury_performance".to_string(),
            play_seconds: 120,
            launch_count: 3,
            last_played_unix: 1000,
        };
        store.save_meta(&old_meta).unwrap();
        store.save_sram(b"SRAM_BYTES").unwrap();
        std::fs::write(store.state_path(0), b"BSNES_AUTO_V1").unwrap();
        std::fs::write(store.thumb_path(0), b"PNG_AUTO_V1").unwrap();
        std::fs::write(store.state_path(1), b"BSNES_SLOT1_V1").unwrap();

        let raw = store.read_raw_meta().unwrap();
        assert_eq!(raw.core, "bsnes_mercury_performance");

        let all_slots: Vec<usize> = (0..=MANUAL_SLOTS).collect();
        let dir1 = store
            .archive_states_for_core(&raw.core, &all_slots)
            .unwrap()
            .expect("expected legacy archive directory");
        assert!(dir1.ends_with("legacy/bsnes_mercury_performance"));
        assert_eq!(std::fs::read(dir1.join("auto.state")).unwrap(), b"BSNES_AUTO_V1");
        assert_eq!(std::fs::read(dir1.join("auto.png")).unwrap(), b"PNG_AUTO_V1");
        assert_eq!(std::fs::read(dir1.join("slot1.state")).unwrap(), b"BSNES_SLOT1_V1");
        assert!(dir1.join("meta.json").is_file());
        assert!(!store.state_path(0).exists());
        assert!(!store.state_path(1).exists());
        assert_eq!(store.load_sram().unwrap(), b"SRAM_BYTES");

        // Second archive with the same label must not overwrite the first backup.
        std::fs::write(store.state_path(0), b"BSNES_AUTO_V2").unwrap();
        let dir2 = store
            .archive_states_for_core("bsnes_mercury_performance", &[0])
            .unwrap()
            .expect("expected timestamped backup directory");
        assert_ne!(dir1, dir2);
        assert_eq!(std::fs::read(dir1.join("auto.state")).unwrap(), b"BSNES_AUTO_V1");
        assert_eq!(std::fs::read(dir2.join("auto.state")).unwrap(), b"BSNES_AUTO_V2");

        let _ = std::fs::remove_dir_all(&root);
    }
}
