//! Core identifier, CLI alias resolution, and ROM extension inference.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Canonical platform ID inside `cheats.ragdb` (`RGCH` v1), matching `runtime/cheats.lock.json`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheatPlatform {
    Nes = 1,
    Gb = 2,
    Gba = 3,
    Snes = 4,
    Pce = 5,
    Wswan = 6,
    Md = 7,
    Sms = 8,
    Gg = 9,
    SegaCd = 10,
    Sega32x = 11,
    Atari2600 = 12,
    Ngp = 13,
    Lynx = 14,
    Vboy = 15,
    Msx = 16,
}

impl CheatPlatform {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Nes),
            2 => Some(Self::Gb),
            3 => Some(Self::Gba),
            4 => Some(Self::Snes),
            5 => Some(Self::Pce),
            6 => Some(Self::Wswan),
            7 => Some(Self::Md),
            8 => Some(Self::Sms),
            9 => Some(Self::Gg),
            10 => Some(Self::SegaCd),
            11 => Some(Self::Sega32x),
            12 => Some(Self::Atari2600),
            13 => Some(Self::Ngp),
            14 => Some(Self::Lynx),
            15 => Some(Self::Vboy),
            16 => Some(Self::Msx),
            _ => None,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Nes => "nes",
            Self::Gb => "gb",
            Self::Gba => "gba",
            Self::Snes => "snes",
            Self::Pce => "pce",
            Self::Wswan => "wswan",
            Self::Md => "md",
            Self::Sms => "sms",
            Self::Gg => "gg",
            Self::SegaCd => "segacd",
            Self::Sega32x => "sega32x",
            Self::Atari2600 => "atari2600",
            Self::Ngp => "ngp",
            Self::Lynx => "lynx",
            Self::Vboy => "vboy",
            Self::Msx => "msx",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nes => "NES / FC",
            Self::Gb => "GB / GBC",
            Self::Gba => "GBA",
            Self::Snes => "SNES / SFC",
            Self::Pce => "PCE / CD",
            Self::Wswan => "WS / WSC",
            Self::Md => "MD / Genesis",
            Self::Sms => "SMS / SG-1000",
            Self::Gg => "Game Gear",
            Self::SegaCd => "Sega CD",
            Self::Sega32x => "Sega 32X",
            Self::Atari2600 => "Atari 2600",
            Self::Ngp => "NGP / NGPC",
            Self::Lynx => "Atari Lynx",
            Self::Vboy => "Virtual Boy",
            Self::Msx => "MSX / Coleco",
        }
    }

    /// Short format hint shown in the manual cheat entry UI.
    pub fn code_format_hint(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::Nes, true) => "Game Genie (6/8位) 或 地址:数值",
            (Self::Nes, false) => "Game Genie (6/8 chars) or ADDR:VAL",
            (Self::Gb, true) => "GameShark (8位) / Game Genie (XXX-XXX-XXX)",
            (Self::Gb, false) => "GameShark (8 hex) / Game Genie (XXX-XXX-XXX)",
            (Self::Gba, true) => "GameShark / Action Replay / CodeBreaker (多行用 + 分隔)",
            (Self::Gba, false) => "GameShark / Action Replay / CodeBreaker (+ separated)",
            (Self::Snes, true) => "Pro Action Replay (8位) / Game Genie (XXXX-XXXX)",
            (Self::Snes, false) => "Pro Action Replay (8 hex) / Game Genie (XXXX-XXXX)",
            (Self::Md | Self::Sms | Self::Gg | Self::SegaCd, true) => "Game Genie (XXXX-XXXX) / Action Replay (XXXXXX:XXXX)",
            (Self::Md | Self::Sms | Self::Gg | Self::SegaCd, false) => "Game Genie (XXXX-XXXX) / Action Replay (XXXXXX:XXXX)",
            (_, true) => "RAM 地址=数值（例：0x008E=9 或 142=9）",
            (_, false) => "RAM addr=val (e.g. 0x008E=9 or 142=9)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoreId {
    #[serde(rename = "nestopia")]
    Nestopia,
    #[serde(rename = "gambatte")]
    Gambatte,
    #[serde(rename = "mgba")]
    Mgba,
    #[serde(rename = "snes9x2010", alias = "bsnes_mercury_performance")]
    Snes9x2010,
    #[serde(rename = "beetle_pce_fast")]
    BeetlePceFast,
    #[serde(rename = "beetle_wswan")]
    BeetleWswan,
    #[serde(rename = "genesis_plus_gx")]
    GenesisPlusGx,
    #[serde(rename = "picodrive")]
    Picodrive,
    #[serde(rename = "stella2014")]
    Stella2014,
    #[serde(rename = "mednafen_ngp")]
    MednafenNgp,
    #[serde(rename = "handy")]
    Handy,
    #[serde(rename = "mednafen_vb")]
    MednafenVb,
    #[serde(rename = "gw")]
    Gw,
    #[serde(rename = "bluemsx")]
    Bluemsx,
    #[serde(rename = "fake08")]
    Fake08,
}

