//! ROM loading with transparent `.zip` extraction, disc-image path pass-through, and safe extension detection.

use crate::core_id::{CheatPlatform, CoreId};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Offline identity fingerprint computed from a loaded ROM for `cheats.ragdb` matching.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RomFingerprint {
    /// Header-stripped CRC32 (matches No-Intro DATs; `None` for unbuffered disc images).
    pub crc32: Option<u32>,
    /// Raw full-file CRC32 when different from `crc32` (e.g. headered NES/SNES/PCE/Lynx).
    pub raw_crc32: Option<u32>,
    /// Normalized hardware cartridge serials extracted from the ROM header (e.g. `BPEE`, `MK-1079`).
    pub serials: Vec<String>,
    /// Clean ASCII internal header title if present (used as secondary fuzzy hint for renamed ROMs).
    pub header_title: Option<String>,
    /// Display/file stem of the ROM.
    pub stem: String,
    /// Target platform bucket in `cheats.ragdb`.
    pub platform: Option<CheatPlatform>,
}

/// Maximum decompressed ROM size accepted into memory (64 MiB covers all cartridge ROMs;
/// large CD disc images `.cue`/`.chd`/`.ccd` are passed to `need_fullpath` cores by path).
pub const MAX_ROM_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct LoadedRom {
    /// Original file path on disk (or synthetic path on WASM).
    pub source_path: PathBuf,
    /// Display/save stem (e.g. `"超级马里奥1"`, `"celeste"`, or `"test"`).
    pub stem: String,
    /// Effective filename (the inner ROM filename if loaded from a `.zip`).
    pub filename: String,
    /// Raw ROM bytes ready for `retro_load_game` (empty for disc images passed by full path).
    pub data: Vec<u8>,
    /// Core inferred from the ROM extension, if recognized.
    pub inferred_core: Option<CoreId>,
    /// True when the ROM bytes were extracted from a `.zip` archive (must be staged on disk for `need_fullpath` cores).
    pub extracted_from_zip: bool,
}

impl LoadedRom {
    /// True when a GB/GBC cartridge header targets monochrome DMG hardware (CGB flag bit 7 clear at 0x143).
    pub fn is_dmg_gb_header(data: &[u8]) -> bool {
        data.get(0x143).copied().unwrap_or(0) & 0x80 == 0
    }

    pub fn is_dmg_gb(&self) -> bool {
        Self::is_dmg_gb_header(&self.data)
    }

    /// Compute header-stripped CRC32, hardware cartridge serial(s), and header title for
    /// instant offline matching against `cheats.ragdb`.
    pub fn fingerprint(&self, core: CoreId) -> RomFingerprint {
        let platform = core.cheat_platform_id(&self.filename);
        let data = &self.data;
        let (crc32, raw_crc32, stripped) = if data.is_empty() {
            (None, None, &[][..])
        } else {
            let stripped = strip_rom_header(core, data);
            let stripped_crc = crc32fast::hash(stripped);
            let raw_crc = if stripped.len() != data.len() {
                Some(crc32fast::hash(data))
            } else {
                None
            };
            (Some(stripped_crc), raw_crc, stripped)
        };

        let (serials, header_title) = extract_hardware_meta(core, data, stripped);
        RomFingerprint {
            crc32,
            raw_crc32,
            serials,
            header_title,
            stem: self.stem.clone(),
            platform,
        }
    }
}

fn strip_rom_header(core: CoreId, data: &[u8]) -> &[u8] {
    match core {
        CoreId::Nestopia => {
            if data.len() > 16 && (&data[0..4] == b"NES\x1a" || &data[0..4] == b"FDS\x1a") {
                &data[16..]
            } else {
                data
            }
        }
        CoreId::Snes9x2010 | CoreId::BeetlePceFast => {
            if data.len() > 512 && data.len() % 1024 == 512 {
                &data[512..]
            } else {
                data
            }
        }
        CoreId::Handy => {
            if data.len() > 64 && &data[0..4] == b"LYNX" {
                &data[64..]
            } else {
                data
            }
        }
        _ => data,
    }
}

