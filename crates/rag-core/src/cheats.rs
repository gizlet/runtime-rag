//! RetroArch-compatible `.cht` parser, writer, and dual-engine state (`handler=0` emulator
//! cheats via `retro_cheat_set` + `handler=1` frontend RAM patching via `SYSTEM_RAM`/`MEMORY_MAPS`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// RetroArch `cheat_handler_type`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheatHandler {
    /// Forwarded to the libretro core via `retro_cheat_set` (`handler = 0`).
    #[default]
    Emulator = 0,
    /// Applied every frame directly against emulated system RAM (`handler = 1`).
    Retro = 1,
}

/// RetroArch `enum cheat_type` (`0..=7`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheatOp {
    Disabled = 0,
    #[default]
    SetToValue = 1,
    IncreaseValue = 2,
    DecreaseValue = 3,
    RunNextIfEq = 4,
    RunNextIfNeq = 5,
    RunNextIfLt = 6,
    RunNextIfGt = 7,
}

impl CheatOp {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Disabled,
            1 => Self::SetToValue,
            2 => Self::IncreaseValue,
            3 => Self::DecreaseValue,
            4 => Self::RunNextIfEq,
            5 => Self::RunNextIfNeq,
            6 => Self::RunNextIfLt,
            7 => Self::RunNextIfGt,
            _ => Self::SetToValue,
        }
    }
}

/// Origin metadata stored in `# gizlet-cheat-*` comments (ignored by RetroArch).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CheatSourceMeta {
    #[default]
    None,
    Builtin {
        platform: String,
        pack_title: String,
        match_kind: String,
    },
    Bundled,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheatEntry {
    pub desc: String,
    pub code: String,
    pub enabled: bool,
    pub handler: CheatHandler,
    /// RetroArch `memory_search_size`: `0=1b, 1=2b, 2=4b, 3=8b, 4=16b, 5=32b`.
    pub memory_search_size: u8,
    pub cheat_type: CheatOp,
    pub address: u32,
    /// Bitmask for sub-byte sizes (`memory_search_size < 3`), matching RetroArch `address_bit_position`.
    pub address_bit_position: u8,
    pub value: u32,
    pub big_endian: bool,
    pub repeat_count: u32,
    pub repeat_add_to_address: u32,
    pub repeat_add_to_value: i32,
    /// True when manually added by the player (editable & deletable in the UI).
    pub custom: bool,
}

impl CheatEntry {
    pub fn new_emulator(desc: impl Into<String>, code: impl Into<String>, enabled: bool) -> Self {
        Self {
            desc: desc.into(),
            code: code.into(),
            enabled,
            handler: CheatHandler::Emulator,
            memory_search_size: 3,
            cheat_type: CheatOp::SetToValue,
            address: 0,
            address_bit_position: 0,
            value: 0,
            big_endian: false,
            repeat_count: 1,
            repeat_add_to_address: 1,
            repeat_add_to_value: 0,
            custom: false,
        }
    }

    pub fn new_retro(
        desc: impl Into<String>,
        address: u32,
        value: u32,
        memory_search_size: u8,
        enabled: bool,
    ) -> Self {
        Self {
            desc: desc.into(),
            code: String::new(),
            enabled,
            handler: CheatHandler::Retro,
            memory_search_size: memory_search_size.min(5),
            cheat_type: CheatOp::SetToValue,
            address,
            address_bit_position: 0,
            value,
            big_endian: false,
            repeat_count: 1,
            repeat_add_to_address: 1,
            repeat_add_to_value: 0,
            custom: false,
        }
    }

    /// Whether this entry can execute on the active core.
    pub fn is_supported(&self, emu_supported: bool, ram_supported: bool) -> bool {
        match self.handler {
            CheatHandler::Emulator => emu_supported && !self.code.is_empty(),
            CheatHandler::Retro => ram_supported,
        }
    }

