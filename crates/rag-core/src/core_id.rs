//! Core identifier, CLI alias resolution, and ROM extension inference.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CoreId {
    #[serde(rename = "nestopia")]
    Nestopia,
    #[serde(rename = "gambatte")]
    Gambatte,
    #[serde(rename = "mgba")]
    Mgba,
    #[serde(rename = "bsnes_mercury_performance")]
    BsnesMercuryPerformance,
    #[serde(rename = "beetle_pce_fast")]
    BeetlePceFast,
    #[serde(rename = "beetle_wswan")]
    BeetleWswan,
}

impl CoreId {
    pub const ALL: [CoreId; 6] = [
        CoreId::Nestopia,
        CoreId::Gambatte,
        CoreId::Mgba,
        CoreId::BsnesMercuryPerformance,
        CoreId::BeetlePceFast,
        CoreId::BeetleWswan,
    ];

    /// Canonical short name matching Gizlet / RetroArch conventions.
    pub fn canonical_name(self) -> &'static str {
        match self {
            CoreId::Nestopia => "nestopia",
            CoreId::Gambatte => "gambatte",
            CoreId::Mgba => "mgba",
            CoreId::BsnesMercuryPerformance => "bsnes_mercury_performance",
            CoreId::BeetlePceFast => "beetle_pce_fast",
            CoreId::BeetleWswan => "beetle_wswan",
        }
    }

    /// System label for UI and metadata.
    pub fn system_label(self) -> &'static str {
        match self {
            CoreId::Nestopia => "NES / FC",
            CoreId::Gambatte => "GB / GBC",
            CoreId::Mgba => "GBA",
            CoreId::BsnesMercuryPerformance => "SNES / SFC",
            CoreId::BeetlePceFast => "PCE / TG-16",
            CoreId::BeetleWswan => "WS / WSC",
        }
    }

    /// Native display aspect ratio (width / height).
    pub fn default_aspect(self) -> f32 {
        match self {
            CoreId::Nestopia => 4.0 / 3.0,
            CoreId::Gambatte => 160.0 / 144.0,
            CoreId::Mgba => 240.0 / 160.0,
            CoreId::BsnesMercuryPerformance => 4.0 / 3.0,
            CoreId::BeetlePceFast => 4.0 / 3.0,
            CoreId::BeetleWswan => 224.0 / 144.0,
        }
    }

    /// Native shared library filename stem (`<name>_libretro`).
    pub fn lib_stem(self) -> &'static str {
        match self {
            CoreId::Nestopia => "nestopia_libretro",
            CoreId::Gambatte => "gambatte_libretro",
            CoreId::Mgba => "mgba_libretro",
            CoreId::BsnesMercuryPerformance => "bsnes_mercury_performance_libretro",
            CoreId::BeetlePceFast => "mednafen_pce_fast_libretro",
            CoreId::BeetleWswan => "mednafen_wswan_libretro",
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
            "bsnes_mercury_performance"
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
            | "smc" => Some(CoreId::BsnesMercuryPerformance),
            "beetle_pce_fast"
            | "beetle-pce-fast"
            | "mednafen_pce_fast"
            | "mednafen_pce_fast_libretro"
            | "mednafen_pce_fast_libretro.so"
            | "mednafen_pce_fast_libretro.dylib"
            | "mednafen_pce_fast_libretro.dll"
            | "pce"
            | "pce_fast"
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
            _ => None,
        }
    }

    /// Infer core from a ROM path's extension (`.nes/.fds/.unf/.unif`, `.gb/.gbc`, `.gba`, `.sfc/.smc`, `.pce`, `.ws/.wsc`).
    pub fn infer_from_path(path: &Path) -> Option<CoreId> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Self::infer_from_ext(&ext)
    }

    pub fn infer_from_ext(ext: &str) -> Option<CoreId> {
        match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
            "nes" | "fds" | "unf" | "unif" => Some(CoreId::Nestopia),
            "gb" | "gbc" => Some(CoreId::Gambatte),
            "gba" => Some(CoreId::Mgba),
            "sfc" | "smc" => Some(CoreId::BsnesMercuryPerformance),
            "pce" => Some(CoreId::BeetlePceFast),
            "ws" | "wsc" => Some(CoreId::BeetleWswan),
            _ => None,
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
        assert_eq!(CoreId::parse_alias("bsnes"), Some(CoreId::BsnesMercuryPerformance));
        assert_eq!(CoreId::parse_alias("snes"), Some(CoreId::BsnesMercuryPerformance));
        assert_eq!(
            CoreId::parse_alias("bsnes_mercury_performance_libretro.so"),
            Some(CoreId::BsnesMercuryPerformance)
        );
        assert_eq!(CoreId::parse_alias("pce"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("mednafen_pce_fast_libretro.so"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("tg16"), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::parse_alias("wswan"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("wsc"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("mednafen_wswan_libretro.dylib"), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::parse_alias("snes9x"), None);

        assert_eq!(CoreId::infer_from_path(Path::new("mario.NES")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("zelda.fds")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("game.unif")), Some(CoreId::Nestopia));
        assert_eq!(CoreId::infer_from_path(Path::new("tetris.gb")), Some(CoreId::Gambatte));
        assert_eq!(CoreId::infer_from_path(Path::new("pokemon.gbc")), Some(CoreId::Gambatte));
        assert_eq!(CoreId::infer_from_path(Path::new("minish.gba")), Some(CoreId::Mgba));
        assert_eq!(CoreId::infer_from_path(Path::new("chrono.sfc")), Some(CoreId::BsnesMercuryPerformance));
        assert_eq!(CoreId::infer_from_path(Path::new("earthbound.SMC")), Some(CoreId::BsnesMercuryPerformance));
        assert_eq!(CoreId::infer_from_path(Path::new("bonk.pce")), Some(CoreId::BeetlePceFast));
        assert_eq!(CoreId::infer_from_path(Path::new("gunpey.ws")), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::infer_from_path(Path::new("ff1.wsc")), Some(CoreId::BeetleWswan));
        assert_eq!(CoreId::infer_from_path(Path::new("readme.txt")), None);
    }
}