fn clean_ascii_str(bytes: &[u8]) -> Option<String> {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b == 0 {
            break;
        }
        if (0x20..=0x7E).contains(&b) {
            out.push(b as char);
        } else {
            return None;
        }
    }
    let trimmed = out.trim();
    if trimmed.len() >= 3 {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn is_valid_4char_code(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 4 {
        return None;
    }
    if bytes.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && bytes.iter().any(|b| b.is_ascii_uppercase())
    {
        std::str::from_utf8(bytes).ok().map(ToString::to_string)
    } else {
        None
    }
}

fn push_unique(list: &mut Vec<String>, s: String) {
    if !s.is_empty() && !list.iter().any(|x| x == &s) {
        list.push(s);
    }
}

fn normalize_sega_serial(raw: &str) -> Vec<String> {
    let mut s: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if s.len() > 4
        && (s.starts_with("GM") || s.starts_with("AL"))
        && s.as_bytes()[2..].first().is_some_and(|b| matches!(b, b'-' | b'T' | b'M' | b'G') || b.is_ascii_digit())
    {
        s = s[2..].trim_start_matches('-').to_string();
    }
    let mut out = Vec::new();
    if s.len() >= 4 {
        out.push(s.clone());
        if let Some((base, rev)) = s.rsplit_once('-') {
            if rev.len() == 2 && rev.bytes().all(|b| b.is_ascii_digit()) && base.len() >= 4 {
                out.push(base.to_string());
            }
        }
    }
    out
}

fn snes_header_offset(rom: &[u8]) -> Option<usize> {
    let check_at = |off: usize| -> bool {
        if rom.len() < off + 0x20 {
            return false;
        }
        let comp = u16::from_le_bytes([rom[off + 0x1C], rom[off + 0x1D]]);
        let sum = u16::from_le_bytes([rom[off + 0x1E], rom[off + 0x1F]]);
        (comp ^ sum) == 0xFFFF
    };
    if check_at(0x7FC0) {
        Some(0x7FC0)
    } else if check_at(0xFFC0) {
        Some(0xFFC0)
    } else if rom.len() >= 0x7FE0 {
        Some(0x7FC0)
    } else {
        None
    }
}

fn extract_hardware_meta(core: CoreId, raw: &[u8], stripped: &[u8]) -> (Vec<String>, Option<String>) {
    let mut serials = Vec::new();
    let mut title = None;

    match core {
        CoreId::Mgba => {
            if raw.len() >= 0xC0 {
                if let Some(code) = is_valid_4char_code(&raw[0xAC..0xB0]) {
                    push_unique(&mut serials, code);
                }
                title = clean_ascii_str(&raw[0xA0..0xAC]);
            }
        }
        CoreId::Gambatte => {
            if raw.len() >= 0x150 {
                // Newer GBC/GB carts store a 4-byte manufacturer/game code at 0x13F..0x143.
                if (raw[0x143] & 0x80) != 0 {
                    if let Some(code) = is_valid_4char_code(&raw[0x13F..0x143]) {
                        push_unique(&mut serials, code);
                    }
                    title = clean_ascii_str(&raw[0x134..0x13F]);
                } else {
                    title = clean_ascii_str(&raw[0x134..0x143]);
                }
            }
        }
        CoreId::Snes9x2010 => {
            if let Some(off) = snes_header_offset(stripped) {
                title = clean_ascii_str(&stripped[off..off + 21]);
                // Extended header marker 0x33 at off+0x1A -> 4-char game code at off-0x0E..off-0x0A.
                if stripped.get(off + 0x1A).copied() == Some(0x33) && off >= 0x0E {
                    if let Some(code) = is_valid_4char_code(&stripped[off - 0x0E..off - 0x0A]) {
                        push_unique(&mut serials, code);
                    }
                }
            }
        }
        CoreId::GenesisPlusGx | CoreId::Picodrive => {
            if raw.len() >= 0x190 && (&raw[0x100..0x104] == b"SEGA" || &raw[0x101..0x105] == b"SEGA") {
                if let Ok(raw_ser) = std::str::from_utf8(&raw[0x180..0x18E]) {
                    for norm in normalize_sega_serial(raw_ser) {
                        push_unique(&mut serials, norm);
                    }
                }
                title = clean_ascii_str(&raw[0x150..0x180])
                    .or_else(|| clean_ascii_str(&raw[0x120..0x150]));
            }
        }
        CoreId::MednafenNgp => {
            if raw.len() >= 0x30 {
                let sw_id = u16::from_le_bytes([raw[0x20], raw[0x21]]);
                if sw_id != 0 {
                    push_unique(&mut serials, format!("{sw_id:04X}"));
                }
                title = clean_ascii_str(&raw[0x24..0x30]);
            }
        }
        CoreId::MednafenVb => {
            if raw.len() >= 0x220 {
                let foot = raw.len() - 0x220;
                title = clean_ascii_str(&raw[foot..foot + 20]);
                if let Some(code) = is_valid_4char_code(&raw[foot + 0x1B..foot + 0x1F]) {
                    push_unique(&mut serials, code);
                }
            }
        }
        CoreId::Handy if raw.len() >= 64 && &raw[0..4] == b"LYNX" => {
            title = clean_ascii_str(&raw[10..42]);
        }
        _ => {}
    }

    (serials, title)
}

/// True when `path` is an optical disc image / cue sheet that must be opened directly from disk
/// by `need_fullpath` cores (so sibling `.bin`/`.wav`/`.ogg` tracks and large `.chd` files work
/// without copying or loading hundreds of megabytes into RAM).
pub fn is_disc_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "cue" | "chd" | "ccd" | "iso" | "m3u"))
}