    /// Human-readable representation of the cheat code / RAM rule for the detail inspector.
    pub fn display_code(&self) -> String {
        match self.handler {
            CheatHandler::Emulator => self.code.replace('+', "\n"),
            CheatHandler::Retro => {
                let bits = match self.memory_search_size {
                    0 => "1-bit",
                    1 => "2-bit",
                    2 => "4-bit",
                    3 => "8-bit",
                    4 => "16-bit",
                    5 => "32-bit",
                    _ => "8-bit",
                };
                let op = match self.cheat_type {
                    CheatOp::Disabled => "NOP",
                    CheatOp::SetToValue => "=",
                    CheatOp::IncreaseValue => "+=",
                    CheatOp::DecreaseValue => "-=",
                    CheatOp::RunNextIfEq => "IF ==",
                    CheatOp::RunNextIfNeq => "IF !=",
                    CheatOp::RunNextIfLt => "IF >",
                    CheatOp::RunNextIfGt => "IF <",
                };
                let mut s = format!("RAM 0x{:06X} {} {} ({})", self.address, op, self.value, bits);
                if self.repeat_count > 1 {
                    s.push_str(&format!(" ×{}", self.repeat_count));
                }
                if self.big_endian {
                    s.push_str(" BE");
                }
                s
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheatSet {
    pub entries: Vec<CheatEntry>,
    pub source: CheatSourceMeta,
}

#[derive(Default)]
struct RawEntry {
    desc: Option<String>,
    code: Option<String>,
    enable: Option<bool>,
    handler: Option<u32>,
    memory_search_size: Option<u8>,
    cheat_type: Option<u32>,
    address: Option<u32>,
    address_bit_position: Option<u8>,
    value: Option<u32>,
    big_endian: Option<bool>,
    repeat_count: Option<u32>,
    repeat_add_to_address: Option<u32>,
    repeat_add_to_value: Option<i32>,
}

impl CheatSet {
    /// Parse a RetroArch `.cht` file, supporting both `handler=0` (Emulator) and `handler=1` (RAM).
    pub fn parse(text: &str) -> Self {
        let mut raw_entries: BTreeMap<usize, RawEntry> = BTreeMap::new();
        let mut source = CheatSourceMeta::None;
        let mut custom_indices: BTreeSet<usize> = BTreeSet::new();

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(meta) = line.strip_prefix("# gizlet-cheat-source:") {
                source = parse_source_meta(meta.trim());
                continue;
            }
            if let Some(custom_s) = line.strip_prefix("# gizlet-cheat-custom:") {
                for tok in custom_s.split(',') {
                    if let Ok(idx) = tok.trim().parse::<usize>() {
                        custom_indices.insert(idx);
                    }
                }
                continue;
            }
            if line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = unquote(v.trim());
            let Some(rest) = key.strip_prefix("cheat") else {
                continue;
            };
            let Some((idx_s, field)) = rest.split_once('_') else {
                continue;
            };
            let Ok(idx) = idx_s.parse::<usize>() else {
                continue;
            };
            let entry = raw_entries.entry(idx).or_default();
            match field {
                "desc" => entry.desc = Some(val),
                "code" => entry.code = Some(val),
                "enable" => {
                    entry.enable = Some(matches!(
                        val.to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes"
                    ));
                }
                "handler" => entry.handler = parse_u32_auto(&val),
                "memory_search_size" => {
                    entry.memory_search_size = parse_u32_auto(&val).map(|n| n.min(5) as u8);
                }
                "cheat_type" => entry.cheat_type = parse_u32_auto(&val),
                "address" => entry.address = parse_u32_auto(&val),
                "address_bit_position" => {
                    entry.address_bit_position = parse_u32_auto(&val).map(|n| (n & 0xFF) as u8);
                }
                "value" => entry.value = parse_u32_auto(&val),
                "big_endian" => {
                    entry.big_endian = Some(matches!(
                        val.to_ascii_lowercase().as_str(),
                        "true" | "1" | "yes"
                    ));
                }
                "repeat_count" => entry.repeat_count = parse_u32_auto(&val),
                "repeat_add_to_address" => entry.repeat_add_to_address = parse_u32_auto(&val),
                "repeat_add_to_value" => entry.repeat_add_to_value = parse_i32_auto(&val),
                _ => {}
            }
        }

        let mut entries = Vec::with_capacity(raw_entries.len());
        for (orig_idx, r) in raw_entries {
            let handler = if r.handler == Some(1) {
                CheatHandler::Retro
            } else {
                CheatHandler::Emulator
            };
            let code = r.code.unwrap_or_default().trim().to_string();
            match handler {
                CheatHandler::Emulator if code.is_empty() => continue,
                CheatHandler::Retro if r.address.is_none() && code.is_empty() => continue,
                _ => {}
            }
            let out_idx = entries.len();
            let desc = r
                .desc
                .map(|s| s.trim().to_string())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| format!("Cheat #{}", out_idx + 1));
            entries.push(CheatEntry {
                desc,
                code,
                enabled: r.enable.unwrap_or(false),
                handler,
                memory_search_size: r.memory_search_size.unwrap_or(3).min(5),
                cheat_type: CheatOp::from_u32(r.cheat_type.unwrap_or(1)),
                address: r.address.unwrap_or(0),
                address_bit_position: r.address_bit_position.unwrap_or(0),
                value: r.value.unwrap_or(0),
                big_endian: r.big_endian.unwrap_or(false),
                repeat_count: r.repeat_count.unwrap_or(1).max(1),
                repeat_add_to_address: r.repeat_add_to_address.unwrap_or(1),
                repeat_add_to_value: r.repeat_add_to_value.unwrap_or(0),
                custom: custom_indices.contains(&orig_idx) || custom_indices.contains(&out_idx),
            });
        }
        Self { entries, source }
    }

    /// Parse a built-in `cheats.ragdb` pack with all entries forced OFF for safety.
    pub fn parse_builtin_pack(
        text: &str,
        platform: &str,
        pack_title: &str,
        match_kind: &str,
    ) -> Self {
        let mut set = Self::parse(text);
        for e in &mut set.entries {
            e.enabled = false;
            e.custom = false;
        }
        set.source = CheatSourceMeta::Builtin {
            platform: platform.to_string(),
            pack_title: pack_title.to_string(),
            match_kind: match_kind.to_string(),
        };
        set
    }

    pub fn load_file(path: &Path) -> Option<Self> {
        let txt = std::fs::read_to_string(path).ok()?;
        let set = Self::parse(&txt);
        if set.entries.is_empty() && set.source == CheatSourceMeta::None {
            return None;
        }
        Some(set)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating cheats dir {}: {e}", parent.display()))?;
        }
        let mut out = String::new();
        match &self.source {
            CheatSourceMeta::None => {}
            CheatSourceMeta::Bundled => {
                out.push_str("# gizlet-cheat-source: bundled\n");
            }
            CheatSourceMeta::Custom => {
                out.push_str("# gizlet-cheat-source: custom\n");
            }
            CheatSourceMeta::Builtin { platform, pack_title, match_kind } => {
                let clean_title = pack_title.replace(['\r', '\n'], " ");
                let clean_match = match_kind.replace(['\r', '\n', '|'], " ");
                out.push_str(&format!(
                    "# gizlet-cheat-source: builtin|{platform}|{clean_match}|{clean_title}\n"
                ));
            }
        }
        let custom_ids: Vec<String> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.custom)
            .map(|(i, _)| i.to_string())
            .collect();
        if !custom_ids.is_empty() {
            out.push_str(&format!("# gizlet-cheat-custom: {}\n", custom_ids.join(",")));
        }

        out.push_str(&format!("cheats = {}\n", self.entries.len()));
        for (i, c) in self.entries.iter().enumerate() {
            let esc_desc = c.desc.replace(['"', '\r', '\n'], "'");
            let esc_code = c.code.replace(['"', '\r', '\n'], "");
            out.push_str(&format!("cheat{i}_desc = \"{esc_desc}\"\n"));
            out.push_str(&format!(
                "cheat{i}_enable = {}\n",
                if c.enabled { "true" } else { "false" }
            ));
            match c.handler {
                CheatHandler::Emulator => {
                    out.push_str(&format!("cheat{i}_code = \"{esc_code}\"\n"));
                }
                CheatHandler::Retro => {
                    out.push_str(&format!("cheat{i}_handler = 1\n"));
                    out.push_str(&format!("cheat{i}_address = {}\n", c.address));
                    out.push_str(&format!("cheat{i}_value = {}\n", c.value));
                    out.push_str(&format!("cheat{i}_cheat_type = {}\n", c.cheat_type as u32));
                    out.push_str(&format!(
                        "cheat{i}_memory_search_size = {}\n",
                        c.memory_search_size
                    ));
                    if c.address_bit_position != 0 {
                        out.push_str(&format!(
                            "cheat{i}_address_bit_position = {}\n",
                            c.address_bit_position
                        ));
                    }
                    if c.big_endian {
                        out.push_str(&format!("cheat{i}_big_endian = true\n"));
                    }
                    if c.repeat_count > 1 {
                        out.push_str(&format!("cheat{i}_repeat_count = {}\n", c.repeat_count));
                    }
                    if c.repeat_add_to_address != 1 {
                        out.push_str(&format!(
                            "cheat{i}_repeat_add_to_address = {}\n",
                            c.repeat_add_to_address
                        ));
                    }
                    if c.repeat_add_to_value != 0 {
                        out.push_str(&format!(
                            "cheat{i}_repeat_add_to_value = {}\n",
                            c.repeat_add_to_value
                        ));
                    }
                    if !esc_code.is_empty() {
                        out.push_str(&format!("cheat{i}_code = \"{esc_code}\"\n"));
                    }
                }
            }
        }
        let tmp = path.with_extension("cht.tmp");
        std::fs::write(&tmp, out)
            .map_err(|e| format!("failed writing cheats {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("failed renaming cheats {}: {e}", path.display()))
    }

    pub fn enabled_count(&self) -> usize {
        self.entries.iter().filter(|e| e.enabled).count()
    }

    pub fn has_enabled_retro_cheats(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.enabled && e.handler == CheatHandler::Retro)
    }

    pub fn disable_all(&mut self) -> usize {
        let mut changed = 0;
        for e in &mut self.entries {
            if e.enabled {
                e.enabled = false;
                changed += 1;
            }
        }
        changed
    }

    /// Pairs forwarded to `retro_cheat_set` (`handler=0` emulator cheats only).
    pub fn to_emu_pairs(&self) -> Vec<(String, bool)> {
        self.entries
            .iter()
            .filter(|e| e.handler == CheatHandler::Emulator && !e.code.is_empty())
            .map(|e| (e.code.clone(), e.enabled))
            .collect()
    }

    /// Backwards-compatible alias for [`Self::to_emu_pairs`].
    pub fn to_core_pairs(&self) -> Vec<(String, bool)> {
        self.to_emu_pairs()
    }

    /// Parse manual player input into a validated `CheatEntry` (either emulator code or RAM lock).
    ///
    /// - Prefix `RAM:` or `addr=value` (e.g. `0x008E=9`, `142=9`, `0x2000=999:16`) produces a
    ///   `CheatHandler::Retro` entry (supported on every core with RAM access).
    /// - Otherwise, validates standard Game Genie / Action Replay / GameShark / CodeBreaker syntax
    ///   when `emu_supported` is true.
    pub fn parse_manual_input(
        desc: &str,
        raw_code: &str,
        emu_supported: bool,
        ram_supported: bool,
        enabled: bool,
    ) -> Result<CheatEntry, String> {
        let trimmed = raw_code.trim();
        if trimmed.is_empty() {
            return Err("empty cheat code".to_string());
        }

        // Direct RAM syntax: optional "RAM:" prefix + `<addr>=<val>[:8|16|32]`
        let ram_candidate = trimmed
            .strip_prefix("RAM:")
            .or_else(|| trimmed.strip_prefix("ram:"))
            .map(str::trim);
        if ram_candidate.is_some() || trimmed.contains('=') {
            if !ram_supported {
                return Err("RAM cheats are not supported by this core".to_string());
            }
            let expr = ram_candidate.unwrap_or(trimmed);
            let Some((addr_s, val_part)) = expr.split_once('=') else {
                return Err("use ADDR=VALUE (e.g. 0x008E=9)".to_string());
            };
            let (val_s, bits_s) = match val_part.split_once(':') {
                Some((v, b)) => (v.trim(), Some(b.trim())),
                None => (val_part.trim(), None),
            };
            let address = parse_u32_auto(addr_s.trim())
                .ok_or_else(|| "invalid RAM address".to_string())?;
            let value = parse_u32_auto(val_s).ok_or_else(|| "invalid RAM value".to_string())?;
            let search_size = match bits_s {
                Some("8") => 3,
                Some("16") => 4,
                Some("32") => 5,
                None => {
                    if value > 0xFFFF {
                        5
                    } else if value > 0xFF {
                        4
                    } else {
                        3
                    }
                }
                Some(_) => return Err("bit width must be 8, 16, or 32".to_string()),
            };
            let mut entry = CheatEntry::new_retro(desc, address, value, search_size, enabled);
            entry.custom = true;
            return Ok(entry);
        }

        if !emu_supported {
            return Err("use RAM ADDR=VALUE on this core (e.g. 0x008E=9)".to_string());
        }

        if trimmed.len() < 4
            || !trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | ':' | ' ' | '\t'))
            || !trimmed.chars().any(|c| c.is_ascii_alphanumeric())
        {
            return Err("invalid characters in cheat code".to_string());
        }