impl CoreId {
    pub const ALL: [CoreId; 15] = [
        CoreId::Nestopia,
        CoreId::Gambatte,
        CoreId::Mgba,
        CoreId::Snes9x2010,
        CoreId::BeetlePceFast,
        CoreId::BeetleWswan,
        CoreId::GenesisPlusGx,
        CoreId::Picodrive,
        CoreId::Stella2014,
        CoreId::MednafenNgp,
        CoreId::Handy,
        CoreId::MednafenVb,
        CoreId::Gw,
        CoreId::Bluemsx,
        CoreId::Fake08,
    ];

    /// Whether this core implements Gizlet's PPU layer separation extension (`include/gizlet_layers.h`).
    pub fn supports_hd2d_layers(self) -> bool {
        matches!(
            self,
            CoreId::Nestopia
                | CoreId::Gambatte
                | CoreId::Mgba
                | CoreId::Snes9x2010
                | CoreId::BeetlePceFast
                | CoreId::BeetleWswan
        )
    }

    /// Whether this core implements libretro `retro_cheat_set` (`cheats = "true"` in `cores/info/*.info`).
    pub fn supports_emu_cheats(self) -> bool {
        matches!(
            self,
            CoreId::Nestopia
                | CoreId::Gambatte
                | CoreId::Mgba
                | CoreId::Snes9x2010
                | CoreId::GenesisPlusGx
        )
    }

    /// Resolve the bundled offline `cheats.ragdb` platform bucket for this core and ROM filename.
    pub fn cheat_platform_id(self, rom_filename: &str) -> Option<CheatPlatform> {
        let ext = Path::new(rom_filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase());
        match self {
            CoreId::Nestopia => Some(CheatPlatform::Nes),
            CoreId::Gambatte => Some(CheatPlatform::Gb),
            CoreId::Mgba => Some(CheatPlatform::Gba),
            CoreId::Snes9x2010 => Some(CheatPlatform::Snes),
            CoreId::BeetlePceFast => Some(CheatPlatform::Pce),
            CoreId::BeetleWswan => Some(CheatPlatform::Wswan),
            CoreId::GenesisPlusGx => match ext.as_deref() {
                Some("sms") | Some("sg") => Some(CheatPlatform::Sms),
                Some("gg") => Some(CheatPlatform::Gg),
                Some("chd") | Some("cue") | Some("ccd") | Some("iso") => Some(CheatPlatform::SegaCd),
                _ => Some(CheatPlatform::Md),
            },
            CoreId::Picodrive => match ext.as_deref() {
                Some("32x") => Some(CheatPlatform::Sega32x),
                Some("sms") => Some(CheatPlatform::Sms),
                Some("chd") | Some("cue") | Some("iso") => Some(CheatPlatform::SegaCd),
                _ => Some(CheatPlatform::Md),
            },
            CoreId::Stella2014 => Some(CheatPlatform::Atari2600),
            CoreId::MednafenNgp => Some(CheatPlatform::Ngp),
            CoreId::Handy => Some(CheatPlatform::Lynx),
            CoreId::MednafenVb => Some(CheatPlatform::Vboy),
            CoreId::Bluemsx => Some(CheatPlatform::Msx),
            CoreId::Gw | CoreId::Fake08 => None,
        }
    }