fn stem_for_path(path: &Path) -> String {
    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".p8.png") && name.len() > ".p8.png".len() {
            return name[..name.len() - ".p8.png".len()].to_string();
        }
    }
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("rom")
        .to_string()
}

/// Load a ROM from disk. Disc images (`.cue`, `.chd`, `.ccd`, `.iso`, `.m3u`) are kept as
/// zero-copy disk references for `need_fullpath` cores. `.zip` archives transparently extract
/// the first matching ROM entry (optionally filtered by `preferred_core`).
pub fn load_rom_file(path: &Path, preferred_core: Option<CoreId>) -> Result<LoadedRom, String> {
    if is_disc_image_path(path) {
        if !path.is_file() {
            return Err(format!("failed to read disc image {}: not a file", path.display()));
        }
        let stem = stem_for_path(path);
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("disc.cue")
            .to_string();
        return Ok(LoadedRom {
            source_path: path.to_path_buf(),
            stem,
            filename,
            data: Vec::new(),
            inferred_core: CoreId::infer_from_path(path),
            extracted_from_zip: false,
        });
    }
    let meta = fs::metadata(path)
        .map_err(|e| format!("failed to read ROM {}: {e}", path.display()))?;
    if meta.len() as usize > MAX_ROM_BYTES {
        return Err(format!(
            "ROM {} exceeds maximum size of {} MiB",
            path.display(),
            MAX_ROM_BYTES / (1024 * 1024)
        ));
    }
    let raw = fs::read(path).map_err(|e| format!("failed to read ROM {}: {e}", path.display()))?;
    load_rom_bytes(path, raw, preferred_core)
}