        // Normalize whitespace runs into single spaces / `+` cleanly.
        let normalized = trimmed
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut entry = CheatEntry::new_emulator(desc, normalized, enabled);
        entry.custom = true;
        Ok(entry)
    }
}

fn parse_source_meta(raw: &str) -> CheatSourceMeta {
    if raw.eq_ignore_ascii_case("bundled") {
        return CheatSourceMeta::Bundled;
    }
    if raw.eq_ignore_ascii_case("custom") {
        return CheatSourceMeta::Custom;
    }
    if let Some(rest) = raw.strip_prefix("builtin|") {
        let mut parts = rest.splitn(3, '|');
        let platform = parts.next().unwrap_or("").to_string();
        let match_kind = parts.next().unwrap_or("").to_string();
        let pack_title = parts.next().unwrap_or("").to_string();
        if !pack_title.is_empty() {
            return CheatSourceMeta::Builtin {
                platform,
                pack_title,
                match_kind,
            };
        }
    }
    CheatSourceMeta::None
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn parse_u32_auto(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u32>().ok()
    }
}

fn parse_i32_auto(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i32::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<i32>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dual_engine_cht_and_roundtrips_losslessly() {
        let src = r#"
# gizlet-cheat-source: builtin|gba|serial:BPEE|Pokemon - Emerald Version (USA, Europe)
# gizlet-cheat-custom: 2
cheats = 3
cheat0_desc = "Infinite Lives"
cheat0_code = "SXIOPO"
cheat0_enable = true
cheat1_desc = "RAM Lives 4-bit"
cheat1_handler = 1
cheat1_address = 142
cheat1_value = 9
cheat1_cheat_type = 1
cheat1_memory_search_size = 2
cheat1_address_bit_position = 15
cheat1_big_endian = true
cheat1_repeat_count = 3
cheat1_repeat_add_to_address = 2
cheat1_repeat_add_to_value = -1
cheat1_enable = true
cheat2_desc = "Custom AR"
cheat2_code = "820257BC 423F"
cheat2_enable = false
"#;
        let cs = CheatSet::parse(src);
        assert_eq!(cs.entries.len(), 3);
        assert_eq!(cs.enabled_count(), 2);
        assert!(cs.has_enabled_retro_cheats());
        assert_eq!(cs.entries[0].handler, CheatHandler::Emulator);
        assert!(!cs.entries[0].custom);

        let r = &cs.entries[1];
        assert_eq!(r.handler, CheatHandler::Retro);
        assert!(r.code.is_empty());
        assert_eq!(r.address, 142);
        assert_eq!(r.value, 9);
        assert_eq!(r.memory_search_size, 2);
        assert_eq!(r.address_bit_position, 15);
        assert!(r.big_endian);
        assert_eq!(r.repeat_count, 3);
        assert_eq!(r.repeat_add_to_address, 2);
        assert_eq!(r.repeat_add_to_value, -1);

        assert!(cs.entries[2].custom);
        assert_eq!(cs.to_emu_pairs().len(), 2);

        let tmp = std::env::temp_dir().join(format!("rag-cht-rt-{}.cht", std::process::id()));
        cs.save_file(&tmp).unwrap();
        let reloaded = CheatSet::load_file(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(cs, reloaded);
    }

    #[test]
    fn builtin_pack_forces_all_entries_disabled() {
        let raw = "cheats = 1\ncheat0_desc = \"God\"\ncheat0_code = \"AAAA\"\ncheat0_enable = true\n";
        let cs = CheatSet::parse_builtin_pack(raw, "nes", "Mario (USA)", "crc32");
        assert_eq!(cs.entries.len(), 1);
        assert!(!cs.entries[0].enabled);
        assert_eq!(cs.enabled_count(), 0);
    }

    #[test]
    fn manual_input_parses_both_emu_and_ram_formats() {
        let emu = CheatSet::parse_manual_input("Money", "820257BC 423F + 820257BE 000F", true, true, true).unwrap();
        assert_eq!(emu.handler, CheatHandler::Emulator);
        assert!(emu.custom);
        assert!(emu.enabled);

        let ram = CheatSet::parse_manual_input("Lives", "0x008E=99", false, true, true).unwrap();
        assert_eq!(ram.handler, CheatHandler::Retro);
        assert_eq!(ram.address, 0x8E);
        assert_eq!(ram.value, 99);
        assert_eq!(ram.memory_search_size, 3);

        let ram16 = CheatSet::parse_manual_input("HP", "RAM:0x2000=999:16", true, true, true).unwrap();
        assert_eq!(ram16.handler, CheatHandler::Retro);
        assert_eq!(ram16.memory_search_size, 4);
        assert_eq!(ram16.value, 999);

        assert!(CheatSet::parse_manual_input("Bad", "SXIOPO", false, true, true).is_err());
    }

    #[test]
    fn leading_zero_numeric_fields_parse_as_decimal_matching_compiler() {
        let src = r#"
cheats = 1
cheat0_desc = "Padded Decimal Fields"
cheat0_handler = 1
cheat0_address = 000010
cheat0_value = "000025"
cheat0_repeat_count = 002
cheat0_repeat_add_to_address = 000010
cheat0_repeat_add_to_value = -00010
cheat0_enable = true
"#;
        let cs = CheatSet::parse(src);
        assert_eq!(cs.entries.len(), 1);
        let e = &cs.entries[0];
        assert_eq!(e.address, 10);
        assert_eq!(e.value, 25);
        assert_eq!(e.repeat_count, 2);
        assert_eq!(e.repeat_add_to_address, 10);
        assert_eq!(e.repeat_add_to_value, -10);
    }
}