    /// Canonical short name matching Gizlet / RetroArch conventions.
    pub fn canonical_name(self) -> &'static str {
        match self {
            CoreId::Nestopia => "nestopia",
            CoreId::Gambatte => "gambatte",
            CoreId::Mgba => "mgba",
            CoreId::Snes9x2010 => "snes9x2010",
            CoreId::BeetlePceFast => "beetle_pce_fast",
            CoreId::BeetleWswan => "beetle_wswan",
            CoreId::GenesisPlusGx => "genesis_plus_gx",
            CoreId::Picodrive => "picodrive",
            CoreId::Stella2014 => "stella2014",
            CoreId::MednafenNgp => "mednafen_ngp",
            CoreId::Handy => "handy",
            CoreId::MednafenVb => "mednafen_vb",
            CoreId::Gw => "gw",
            CoreId::Bluemsx => "bluemsx",
            CoreId::Fake08 => "fake08",
        }
    }

    /// System label for UI and metadata.
    pub fn system_label(self) -> &'static str {
        match self {
            CoreId::Nestopia => "NES / FC",
            CoreId::Gambatte => "GB / GBC",
            CoreId::Mgba => "GBA",
            CoreId::Snes9x2010 => "SNES / SFC",
            CoreId::BeetlePceFast => "PCE / TG-16 / CD",
            CoreId::BeetleWswan => "WS / WSC",
            CoreId::GenesisPlusGx => "MD / SMS / GG / CD",
            CoreId::Picodrive => "Sega 32X / MD",
            CoreId::Stella2014 => "Atari 2600",
            CoreId::MednafenNgp => "NGP / NGPC",
            CoreId::Handy => "Atari Lynx",
            CoreId::MednafenVb => "Virtual Boy",
            CoreId::Gw => "Game & Watch",
            CoreId::Bluemsx => "MSX / MSX2",
            CoreId::Fake08 => "PICO-8",
        }
    }

    /// Native display aspect ratio (width / height).
    pub fn default_aspect(self) -> f32 {
        match self {
            CoreId::Nestopia => 4.0 / 3.0,
            CoreId::Gambatte => 160.0 / 144.0,
            CoreId::Mgba => 240.0 / 160.0,
            CoreId::Snes9x2010 => 4.0 / 3.0,
            CoreId::BeetlePceFast => 4.0 / 3.0,
            CoreId::BeetleWswan => 224.0 / 144.0,
            CoreId::GenesisPlusGx => 4.0 / 3.0,
            CoreId::Picodrive => 4.0 / 3.0,
            CoreId::Stella2014 => 4.0 / 3.0,
            CoreId::MednafenNgp => 160.0 / 152.0,
            CoreId::Handy => 160.0 / 102.0,
            CoreId::MednafenVb => 384.0 / 224.0,
            CoreId::Gw => 4.0 / 3.0,
            CoreId::Bluemsx => 4.0 / 3.0,
            CoreId::Fake08 => 1.0,
        }
    }

    /// Native shared library filename stem (`<name>_libretro`).
    pub fn lib_stem(self) -> &'static str {
        match self {
            CoreId::Nestopia => "nestopia_libretro",
            CoreId::Gambatte => "gambatte_libretro",
            CoreId::Mgba => "mgba_libretro",
            CoreId::Snes9x2010 => "snes9x2010_libretro",
            CoreId::BeetlePceFast => "mednafen_pce_fast_libretro",
            CoreId::BeetleWswan => "mednafen_wswan_libretro",
            CoreId::GenesisPlusGx => "genesis_plus_gx_libretro",
            CoreId::Picodrive => "picodrive_libretro",
            CoreId::Stella2014 => "stella2014_libretro",
            CoreId::MednafenNgp => "mednafen_ngp_libretro",
            CoreId::Handy => "handy_libretro",
            CoreId::MednafenVb => "mednafen_vb_libretro",
            CoreId::Gw => "gw_libretro",
            CoreId::Bluemsx => "bluemsx_libretro",
            CoreId::Fake08 => "fake08_libretro",
        }
    }

    /// Platform-specific shared library filename.
    pub fn lib_filename(self) -> String {
        let ext = if cfg!(target_os = "macos") {
            "dylib"
        } else if cfg!(target_os = "windows") {
            "dll"
        } else {
            "so"
        };
        format!("{}.{ext}", self.lib_stem())
    }

    /// Whether 1-frame Run-Ahead is enabled by default for this core.
    /// Disabled by default on ARM64 Linux handhelds (RK3326 Cortex-A35) to keep
    /// full 60 FPS headroom; users can still toggle it on per game in the overlay.
    pub fn default_run_ahead(self) -> bool {
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        {
            let _ = self;
            false
        }
        #[cfg(not(all(target_os = "linux", target_arch = "aarch64")))]
        {
            matches!(self, CoreId::Nestopia | CoreId::Gambatte)
        }
    }

    /// Parse `--core` CLI value (supports aliases from `runtime-retroarch` and short system names).
    pub fn parse_alias(raw: &str) -> Option<CoreId> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nestopia" | "nestopia_libretro" | "nestopia_libretro.so"
            | "nestopia_libretro.dylib" | "nestopia_libretro.dll" | "nes" | "fc" | "fds" => {
                Some(CoreId::Nestopia)
            }
            "gambatte" | "gambatte_libretro" | "gambatte_libretro.so"
            | "gambatte_libretro.dylib" | "gambatte_libretro.dll" | "gb" | "gbc" => {
                Some(CoreId::Gambatte)
            }
            "mgba" | "mgba_libretro" | "mgba_libretro.so" | "mgba_libretro.dylib"
            | "mgba_libretro.dll" | "gba" => Some(CoreId::Mgba),
            "snes9x2010"
            | "snes9x2010_libretro"
            | "snes9x2010_libretro.so"
            | "snes9x2010_libretro.dylib"
            | "snes9x2010_libretro.dll"
            | "snes9x"
            | "snes9x-2010"
            | "bsnes_mercury_performance"
            | "bsnes_mercury_performance_libretro"
            | "bsnes_mercury_performance_libretro.so"
            | "bsnes_mercury_performance_libretro.dylib"
            | "bsnes_mercury_performance_libretro.dll"
            | "bsnes_mercury"
            | "bsnes-mercury"
            | "bsnes-mercury-performance"
            | "bsnes"
            | "snes"
            | "sfc"
            | "smc" => Some(CoreId::Snes9x2010),
            "beetle_pce_fast"
            | "beetle-pce-fast"
            | "mednafen_pce_fast"
            | "mednafen_pce_fast_libretro"
            | "mednafen_pce_fast_libretro.so"
            | "mednafen_pce_fast_libretro.dylib"
            | "mednafen_pce_fast_libretro.dll"
            | "pce"
            | "pce_fast"
            | "pce_cd"
            | "pcecd"
            | "tg16" => Some(CoreId::BeetlePceFast),
            "beetle_wswan"
            | "beetle-wswan"
            | "mednafen_wswan"
            | "mednafen_wswan_libretro"
            | "mednafen_wswan_libretro.so"
            | "mednafen_wswan_libretro.dylib"
            | "mednafen_wswan_libretro.dll"
            | "wswan"
            | "ws"
            | "wsc" => Some(CoreId::BeetleWswan),
            "genesis_plus_gx"
            | "genesis-plus-gx"
            | "genesis_plus_gx_libretro"
            | "genesis_plus_gx_libretro.so"
            | "genesis_plus_gx_libretro.dylib"
            | "genesis_plus_gx_libretro.dll"
            | "genplus"
            | "md"
            | "megadrive"
            | "genesis"
            | "sms"
            | "gg"
            | "gamegear"
            | "sg1000"
            | "segacd"
            | "mcd" => Some(CoreId::GenesisPlusGx),
            "picodrive"
            | "picodrive_libretro"
            | "picodrive_libretro.so"
            | "picodrive_libretro.dylib"
            | "picodrive_libretro.dll"
            | "32x"
            | "sega32x" => Some(CoreId::Picodrive),
            "stella2014"
            | "stella2014_libretro"
            | "stella2014_libretro.so"
            | "stella2014_libretro.dylib"
            | "stella2014_libretro.dll"
            | "stella"
            | "atari2600"
            | "a26"
            | "2600" => Some(CoreId::Stella2014),
            "mednafen_ngp"
            | "mednafen_ngp_libretro"
            | "mednafen_ngp_libretro.so"
            | "mednafen_ngp_libretro.dylib"
            | "mednafen_ngp_libretro.dll"
            | "beetle_ngp"
            | "beetle-ngp"
            | "neopop"
            | "ngp"
            | "ngpc" => Some(CoreId::MednafenNgp),
            "handy"
            | "handy_libretro"
            | "handy_libretro.so"
            | "handy_libretro.dylib"
            | "handy_libretro.dll"
            | "lynx" => Some(CoreId::Handy),
            "mednafen_vb"
            | "mednafen_vb_libretro"
            | "mednafen_vb_libretro.so"
            | "mednafen_vb_libretro.dylib"
            | "mednafen_vb_libretro.dll"
            | "beetle_vb"
            | "beetle-vb"
            | "vb"
            | "vboy"
            | "virtualboy" => Some(CoreId::MednafenVb),
            "gw"
            | "gw_libretro"
            | "gw_libretro.so"
            | "gw_libretro.dylib"
            | "gw_libretro.dll"
            | "gameandwatch"
            | "mgw" => Some(CoreId::Gw),
            "bluemsx"
            | "bluemsx_libretro"
            | "bluemsx_libretro.so"
            | "bluemsx_libretro.dylib"
            | "bluemsx_libretro.dll"
            | "msx"
            | "msx2"
            | "coleco" => Some(CoreId::Bluemsx),
            "fake08"
            | "fake-08"
            | "fake08_libretro"
            | "fake08_libretro.so"
            | "fake08_libretro.dylib"
            | "fake08_libretro.dll"
            | "pico8"
            | "pico-8"
            | "p8" => Some(CoreId::Fake08),
            _ => None,
        }
    }

    /// True if `path` has a `.p8.png` double extension (PICO-8 cartridge PNG).
    pub fn is_p8_png_path(path: &Path) -> bool {
        path.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".p8.png"))
    }

    /// True if `path` is an ambiguous `.cue` disc descriptor that requires `--core`.
    pub fn is_ambiguous_cue_path(path: &Path) -> bool {
        path.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cue"))
    }

    /// Infer core from a ROM path's extension (handles `.p8.png` double extension; returns `None`
    /// for ambiguous `.cue` so callers can prompt for `--core`).
    pub fn infer_from_path(path: &Path) -> Option<CoreId> {
        if Self::is_p8_png_path(path) {
            return Some(CoreId::Fake08);
        }
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Self::infer_from_ext(&ext)
    }

    pub fn infer_from_ext(ext: &str) -> Option<CoreId> {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "nes" | "fds" | "unf" | "unif" => Some(CoreId::Nestopia),
            "gb" | "gbc" => Some(CoreId::Gambatte),
            "gba" => Some(CoreId::Mgba),
            "sfc" | "smc" => Some(CoreId::Snes9x2010),
            "pce" | "ccd" => Some(CoreId::BeetlePceFast),
            "ws" | "wsc" => Some(CoreId::BeetleWswan),
            "md" | "gen" | "smd" | "bin" | "sms" | "gg" | "sg" | "chd" => {
                Some(CoreId::GenesisPlusGx)
            }
            "32x" => Some(CoreId::Picodrive),
            "a26" => Some(CoreId::Stella2014),
            "ngp" | "ngc" => Some(CoreId::MednafenNgp),
            "lnx" | "lyx" | "o" => Some(CoreId::Handy),
            "vb" | "vboy" => Some(CoreId::MednafenVb),
            "mgw" => Some(CoreId::Gw),
            "rom" | "mx1" | "mx2" | "dsk" | "cas" | "col" => Some(CoreId::Bluemsx),
            "p8" | "p8.png" => Some(CoreId::Fake08),
            _ => None,
        }
    }

    /// Whether this specific core accepts a ROM entry at `path` (including shared extensions
    /// like `.bin` for `stella2014` or `.md`/`.cue`/`.chd` for `picodrive` / `beetle_pce_fast`).
    pub fn supports_path(self, path: &Path) -> bool {
        if Self::is_p8_png_path(path) {
            return self == CoreId::Fake08;
        }
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            return false;
        };
        let ext = ext.to_ascii_lowercase();
        match self {
            CoreId::Nestopia => matches!(ext.as_str(), "nes" | "fds" | "unf" | "unif"),
            CoreId::Gambatte => matches!(ext.as_str(), "gb" | "gbc"),
            CoreId::Mgba => ext == "gba",
            CoreId::Snes9x2010 => matches!(ext.as_str(), "sfc" | "smc"),
            CoreId::BeetlePceFast => matches!(ext.as_str(), "pce" | "cue" | "ccd"),
            CoreId::BeetleWswan => matches!(ext.as_str(), "ws" | "wsc"),
            CoreId::GenesisPlusGx => matches!(
                ext.as_str(),
                "md" | "gen" | "smd" | "bin" | "sms" | "gg" | "sg" | "chd" | "cue"
            ),
            CoreId::Picodrive => matches!(
                ext.as_str(),
                "32x" | "md" | "gen" | "smd" | "bin" | "sms" | "chd" | "cue"
            ),
            CoreId::Stella2014 => matches!(ext.as_str(), "a26" | "bin"),
            CoreId::MednafenNgp => matches!(ext.as_str(), "ngp" | "ngc"),
            CoreId::Handy => matches!(ext.as_str(), "lnx" | "lyx" | "o"),
            CoreId::MednafenVb => matches!(ext.as_str(), "vb" | "vboy"),
            CoreId::Gw => ext == "mgw",
            CoreId::Bluemsx => matches!(ext.as_str(), "rom" | "mx1" | "mx2" | "dsk" | "cas" | "col"),
            CoreId::Fake08 => ext == "p8",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aliases_and_extensions() {
        assert_eq!(CoreId::parse_alias("nestopia"), Some(CoreId::Nestopia));
        assert_eq!(CoreId::parse_alias("nes"), Some(CoreId::Nestopia));
        assert_eq!(CoreId::parse_alias("gambatte_libretro.so"), Some(CoreId::Gambatte));
        assert_eq!(CoreId::parse_alias("gba"), Some(CoreId::Mgba));
        assert_eq!(CoreId::parse_alias("snes9x2010"), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::parse_alias("snes9x"), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::parse_alias("snes9x2010_libretro.so"), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::parse_alias("bsnes"), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::parse_alias("snes"), Some(CoreId::Snes9x2010));
        assert_eq!(
            CoreId::parse_alias("bsnes_mercury_performance"),
            Some(CoreId::Snes9x2010)
        );
        assert_eq!(
            CoreId::parse_alias("bsnes_mercury_performance_libretro.so"),
            Some(CoreId::Snes9x2010)
        );
        assert_eq!(CoreId::parse_alias("pce"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("pce_cd"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("mednafen_pce_fast_libretro.so"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("tg16"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("wswan"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("wsc"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("mednafen_wswan_libretro.dylib"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("genesis_plus_gx"), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::parse_alias("md"), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::parse_alias("picodrive"), Some(CoreId::Picodrive));
        assert_eq!(CoreId::parse_alias("32x"), Some(CoreId::Picodrive));
        assert_eq!(CoreId::parse_alias("stella2014"), Some(CoreId::Stella2014));
        assert_eq!(CoreId::parse_alias("atari2600"), Some(CoreId::Stella2014));
        assert_eq!(CoreId::parse_alias("mednafen_ngp"), Some(CoreId::MednafenNgp));
        assert_eq!(CoreId::parse_alias("beetle_ngp"), Some(CoreId::MednafenNgp));
        assert_eq!(CoreId::parse_alias("handy"), Some(CoreId::Handy));
        assert_eq!(CoreId::parse_alias("lynx"), Some(CoreId::Handy));
        assert_eq!(CoreId::parse_alias("mednafen_vb"), Some(CoreId::MednafenVb));
        assert_eq!(CoreId::parse_alias("virtualboy"), Some(CoreId::MednafenVb));
        assert_eq!(CoreId::parse_alias("gw"), Some(CoreId::Gw));
        assert_eq!(CoreId::parse_alias("bluemsx"), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::parse_alias("msx2"), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::parse_alias("fake08"), Some(CoreId::Fake08));
        assert_eq!(CoreId::parse_alias("pico-8"), Some(CoreId::Fake08));
        assert_eq!(CoreId::parse_alias("unknown_core"), None);
        assert_eq!(
            serde_json::from_str::<CoreId>("\"bsnes_mercury_performance\"").unwrap(),
            CoreId::Snes9x2010
        );
        assert_eq!(
            serde_json::to_string(&CoreId::Snes9x2010).unwrap(),
            "\"snes9x2010\""
        );

        assert_eq!(CoreId::infer_from_path(Path::new("mario.NES")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("zelda.fds")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("game.unif")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("tetris.gb")), Some(CoreId::Gambatte));
        assert_eq!(CoreId::infer_from_path(Path::new("pokemon.gbc")), Some(CoreId::Gambatte));
        assert_eq!(CoreId::infer_from_path(Path::new("minish.gba")), Some(CoreId::Mgba));
        assert_eq!(CoreId::infer_from_path(Path::new("chrono.sfc")), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::infer_from_path(Path::new("earthbound.SMC")), Some(CoreId::Snes9x2010));
        assert_eq!(CoreId::infer_from_path(Path::new("bonk.pce")), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::infer_from_path(Path::new("ys.ccd")), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::infer_from_path(Path::new("gunpey.ws")), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::infer_from_path(Path::new("ff1.wsc")), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::infer_from_path(Path::new("sonic.md")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("sonic.gen")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("sonic.smd")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("sonic.bin")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("alex.sms")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("gg.gg")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("sg.sg")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("segacd.chd")), Some(CoreId::GenesisPlusGx));
        assert_eq!(CoreId::infer_from_path(Path::new("chaotix.32x")), Some(CoreId::Picodrive));
        assert_eq!(CoreId::infer_from_path(Path::new("pitfall.a26")), Some(CoreId::Stella2014));
        assert_eq!(CoreId::infer_from_path(Path::new("slug.ngp")), Some(CoreId::MednafenNgp));
        assert_eq!(CoreId::infer_from_path(Path::new("slug.ngc")), Some(CoreId::MednafenNgp));
        assert_eq!(CoreId::infer_from_path(Path::new("chips.lnx")), Some(CoreId::Handy));
        assert_eq!(CoreId::infer_from_path(Path::new("demo.o")), Some(CoreId::Handy));
        assert_eq!(CoreId::infer_from_path(Path::new("wario.vb")), Some(CoreId::MednafenVb));
        assert_eq!(CoreId::infer_from_path(Path::new("wario.vboy")), Some(CoreId::MednafenVb));
        assert_eq!(CoreId::infer_from_path(Path::new("ball.mgw")), Some(CoreId::Gw));
        assert_eq!(CoreId::infer_from_path(Path::new("metal.rom")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("metal.mx1")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("metal.mx2")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("disk.dsk")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("tape.cas")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("dk.col")), Some(CoreId::Bluemsx));
        assert_eq!(CoreId::infer_from_path(Path::new("celeste.p8")), Some(CoreId::Fake08));
        assert_eq!(CoreId::infer_from_path(Path::new("celeste.p8.png")), Some(CoreId::Fake08));
        assert_eq!(CoreId::infer_from_path(Path::new("CELESTE.P8.PNG")), Some(CoreId::Fake08));
        assert_eq!(CoreId::infer_from_path(Path::new("cover.png")), None);
        assert_eq!(CoreId::infer_from_path(Path::new("disc.cue")), None);
        assert!(CoreId::is_ambiguous_cue_path(Path::new("disc.cue")));
        assert!(CoreId::BeetlePceFast.supports_path(Path::new("disc.cue")));
        assert!(CoreId::GenesisPlusGx.supports_path(Path::new("disc.cue")));
        assert!(CoreId::Stella2014.supports_path(Path::new("combat.bin")));
        assert_eq!(CoreId::infer_from_path(Path::new("readme.txt")), None);
    }

    #[test]
    fn hd2d_layer_support_flags_match_patched_cores() {
        for core in CoreId::ALL {
            let expected = matches!(
                core,
                CoreId::Nestopia
                    | CoreId::Gambatte
                    | CoreId::Mgba
                    | CoreId::Snes9x2010
                    | CoreId::BeetlePceFast
                    | CoreId::BeetleWswan
            );
            assert_eq!(core.supports_hd2d_layers(), expected, "{core:?}");
        }
    }

    #[test]
    fn cheat_platform_and_emu_support_match_core_info() {
        assert!(CoreId::Nestopia.supports_emu_cheats());
        assert!(CoreId::Gambatte.supports_emu_cheats());
        assert!(CoreId::Mgba.supports_emu_cheats());
        assert!(CoreId::Snes9x2010.supports_emu_cheats());
        assert!(CoreId::GenesisPlusGx.supports_emu_cheats());
        assert!(!CoreId::BeetlePceFast.supports_emu_cheats());
        assert!(!CoreId::Picodrive.supports_emu_cheats());
        assert!(!CoreId::Stella2014.supports_emu_cheats());
        assert!(!CoreId::Bluemsx.supports_emu_cheats());

        assert_eq!(CoreId::GenesisPlusGx.cheat_platform_id("sonic.md"), Some(CheatPlatform::Md));
        assert_eq!(CoreId::GenesisPlusGx.cheat_platform_id("alex.sms"), Some(CheatPlatform::Sms));
        assert_eq!(CoreId::GenesisPlusGx.cheat_platform_id("gg.gg"), Some(CheatPlatform::Gg));
        assert_eq!(CoreId::GenesisPlusGx.cheat_platform_id("lunar.chd"), Some(CheatPlatform::SegaCd));
        assert_eq!(CoreId::Picodrive.cheat_platform_id("chaotix.32x"), Some(CheatPlatform::Sega32x));
        assert_eq!(CoreId::Picodrive.cheat_platform_id("sonic.md"), Some(CheatPlatform::Md));
        assert_eq!(CoreId::Gw.cheat_platform_id("ball.mgw"), None);
        assert_eq!(CoreId::Fake08.cheat_platform_id("celeste.p8.png"), None);
    }
}