/// Load a ROM from raw bytes (used by both native disk loading and WASM `rom.bin`).
pub fn load_rom_bytes(
    source_path: &Path,
    raw: Vec<u8>,
    preferred_core: Option<CoreId>,
) -> Result<LoadedRom, String> {
    let stem = stem_for_path(source_path);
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
        extracted_from_zip: false,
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
        let entry_path = Path::new(&name);
        if let Some(pref) = preferred_core {
            if pref.supports_path(entry_path) {
                chosen = Some((i, name, pref));
                break;
            }
        }
        if let Some(core) = CoreId::infer_from_path(entry_path) {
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
            "ZIP archive {} contains no supported ROM",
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
        extracted_from_zip: true,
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
        assert!(loaded.extracted_from_zip);
        assert_eq!(&loaded.data[0..4], b"NES\x1a");
    }

    #[test]
    fn loads_zipped_new_2d_roms_and_preferred_bin() {
        for (inner, pref, expected) in [
            ("game.sfc", None, CoreId::Snes9x2010),
            ("game.pce", None, CoreId::BeetlePceFast),
            ("game.wsc", None, CoreId::BeetleWswan),
            ("sonic.md", None, CoreId::GenesisPlusGx),
            ("knuckles.32x", None, CoreId::Picodrive),
            ("pitfall.a26", None, CoreId::Stella2014),
            ("combat.bin", Some(CoreId::Stella2014), CoreId::Stella2014),
            ("slug.ngc", None, CoreId::MednafenNgp),
            ("chips.lnx", None, CoreId::Handy),
            ("wario.vb", None, CoreId::MednafenVb),
            ("ball.mgw", None, CoreId::Gw),
            ("metal.rom", None, CoreId::Bluemsx),
            ("celeste.p8.png", None, CoreId::Fake08),
        ] {
            let mut buf = Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut buf);
                let opts = zip::write::SimpleFileOptions::default();
                zw.start_file(inner, opts).unwrap();
                zw.write_all(&[0u8; 64]).unwrap();
                zw.finish().unwrap();
            }
            let loaded = load_rom_bytes(Path::new("pack.zip"), buf.into_inner(), pref).unwrap();
            assert_eq!(loaded.filename, inner);
            assert_eq!(loaded.inferred_core, Some(expected));
        }
    }

    #[test]
    fn strips_double_extension_stem_for_p8_png() {
        let loaded = load_rom_bytes(Path::new("/roms/celeste.p8.png"), vec![0u8; 32], None).unwrap();
        assert_eq!(loaded.stem, "celeste");
        assert_eq!(loaded.filename, "celeste.p8.png");
        assert_eq!(loaded.inferred_core, Some(CoreId::Fake08));
        assert!(!loaded.extracted_from_zip);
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

    #[test]
    fn computes_header_stripped_crc32_and_hardware_serials() {
        // iNES 16B header stripped for CRC32.
        let mut nes = vec![0u8; 16 + 32];
        nes[0..4].copy_from_slice(b"NES\x1a");
        nes[16..].fill(0xAB);
        let rom_nes = load_rom_bytes(Path::new("mario.nes"), nes.clone(), None).unwrap();
        let fp_nes = rom_nes.fingerprint(CoreId::Nestopia);
        assert_eq!(fp_nes.platform, Some(CheatPlatform::Nes));
        assert_eq!(fp_nes.crc32, Some(crc32fast::hash(&nes[16..])));
        assert_eq!(fp_nes.raw_crc32, Some(crc32fast::hash(&nes)));

        // GBA 4-byte Game Code (BPEE) + title.
        let mut gba = vec![0u8; 0x100];
        gba[0xA0..0xAC].copy_from_slice(b"POKEMON EMER");
        gba[0xAC..0xB0].copy_from_slice(b"BPEE");
        gba[0xB2] = 0x96;
        let rom_gba = load_rom_bytes(Path::new("emerald.gba"), gba.clone(), None).unwrap();
        let fp_gba = rom_gba.fingerprint(CoreId::Mgba);
        assert_eq!(fp_gba.platform, Some(CheatPlatform::Gba));
        assert_eq!(fp_gba.serials, vec!["BPEE"]);
        assert_eq!(fp_gba.header_title.as_deref(), Some("POKEMON EMER"));
        assert_eq!(fp_gba.crc32, Some(crc32fast::hash(&gba)));

        // SNES 512B copier header stripped + extended game code.
        let mut snes = vec![0u8; 512 + 0x8000];
        let base = 512 + 0x7FC0;
        snes[base..base + 21].copy_from_slice(b"SUPER MARIO WORLD    ");
        snes[base + 0x1A] = 0x33;
        snes[base - 0x0E..base - 0x0A].copy_from_slice(b"A83J");
        snes[base + 0x1C..base + 0x1E].copy_from_slice(&0x5555u16.to_le_bytes());
        snes[base + 0x1E..base + 0x20].copy_from_slice(&0xAAAAu16.to_le_bytes());
        let rom_snes = load_rom_bytes(Path::new("smw.smc"), snes.clone(), None).unwrap();
        let fp_snes = rom_snes.fingerprint(CoreId::Snes9x2010);
        assert_eq!(fp_snes.crc32, Some(crc32fast::hash(&snes[512..])));
        assert_eq!(fp_snes.serials, vec!["A83J"]);
        assert_eq!(fp_snes.header_title.as_deref(), Some("SUPER MARIO WORLD"));

        // Mega Drive serial normalization ("GM MK-1079 -00" -> ["MK-1079-00", "MK-1079"]).
        let mut md = vec![0u8; 0x200];
        md[0x100..0x104].copy_from_slice(b"SEGA");
        md[0x180..0x18E].copy_from_slice(b"GM MK-1079 -00");
        let rom_md = load_rom_bytes(Path::new("sonic.md"), md, None).unwrap();
        let fp_md = rom_md.fingerprint(CoreId::GenesisPlusGx);
        assert_eq!(fp_md.serials, vec!["MK-1079-00", "MK-1079"]);

        // Virtual Boy footer 4-byte code.
        let mut vb = vec![0u8; 0x400];
        let foot = vb.len() - 0x220;
        vb[foot..foot + 10].copy_from_slice(b"WARIO LAND");
        vb[foot + 0x1B..foot + 0x1F].copy_from_slice(b"VPBE");
        let rom_vb = load_rom_bytes(Path::new("wario.vb"), vb, None).unwrap();
        let fp_vb = rom_vb.fingerprint(CoreId::MednafenVb);
        assert_eq!(fp_vb.serials, vec!["VPBE"]);

        // NGP 16-bit LE software ID.
        let mut ngp = vec![0u8; 0x40];
        ngp[0x20..0x22].copy_from_slice(&0x0064u16.to_le_bytes());
        let rom_ngp = load_rom_bytes(Path::new("slug.ngc"), ngp, None).unwrap();
        let fp_ngp = rom_ngp.fingerprint(CoreId::MednafenNgp);
        assert_eq!(fp_ngp.serials, vec!["0064"]);
    }
}
