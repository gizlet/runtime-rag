//! ROM loading with transparent `.zip` extraction and safe extension detection.

use crate::core_id::CoreId;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Maximum decompressed ROM size accepted into memory (64 MiB covers all NES/GB/GBC/GBA/SNES/PCE/WS ROMs).
pub const MAX_ROM_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct LoadedRom {
    /// Original file path on disk (or synthetic path on WASM).
    pub source_path: PathBuf,
    /// Display/save stem (e.g. `"超级马里奥1"` or `"test"`).
    pub stem: String,
    /// Effective filename (the inner ROM filename if loaded from a `.zip`).
    pub filename: String,
    /// Raw ROM bytes ready for `retro_load_game`.
    pub data: Vec<u8>,
    /// Core inferred from the ROM extension, if recognized.
    pub inferred_core: Option<CoreId>,
}

impl LoadedRom {
    /// True when a GB/GBC cartridge header targets monochrome DMG hardware (CGB flag bit 7 clear at 0x143).
    pub fn is_dmg_gb_header(data: &[u8]) -> bool {
        data.get(0x143).copied().unwrap_or(0) & 0x80 == 0
    }

    pub fn is_dmg_gb(&self) -> bool {
        Self::is_dmg_gb_header(&self.data)
    }
}

/// Load a ROM from disk. If the file is a `.zip` archive, extracts the first
/// supported ROM entry (`.nes`, `.fds`, `.unf`, `.unif`, `.gb`, `.gbc`, `.gba`,
/// `.sfc`, `.smc`, `.pce`, `.ws`, `.wsc`), optionally filtered by `preferred_core`.
pub fn load_rom_file(path: &Path, preferred_core: Option<CoreId>) -> Result<LoadedRom, String> {
    let raw = fs::read(path).map_err(|e| format!("failed to read ROM {}: {e}", path.display()))?;
    load_rom_bytes(path, raw, preferred_core)
}

/// Load a ROM from raw bytes (used by both native disk loading and WASM `rom.bin`).
pub fn load_rom_bytes(
    source_path: &Path,
    raw: Vec<u8>,
    preferred_core: Option<CoreId>,
) -> Result<LoadedRom, String> {
    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("rom")
        .to_string();
    let filename = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("rom.bin")
        .to_string();

    let is_zip = raw.len() >= 4 && &raw[0..4] == b"PK\x03\x04";
    if is_zip {
        return extract_zip_rom(source_path, &stem, &raw, preferred_core);
    }

    if raw.len() > MAX_ROM_BYTES {
        return Err(format!("ROM exceeds maximum size of {} MiB", MAX_ROM_BYTES / (1024 * 1024)));
    }

    let inferred_core = CoreId::infer_from_path(source_path).or_else(|| sniff_core_magic(&raw));
    Ok(LoadedRom {
        source_path: source_path.to_path_buf(),
        stem,
        filename,
        data: raw,
        inferred_core,
    })
}

fn extract_zip_rom(
    source_path: &Path,
    outer_stem: &str,
    raw: &[u8],
    preferred_core: Option<CoreId>,
) -> Result<LoadedRom, String> {
    let cursor = Cursor::new(raw);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("failed to open ZIP archive {}: {e}", source_path.display()))?;

    let mut chosen: Option<(usize, String, CoreId)> = None;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("failed to inspect ZIP entry #{i}: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if let Some(core) = CoreId::infer_from_path(Path::new(&name)) {
            if preferred_core.is_none() || preferred_core == Some(core) {
                chosen = Some((i, name, core));
                break;
            }
            if chosen.is_none() {
                chosen = Some((i, name, core));
            }
        }
    }

    let (idx, inner_name, core) = chosen.ok_or_else(|| {
        format!(
            "ZIP archive {} contains no supported ROM (.nes/.fds/.unf/.gb/.gbc/.gba/.sfc/.smc/.pce/.ws/.wsc)",
            source_path.display()
        )
    })?;

    let entry = archive
        .by_index(idx)
        .map_err(|e| format!("failed to read ZIP entry {inner_name}: {e}"))?;
    if entry.size() as usize > MAX_ROM_BYTES {
        return Err(format!(
            "ROM {inner_name} inside {} exceeds {} MiB limit",
            source_path.display(),
            MAX_ROM_BYTES / (1024 * 1024)
        ));
    }

    let mut data = Vec::with_capacity((entry.size() as usize).min(MAX_ROM_BYTES));
    entry
        .take((MAX_ROM_BYTES + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|e| format!("failed to decompress {inner_name}: {e}"))?;
    if data.len() > MAX_ROM_BYTES {
        return Err(format!("decompressed ROM {inner_name} exceeds limit"));
    }

    let base_name = Path::new(&inner_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&inner_name)
        .to_string();

    Ok(LoadedRom {
        source_path: source_path.to_path_buf(),
        stem: outer_stem.to_string(),
        filename: base_name,
        data,
        inferred_core: Some(core),
    })
}

