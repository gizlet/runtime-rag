//! Zero-dependency offline reader for RAG's `cheats.ragdb` (`RGCH` v1) binary database.
//!
//! Only the active platform's index + string pool is loaded into RAM (< 200 KiB), and individual
//! `.cht` payloads are fetched on demand via a single bounded `seek + read_exact`.

use crate::core_id::CheatPlatform;
use crate::rom::RomFingerprint;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const RGCH_MAGIC: &[u8; 4] = b"RGCH";
pub const RGCH_VERSION: u32 = 1;
const HEADER_SIZE: usize = 64;
const PLATFORM_DIR_ENTRY_SIZE: usize = 24;

#[derive(Clone, Copy, Debug)]
struct PlatformDir {
    pack_count: u32,
    index_offset: u64,
    index_len: usize,
    strings_offset: u64,
    strings_len: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheatMatchKind {
    ExactCrc32,
    ExactSerial(String),
}

impl CheatMatchKind {
    pub fn as_meta_tag(&self) -> String {
        match self {
            Self::ExactCrc32 => "crc32".to_string(),
            Self::ExactSerial(s) => format!("serial:{s}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct CheatPackRef {
    pub platform: CheatPlatform,
    pub title: String,
    pub region: String,
    pub cheat_count: u16,
    pub emu_count: u16,
    pub retro_count: u16,
    pub crc32s: Vec<u32>,
    pub serials: Vec<String>,
    pub cht_offset: u32,
    pub cht_len: u32,
    /// Lowercase normalized title cached for <1 ms local keyword search.
    title_lower: String,
    region_lower: String,
}

impl CheatPackRef {
    /// Number of cheats in this pack that can execute on a core with `(emu, ram)` capabilities.
    pub fn compatible_count(&self, emu_supported: bool, ram_supported: bool) -> u16 {
        let mut n = 0u16;
        if emu_supported {
            n = n.saturating_add(self.emu_count);
        }
        if ram_supported {
            n = n.saturating_add(self.retro_count);
        }
        n
    }
}

/// Handle to an opened read-only `cheats.ragdb` file (only holds the 64B header + platform directory).
#[derive(Clone, Debug)]
pub struct CheatsDb {
    path: PathBuf,
    total_packs: u32,
    data_offset: u64,
    data_len: u64,
    platforms: HashMap<CheatPlatform, PlatformDir>,
}

/// In-memory index for a single platform (e.g. GBA or SNES), < 200 KiB.
#[derive(Clone, Debug)]
pub struct PlatformCheatIndex {
    pub platform: CheatPlatform,
    pub packs: Vec<CheatPackRef>,
}

impl CheatsDb {
    /// Locate `cheats.ragdb` across explicit CLI path, env var, desktop bundle, and Gizlet OS rootfs.
    pub fn locate(explicit: Option<&Path>) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = explicit {
            candidates.push(p.to_path_buf());
        }
        if let Some(env_p) = std::env::var_os("RAG_CHEATS_DB") {
            if !env_p.is_empty() {
                candidates.push(PathBuf::from(env_p));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("data").join("cheats.ragdb"));
                candidates.push(dir.join("../share/rag/cheats.ragdb"));
            }
        }
        candidates.push(PathBuf::from("/usr/share/rag/cheats.ragdb"));
        candidates.push(PathBuf::from("data/cheats.ragdb"));
        candidates.push(PathBuf::from("build/desktop-cheats/cheats.ragdb"));

        candidates.into_iter().find(|p| p.is_file())
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path)
            .map_err(|e| format!("failed opening cheats db {}: {e}", path.display()))?;
        let file_len = file
            .metadata()
            .map_err(|e| format!("failed stating cheats db {}: {e}", path.display()))?
            .len();
        if file_len < HEADER_SIZE as u64 {
            return Err("cheats.ragdb truncated header".to_string());
        }

        let mut hdr = [0u8; HEADER_SIZE];
        file.read_exact(&mut hdr)
            .map_err(|e| format!("failed reading cheats db header: {e}"))?;
        if &hdr[0..4] != RGCH_MAGIC {
            return Err("invalid cheats.ragdb magic".to_string());
        }
        let version = read_u32(&hdr, 4);
        if version != RGCH_VERSION {
            return Err(format!("unsupported cheats.ragdb version {version}"));
        }
        let platform_count = read_u32(&hdr, 8) as usize;
        let total_packs = read_u32(&hdr, 12);
        let dir_offset = u64::from(read_u32(&hdr, 16));
        let data_offset = u64::from(read_u32(&hdr, 28));
        let data_len = u64::from(read_u32(&hdr, 32));

        let dir_bytes_len = platform_count
            .checked_mul(PLATFORM_DIR_ENTRY_SIZE)
            .ok_or_else(|| "cheats.ragdb directory overflow".to_string())?;
        if dir_offset.saturating_add(dir_bytes_len as u64) > file_len
            || data_offset.saturating_add(data_len) > file_len
        {
            return Err("cheats.ragdb directory/data out of file bounds".to_string());
        }

        file.seek(SeekFrom::Start(dir_offset))
            .map_err(|e| format!("failed seeking cheats db dir: {e}"))?;
        let mut dir_buf = vec![0u8; dir_bytes_len];
        file.read_exact(&mut dir_buf)
            .map_err(|e| format!("failed reading cheats db dir: {e}"))?;

        let mut platforms = HashMap::with_capacity(platform_count);
        let mut dpos = 0usize;
        while dpos + PLATFORM_DIR_ENTRY_SIZE <= dir_buf.len() {
            let chunk = &dir_buf[dpos..dpos + PLATFORM_DIR_ENTRY_SIZE];
            dpos += PLATFORM_DIR_ENTRY_SIZE;
            let pid_raw = chunk[0];
            let pack_count = read_u32(chunk, 4);
            let index_offset = u64::from(read_u32(chunk, 8));
            let index_len = read_u32(chunk, 12) as usize;
            let strings_offset = u64::from(read_u32(chunk, 16));
            let strings_len = read_u32(chunk, 20) as usize;
            if index_offset.saturating_add(index_len as u64) > file_len
                || strings_offset.saturating_add(strings_len as u64) > file_len
            {
                return Err("cheats.ragdb platform section out of bounds".to_string());
            }
            if let Some(pid) = CheatPlatform::from_u8(pid_raw) {
                platforms.insert(
                    pid,
                    PlatformDir {
                        pack_count,
                        index_offset,
                        index_len,
                        strings_offset,
                        strings_len,
                    },
                );
            }
        }

        Ok(Self {
            path: path.to_path_buf(),
            total_packs,
            data_offset,
            data_len,
            platforms,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn total_packs(&self) -> u32 {
        self.total_packs
    }

    pub fn has_platform(&self, platform: CheatPlatform) -> bool {
        self.platforms.contains_key(&platform)
    }

    /// Load only the requested platform's index + string pool into RAM.
    pub fn load_platform(&self, platform: CheatPlatform) -> Result<PlatformCheatIndex, String> {
        let Some(&dir) = self.platforms.get(&platform) else {
            return Ok(PlatformCheatIndex {
                platform,
                packs: Vec::new(),
            });
        };

        let mut file = File::open(&self.path)
            .map_err(|e| format!("failed opening cheats db {}: {e}", self.path.display()))?;
        let mut idx_buf = vec![0u8; dir.index_len];
        file.seek(SeekFrom::Start(dir.index_offset))
            .map_err(|e| format!("failed seeking platform index: {e}"))?;
        file.read_exact(&mut idx_buf)
            .map_err(|e| format!("failed reading platform index: {e}"))?;

        let mut str_buf = vec![0u8; dir.strings_len];
        file.seek(SeekFrom::Start(dir.strings_offset))
            .map_err(|e| format!("failed seeking platform strings: {e}"))?;
        file.read_exact(&mut str_buf)
            .map_err(|e| format!("failed reading platform strings: {e}"))?;

        let mut packs = Vec::with_capacity(dir.pack_count as usize);
        let mut pos = 0usize;
        for _ in 0..dir.pack_count {
            if pos + 28 > idx_buf.len() {
                return Err("cheats.ragdb truncated pack record".to_string());
            }
            let title_off = read_u32(&idx_buf, pos) as usize;
            let title_len = read_u16(&idx_buf, pos + 4) as usize;
            let reg_off = read_u32(&idx_buf, pos + 6) as usize;
            let reg_len = read_u16(&idx_buf, pos + 10) as usize;
            let cheat_count = read_u16(&idx_buf, pos + 12);
            let emu_count = read_u16(&idx_buf, pos + 14);
            let retro_count = read_u16(&idx_buf, pos + 16);
            let crc_count = idx_buf[pos + 18] as usize;
            let serial_count = idx_buf[pos + 19] as usize;
            let cht_offset = read_u32(&idx_buf, pos + 20);
            let cht_len = read_u32(&idx_buf, pos + 24);
            pos += 28;

            let var_bytes = crc_count * 4 + serial_count * 6;
            if pos + var_bytes > idx_buf.len() {
                return Err("cheats.ragdb truncated crc/serial array".to_string());
            }
            if u64::from(cht_offset).saturating_add(u64::from(cht_len)) > self.data_len {
                return Err("cheats.ragdb pack payload out of bounds".to_string());
            }

            let mut crc32s = Vec::with_capacity(crc_count);
            for _ in 0..crc_count {
                crc32s.push(read_u32(&idx_buf, pos));
                pos += 4;
            }
            let mut serials = Vec::with_capacity(serial_count);
            for _ in 0..serial_count {
                let soff = read_u32(&idx_buf, pos) as usize;
                let slen = read_u16(&idx_buf, pos + 4) as usize;
                pos += 6;
                if let Some(s) = slice_str(&str_buf, soff, slen) {
                    serials.push(s.to_string());
                }
            }

            let title = slice_str(&str_buf, title_off, title_len)
                .ok_or_else(|| "cheats.ragdb invalid title offset".to_string())?
                .to_string();
            let region = slice_str(&str_buf, reg_off, reg_len)
                .unwrap_or("")
                .to_string();
            let title_lower = title.to_ascii_lowercase();
            let region_lower = region.to_ascii_lowercase();

            packs.push(CheatPackRef {
                platform,
                title,
                region,
                cheat_count,
                emu_count,
                retro_count,
                crc32s,
                serials,
                cht_offset,
                cht_len,
                title_lower,
                region_lower,
            });
        }

        Ok(PlatformCheatIndex { platform, packs })
    }

    /// O(1) bounded `seek + read_exact` of a single pack's compact UTF-8 `.cht` text.
    pub fn read_pack_cht(&self, pack: &CheatPackRef) -> Result<String, String> {
        let end = u64::from(pack.cht_offset).saturating_add(u64::from(pack.cht_len));
        if end > self.data_len {
            return Err("cheat pack offset out of bounds".to_string());
        }
        let mut file = File::open(&self.path)
            .map_err(|e| format!("failed opening cheats db {}: {e}", self.path.display()))?;
        file.seek(SeekFrom::Start(self.data_offset + u64::from(pack.cht_offset)))
            .map_err(|e| format!("failed seeking cheat pack: {e}"))?;
        let mut buf = vec![0u8; pack.cht_len as usize];
        file.read_exact(&mut buf)
            .map_err(|e| format!("failed reading cheat pack: {e}"))?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }
}

impl PlatformCheatIndex {
    /// Exact offline auto-match (`CRC32` > `Hardware Serial`), preferring packs with the most
    /// cheats compatible with the active core when multiple device editions exist.
    pub fn auto_match(
        &self,
        fp: &RomFingerprint,
        emu_supported: bool,
        ram_supported: bool,
    ) -> Option<(usize, CheatMatchKind)> {
        let pick_best = |indices: Vec<usize>| -> Option<usize> {
            indices.into_iter().max_by_key(|&i| {
                let p = &self.packs[i];
                (p.compatible_count(emu_supported, ram_supported), p.cheat_count)
            })
        };

        // 1. Header-stripped CRC32 (then raw CRC32 fallback).
        for target_crc in [fp.crc32, fp.raw_crc32].into_iter().flatten() {
            let hits: Vec<usize> = self
                .packs
                .iter()
                .enumerate()
                .filter(|(_, p)| p.crc32s.binary_search(&target_crc).is_ok())
                .map(|(i, _)| i)
                .collect();
            if let Some(best) = pick_best(hits) {
                return Some((best, CheatMatchKind::ExactCrc32));
            }
        }

        // 2. Cartridge hardware serial (works even for fan-translated / patched ROMs!).
        for serial in &fp.serials {
            let hits: Vec<usize> = self
                .packs
                .iter()
                .enumerate()
                .filter(|(_, p)| p.serials.iter().any(|s| s == serial))
                .map(|(i, _)| i)
                .collect();
            if let Some(best) = pick_best(hits) {
                return Some((best, CheatMatchKind::ExactSerial(serial.clone())));
            }
        }

        None
    }

    /// Smart fuzzy title recommendations when CRC32 & Serial don't match (e.g. translated/hacked ROMs).
    pub fn recommend_for_title(
        &self,
        fp: &RomFingerprint,
        emu_supported: bool,
        ram_supported: bool,
        limit: usize,
    ) -> Vec<usize> {
        let mut tokens: Vec<String> = Vec::new();
        for src in [Some(fp.stem.as_str()), fp.header_title.as_deref()].into_iter().flatten() {
            for tok in tokenize_ascii(src) {
                if tok.len() >= 2 && !tokens.iter().any(|t| t == &tok) {
                    tokens.push(tok);
                }
            }
        }
        if tokens.is_empty() {
            return Vec::new();
        }

        let mut scored: Vec<(u32, u16, usize)> = Vec::new();
        for (idx, pack) in self.packs.iter().enumerate() {
            let mut score = 0u32;
            let mut matched_tokens = 0u32;
            for tok in &tokens {
                if pack.title_lower.contains(tok.as_str()) {
                    matched_tokens += 1;
                    score += (tok.len() as u32).min(12) * 10;
                    if pack.title_lower.starts_with(tok.as_str()) {
                        score += 25;
                    }
                }
            }
            if matched_tokens == 0 {
                continue;
            }
            // Prefer matching multiple words and packs compatible with this core.
            score += matched_tokens * 30;
            let compat = pack.compatible_count(emu_supported, ram_supported);
            if compat > 0 {
                score += 20;
            }
            scored.push((score, compat, idx));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.cmp(&b.2)));
        scored.into_iter().take(limit).map(|(_, _, idx)| idx).collect()
    }

    /// Filter the platform library by multi-token keyword query and optional region (`"usa"`, `"japan"`, `"europe"`).
    pub fn filter(
        &self,
        query: &str,
        region_filter: Option<&str>,
        emu_supported: bool,
        ram_supported: bool,
        limit: usize,
    ) -> Vec<usize> {
        let q_tokens: Vec<String> = query
            .split_whitespace()
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let region_lc = region_filter.map(|r| r.to_ascii_lowercase());

        let mut matches: Vec<(u8, u16, usize)> = Vec::new();
        for (idx, pack) in self.packs.iter().enumerate() {
            if let Some(ref reg) = region_lc {
                if !pack.region_lower.contains(reg.as_str()) {
                    continue;
                }
            }
            if !q_tokens.iter().all(|t| pack.title_lower.contains(t.as_str())) {
                continue;
            }
            let prefix_bonus = if let Some(first) = q_tokens.first() {
                u8::from(pack.title_lower.starts_with(first.as_str()))
            } else {
                0
            };
            let compat = pack.compatible_count(emu_supported, ram_supported);
            matches.push((prefix_bonus, compat, idx));
        }

        if !q_tokens.is_empty() {
            matches.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| (b.1 > 0).cmp(&(a.1 > 0)))
                    .then_with(|| a.2.cmp(&b.2))
            });
        }
        matches.into_iter().take(limit).map(|(_, _, idx)| idx).collect()
    }
}

