//! RetroArch-compatible `.cht` cheat file parser, writer, and live toggle state.

use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheatEntry {
    pub desc: String,
    pub code: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CheatSet {
    pub entries: Vec<CheatEntry>,
}

impl CheatSet {
    /// Parse a `.cht` file (`cheats = N`, `cheat0_desc = "..."`, `cheat0_code = "..."`, `cheat0_enable = true/false`).
    pub fn parse(text: &str) -> Self {
        let mut descs: BTreeMap<usize, String> = BTreeMap::new();
        let mut codes: BTreeMap<usize, String> = BTreeMap::new();
        let mut enables: BTreeMap<usize, bool> = BTreeMap::new();

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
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
            match field {
                "desc" => {
                    descs.insert(idx, val);
                }
                "code" => {
                    codes.insert(idx, val);
                }
                "enable" => {
                    enables.insert(idx, matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes"));
                }
                _ => {}
            }
        }

        let mut entries = Vec::new();
        for (idx, code) in codes {
            if code.is_empty() {
                continue;
            }
            let desc = descs
                .remove(&idx)
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| format!("Cheat #{}", idx + 1));
            let enabled = enables.remove(&idx).unwrap_or(false);
            entries.push(CheatEntry { desc, code, enabled });
        }
        Self { entries }
    }

    pub fn load_file(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating cheats dir {}: {e}", parent.display()))?;
        }
        let mut out = format!("cheats = {}\n", self.entries.len());
        for (i, c) in self.entries.iter().enumerate() {
            let esc_desc = c.desc.replace('"', "'");
            let esc_code = c.code.replace('"', "");
            out.push_str(&format!(
                "cheat{i}_desc = \"{esc_desc}\"\ncheat{i}_code = \"{esc_code}\"\ncheat{i}_enable = {}\n",
                if c.enabled { "true" } else { "false" }
            ));
        }
        std::fs::write(path, out)
            .map_err(|e| format!("failed writing cheats {}: {e}", path.display()))
    }

    pub fn enabled_count(&self) -> usize {
        self.entries.iter().filter(|e| e.enabled).count()
    }

    pub fn to_core_pairs(&self) -> Vec<(String, bool)> {
        self.entries.iter().map(|e| (e.code.clone(), e.enabled)).collect()
    }
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_counts_cht() {
        let src = r#"
cheats = 2
cheat0_desc = "Infinite Lives"
cheat0_code = "SXIOPO"
cheat0_enable = true
cheat1_desc = "Moon Jump"
cheat1_code = "APZLGK"
cheat1_enable = false
"#;
        let cs = CheatSet::parse(src);
        assert_eq!(cs.entries.len(), 2);
        assert_eq!(cs.enabled_count(), 1);
        assert_eq!(cs.entries[0].desc, "Infinite Lives");
        assert!(cs.entries[0].enabled);
        assert!(!cs.entries[1].enabled);
    }
}