/// Fallback magic-header sniffer for extensionless blobs (e.g. WASM `rom.bin`).
pub fn sniff_core_magic(data: &[u8]) -> Option<CoreId> {
    if data.len() >= 16 && (&data[0..4] == b"NES\x1a" || &data[0..4] == b"FDS\x1a" || &data[0..4] == b"UNIF") {
        return Some(CoreId::Nestopia);
    }
    // GBA fixed header value 0x96 at offset 0xB2 with valid header complement checksum at 0xBD.
    if data.len() >= 0xC0 && data[0xB2] == 0x96 {
        let mut sum: u8 = 0;
        for &b in &data[0xA0..0xBD] {
            sum = sum.wrapping_sub(b);
        }
        sum = sum.wrapping_sub(0x19);
        if sum == data[0xBD] {
            return Some(CoreId::Mgba);
        }
    }
    // GB / GBC header complement checksum at 0x14D over bytes 0x134..0x14D.
    if data.len() >= 0x150 {
        let mut check: u8 = 0;
        for &b in &data[0x134..0x14D] {
            check = check.wrapping_sub(b).wrapping_sub(1);
        }
        if check == data[0x14D] {
            return Some(CoreId::Gambatte);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sniffs_nes_gb_gba_headers() {
        let mut nes = vec![0u8; 32];
        nes[0..4].copy_from_slice(b"NES\x1a");
        assert_eq!(sniff_core_magic(&nes), Some(CoreId::Nestopia));

        let mut gba = vec![0u8; 0x100];
        gba[0xB2] = 0x96;
        let mut sum: u8 = 0;
        for &b in &gba[0xA0..0xBD] {
            sum = sum.wrapping_sub(b);
        }
        gba[0xBD] = sum.wrapping_sub(0x19);
        assert_eq!(sniff_core_magic(&gba), Some(CoreId::Mgba));

        let mut gb = vec![0u8; 0x200];
        gb[0x134..0x138].copy_from_slice(b"TEST");
        let mut check: u8 = 0;
        for &b in &gb[0x134..0x14D] {
            check = check.wrapping_sub(b).wrapping_sub(1);
        }
        gb[0x14D] = check;
        assert_eq!(sniff_core_magic(&gb), Some(CoreId::Gambatte));
    }

    #[test]
    fn loads_zipped_rom() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("mario.nes", opts).unwrap();
            zw.write_all(b"NES\x1a\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00").unwrap();
            zw.finish().unwrap();
        }
        let loaded = load_rom_bytes(Path::new("Super Mario.zip"), buf.into_inner(), None).unwrap();
        assert_eq!(loaded.stem, "Super Mario");
        assert_eq!(loaded.filename, "mario.nes");
        assert_eq!(loaded.inferred_core, Some(CoreId::Nestopia));
        assert_eq!(&loaded.data[0..4], b"NES\x1a");
    }

    #[test]
    fn loads_zipped_snes_pce_wswan_roms() {
        for (inner, expected) in [
            ("game.sfc", CoreId::BsnesMercuryPerformance),
            ("game.pce", CoreId::BeetlePceFast),
            ("game.wsc", CoreId::BeetleWswan),
        ] {
            let mut buf = Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut buf);
                let opts = zip::write::SimpleFileOptions::default();
                zw.start_file(inner, opts).unwrap();
                zw.write_all(&[0u8; 64]).unwrap();
                zw.finish().unwrap();
            }
            let loaded = load_rom_bytes(Path::new("pack.zip"), buf.into_inner(), None).unwrap();
            assert_eq!(loaded.filename, inner);
            assert_eq!(loaded.inferred_core, Some(expected));
        }
    }

    #[test]
    fn distinguishes_dmg_and_gbc_headers() {
        let mut dmg = vec![0u8; 0x150];
        dmg[0x143] = 0x00;
        assert!(LoadedRom::is_dmg_gb_header(&dmg));

        let mut gbc_dual = vec![0u8; 0x150];
        gbc_dual[0x143] = 0x80;
        assert!(!LoadedRom::is_dmg_gb_header(&gbc_dual));

        let mut gbc_only = vec![0u8; 0x150];
        gbc_only[0x143] = 0xC0;
        assert!(!LoadedRom::is_dmg_gb_header(&gbc_only));
    }
}