fn tokenize_ascii(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn read_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([buf[off], buf[off + 1]])
}

fn read_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn slice_str(pool: &[u8], off: usize, len: usize) -> Option<&str> {
    let end = off.checked_add(len)?;
    std::str::from_utf8(pool.get(off..end)?).ok()
}

/// Descriptor for synthesizing an `RGCH` v1 cheat pack entry in unit/integration tests.
pub struct SyntheticCheatPack<'a> {
    pub platform: CheatPlatform,
    pub title: &'a str,
    pub region: &'a str,
    pub crc32s: &'a [u32],
    pub serials: &'a [&'a str],
    pub emu_count: u16,
    pub retro_count: u16,
    pub cht_text: &'a str,
}

/// Helper to build a synthetic `RGCH` v1 binary in memory/on disk (for unit & integration tests).
pub fn encode_rgch_v1(entries: &[SyntheticCheatPack<'_>]) -> Vec<u8> {
    use std::collections::BTreeMap;

    let mut by_plat: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
    for (i, item) in entries.iter().enumerate() {
        by_plat.entry(item.platform as u8).or_default().push(i);
    }

    let mut data_blob = Vec::new();
    let mut plat_blobs: Vec<(u8, u32, Vec<u8>, Vec<u8>)> = Vec::new();

    for (pid, idxs) in &by_plat {
        let mut idx_buf = Vec::new();
        let mut str_buf = Vec::new();
        let intern = |pool: &mut Vec<u8>, s: &str| -> (u32, u16) {
            let off = pool.len() as u32;
            pool.extend_from_slice(s.as_bytes());
            (off, s.len() as u16)
        };
        for &i in idxs {
            let p = &entries[i];
            let (toff, tlen) = intern(&mut str_buf, p.title);
            let (roff, rlen) = intern(&mut str_buf, p.region);
            let ser_refs: Vec<(u32, u16)> = p.serials.iter().map(|s| intern(&mut str_buf, s)).collect();
            let cht_off = data_blob.len() as u32;
            let cht_len = p.cht_text.len() as u32;
            data_blob.extend_from_slice(p.cht_text.as_bytes());

            let cheat_count = p.emu_count.saturating_add(p.retro_count);
            idx_buf.extend_from_slice(&toff.to_le_bytes());
            idx_buf.extend_from_slice(&tlen.to_le_bytes());
            idx_buf.extend_from_slice(&roff.to_le_bytes());
            idx_buf.extend_from_slice(&rlen.to_le_bytes());
            idx_buf.extend_from_slice(&cheat_count.to_le_bytes());
            idx_buf.extend_from_slice(&p.emu_count.to_le_bytes());
            idx_buf.extend_from_slice(&p.retro_count.to_le_bytes());
            idx_buf.push(p.crc32s.len() as u8);
            idx_buf.push(ser_refs.len() as u8);
            idx_buf.extend_from_slice(&cht_off.to_le_bytes());
            idx_buf.extend_from_slice(&cht_len.to_le_bytes());
            let mut sorted_crcs = p.crc32s.to_vec();
            sorted_crcs.sort_unstable();
            for c in sorted_crcs {
                idx_buf.extend_from_slice(&c.to_le_bytes());
            }
            for (soff, slen) in ser_refs {
                idx_buf.extend_from_slice(&soff.to_le_bytes());
                idx_buf.extend_from_slice(&slen.to_le_bytes());
            }
        }
        plat_blobs.push((*pid, idxs.len() as u32, idx_buf, str_buf));
    }

    let dir_off = HEADER_SIZE as u32;
    let mut cursor = dir_off + (plat_blobs.len() * PLATFORM_DIR_ENTRY_SIZE) as u32;
    let mut dir_bytes = Vec::new();
    let mut meta_bytes = Vec::new();
    for (pid, count, idx_buf, str_buf) in plat_blobs {
        let idx_off = cursor;
        let idx_len = idx_buf.len() as u32;
        cursor += idx_len;
        let str_off = cursor;
        let str_len = str_buf.len() as u32;
        cursor += str_len;
        dir_bytes.push(pid);
        dir_bytes.extend_from_slice(&[0u8; 3]);
        dir_bytes.extend_from_slice(&count.to_le_bytes());
        dir_bytes.extend_from_slice(&idx_off.to_le_bytes());
        dir_bytes.extend_from_slice(&idx_len.to_le_bytes());
        dir_bytes.extend_from_slice(&str_off.to_le_bytes());
        dir_bytes.extend_from_slice(&str_len.to_le_bytes());
        meta_bytes.extend_from_slice(&idx_buf);
        meta_bytes.extend_from_slice(&str_buf);
    }

    let data_off = cursor;
    let data_len = data_blob.len() as u32;
    let mut out = Vec::with_capacity(data_off as usize + data_blob.len());
    out.extend_from_slice(RGCH_MAGIC);
    out.extend_from_slice(&RGCH_VERSION.to_le_bytes());
    out.extend_from_slice(&(by_plat.len() as u32).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&dir_off.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&data_off.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.resize(HEADER_SIZE, 0);
    out.extend_from_slice(&dir_bytes);
    out.extend_from_slice(&meta_bytes);
    out.extend_from_slice(&data_blob);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_rgch_matches_crc_serial_and_fuzzy_title() {
        let bytes = encode_rgch_v1(&[
            SyntheticCheatPack {
                platform: CheatPlatform::Gba,
                title: "Pokemon - Emerald Version (USA, Europe)",
                region: "USA, Europe",
                crc32s: &[0x1F1C_08FB],
                serials: &["BPEE"],
                emu_count: 2,
                retro_count: 0,
                cht_text: "cheats = 2\ncheat0_desc = \"Money\"\ncheat0_code = \"820257BC 423F\"\ncheat1_desc = \"Walk\"\ncheat1_code = \"7881A409 E2026E0C\"\n",
            },
            SyntheticCheatPack {
                platform: CheatPlatform::Gba,
                title: "Pokemon - Ruby Version (Japan)",
                region: "Japan",
                crc32s: &[0xDEAD_BEEF],
                serials: &["AXVJ"],
                emu_count: 1,
                retro_count: 1,
                cht_text: "cheats = 2\ncheat0_desc = \"HP\"\ncheat0_code = \"AAAA\"\ncheat1_desc = \"RAM\"\ncheat1_handler = 1\ncheat1_address = 16\ncheat1_value = 99\n",
            },
            SyntheticCheatPack {
                platform: CheatPlatform::Atari2600,
                title: "Action Man (Europe)",
                region: "Europe",
                crc32s: &[0x1234_5678],
                serials: &[],
                emu_count: 0,
                retro_count: 1,
                cht_text: "cheats = 1\ncheat0_desc = \"Lives\"\ncheat0_handler = 1\ncheat0_address = 142\ncheat0_value = 9\n",
            },
        ]);

        let tmp = std::env::temp_dir().join(format!("rag-rgch-test-{}.ragdb", std::process::id()));
        std::fs::write(&tmp, &bytes).unwrap();
        let db = CheatsDb::open(&tmp).unwrap();
        assert_eq!(db.total_packs(), 3);
        assert!(db.has_platform(CheatPlatform::Gba));
        assert!(db.has_platform(CheatPlatform::Atari2600));
        assert!(!db.has_platform(CheatPlatform::Nes));

        let gba_idx = db.load_platform(CheatPlatform::Gba).unwrap();
        assert_eq!(gba_idx.packs.len(), 2);

        // 1. Exact CRC match
        let fp_crc = RomFingerprint {
            crc32: Some(0x1F1C_08FB),
            platform: Some(CheatPlatform::Gba),
            ..Default::default()
        };
        let (idx, kind) = gba_idx.auto_match(&fp_crc, true, true).unwrap();
        assert_eq!(idx, 0);
        assert_eq!(kind, CheatMatchKind::ExactCrc32);
        let cht = db.read_pack_cht(&gba_idx.packs[idx]).unwrap();
        assert!(cht.contains("820257BC 423F"));

        // 2. Serial match (even when CRC32 changed by fan translation)
        let fp_ser = RomFingerprint {
            crc32: Some(0x9999_9999),
            serials: vec!["BPEE".to_string()],
            platform: Some(CheatPlatform::Gba),
            ..Default::default()
        };
        let (idx2, kind2) = gba_idx.auto_match(&fp_ser, true, true).unwrap();
        assert_eq!(idx2, 0);
        assert_eq!(kind2, CheatMatchKind::ExactSerial("BPEE".to_string()));

        // 3. Fuzzy title recommendation + region filter
        let fp_fuzzy = RomFingerprint {
            stem: "Pokemon Emerald Hack".to_string(),
            platform: Some(CheatPlatform::Gba),
            ..Default::default()
        };
        let recs = gba_idx.recommend_for_title(&fp_fuzzy, true, true, 3);
        assert_eq!(recs[0], 0);

        let jp = gba_idx.filter("pokemon", Some("Japan"), true, true, 10);
        assert_eq!(jp, vec![1]);

        let _ = std::fs::remove_file(&tmp);
    }
}
