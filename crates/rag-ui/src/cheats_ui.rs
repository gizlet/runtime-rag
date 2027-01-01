//! Dedicated Museum-Brass `Cheats` tab view, offline library browser, detail/edit modal,
//! and 2-step guided manual entry flow built on native `rayui` widgets.
//!
//! Design goals:
//! - Zero manual "Import from cheat.db" ceremony: exact CRC32 / cartridge serial matches
//!   bind immediately in memory (all OFF, lazy-saved on first toggle).
//! - Zero raw hex noise in the main list: human-readable titles + warm-brass switches;
//!   hex/RAM details live in the `[X]` inspector modal.
//! - Instant filtering (`All` / `Active` / keyword search), `[Start]` panic Disable All,
//!   offline platform library with region pills, and smart fuzzy suggestions for ROM hacks.

use crate::i18n::UiStrings;
use crate::overlay::OverlayMsg;
use rag_core::{
    CheatEntry, CheatHandler, CheatMatchKind, CheatSet, CheatSourceMeta, CheatsDb,
    EmulatorSession, PlatformCheatIndex,
};
use rayui::element::{Align, ButtonStyle, Element, Size, Trailing, Widget};
use rayui::geom::Insets;
use rayui::icons::Icon;
use rayui::keyboard::{Keyboard, KeyboardEvent, KeyboardMsg};
use rayui::platform::fonts::Weight;
use rayui::theme::{alpha, rgb, Role, Type};
use rayui::widgets::{
    button, chip, column, custom, divider, field, list_row, row, section, stack, surface,
    text,
};

const MAX_CHEAT_ROWS: usize = 120;
const MAX_LIB_ROWS: usize = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheatFilter {
    #[default]
    All,
    ActiveOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegionFilter {
    #[default]
    All,
    Usa,
    Japan,
    Europe,
    World,
}

impl RegionFilter {
    pub const ALL: [Self; 5] = [Self::All, Self::Usa, Self::Japan, Self::Europe, Self::World];

    pub fn query_token(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Usa => Some("usa"),
            Self::Japan => Some("japan"),
            Self::Europe => Some("europe"),
            Self::World => Some("world"),
        }
    }

    pub fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::All, true) => "全部区服",
            (Self::All, false) => "All",
            (Self::Usa, _) => "USA",
            (Self::Japan, _) => "Japan",
            (Self::Europe, _) => "Europe",
            (Self::World, true) => "World",
            (Self::World, false) => "World",
        }
    }

    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&r| r == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CheatSubView {
    #[default]
    Main,
    Library,
    ManualForm {
        editing_idx: Option<usize>,
        draft_desc: String,
        draft_code: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardTarget {
    ListFilter,
    LibrarySearch,
    ManualDesc,
    ManualCode,
}

#[derive(Clone, Debug)]
pub enum CheatMsg {
    SetFilter(CheatFilter),
    OpenListFilter,
    ClearListFilter,
    OpenLibrary,
    CloseSubView,
    OpenLibrarySearch,
    SetRegion(RegionFilter),
    CycleRegion,
    LoadPack(usize),
    OpenDetail(usize),
    CloseDetail,
    ToggleFromDetail(usize),
    EditFromDetail(usize),
    DeleteFromDetail(usize),
    OpenManualAdd,
    EditDraftDesc,
    EditDraftCode,
    SaveManualForm,
    DisableAll,
    ShowMoreRows,
    Keyboard(KeyboardMsg),
}

pub struct CheatsPanelState {
    pub initialized: bool,
    pub index: Option<PlatformCheatIndex>,
    pub fuzzy_recs: Vec<usize>,
    pub auto_match_idx: Option<usize>,
    pub auto_match_kind: Option<CheatMatchKind>,
    pub subview: CheatSubView,
    pub detail_idx: Option<usize>,
    pub filter: CheatFilter,
    pub list_query: String,
    pub lib_query: String,
    pub lib_region: RegionFilter,
    pub row_limit: usize,
    pub keyboard: Option<(KeyboardTarget, Keyboard)>,
}

impl Default for CheatsPanelState {
    fn default() -> Self {
        Self::new()
    }
}

impl CheatsPanelState {
    pub fn new() -> Self {
        Self {
            initialized: false,
            index: None,
            fuzzy_recs: Vec::new(),
            auto_match_idx: None,
            auto_match_kind: None,
            subview: CheatSubView::Main,
            detail_idx: None,
            filter: CheatFilter::All,
            list_query: String::new(),
            lib_query: String::new(),
            lib_region: RegionFilter::All,
            row_limit: MAX_CHEAT_ROWS,
            keyboard: None,
        }
    }

    pub fn has_modal(&self) -> bool {
        self.keyboard.is_some() || self.detail_idx.is_some()
    }

    pub fn keyboard_open(&self) -> bool {
        self.keyboard.is_some()
    }

    pub fn in_subview(&self) -> bool {
        self.subview != CheatSubView::Main || self.has_modal()
    }

    /// Lazily load the active platform's index from `cheats.ragdb` and auto-bind exact matches
    /// in memory (all OFF, zero disk write until toggled).
    pub fn ensure_initialized(&mut self, session: &mut EmulatorSession, db: Option<&CheatsDb>) {
        if self.initialized {
            return;
        }
        self.initialized = true;

        let fp = session.rom_fingerprint().clone();
        let Some(platform) = fp.platform else {
            return;
        };
        let Some(db) = db else {
            return;
        };
        let Ok(index) = db.load_platform(platform) else {
            return;
        };

        let emu_ok = session.supports_emu_cheats();
        let ram_ok = session.supports_ram_cheats();

        if let Some((pack_idx, kind)) = index.auto_match(&fp, emu_ok, ram_ok) {
            self.auto_match_idx = Some(pack_idx);
            self.auto_match_kind = Some(kind.clone());
            // Auto-preview only when the player has neither saved nor bundled cheats yet.
            if session.cheats.entries.is_empty() && !session.cheats_persisted {
                let pack = &index.packs[pack_idx];
                if let Ok(raw_cht) = db.read_pack_cht(pack) {
                    let set = CheatSet::parse_builtin_pack(
                        &raw_cht,
                        platform.slug(),
                        &pack.title,
                        &kind.as_meta_tag(),
                    );
                    if !set.entries.is_empty() {
                        session.bind_preview_cheats(set);
                    }
                }
            }
        } else {
            self.fuzzy_recs = index.recommend_for_title(&fp, emu_ok, ram_ok, 2);
        }

        self.index = Some(index);
    }

    /// Strings currently visible in the Cheats panel (used to prewarm CJK/Unicode glyphs).
    pub fn visible_prewarm_strings(&self, session: &EmulatorSession) -> Vec<String> {
        let mut out = Vec::new();
        if let CheatSourceMeta::Builtin { pack_title, .. } = &session.cheats.source {
            out.push(pack_title.clone());
        }
        for e in session.cheats.entries.iter().take(self.row_limit) {
            out.push(e.desc.clone());
        }
        if let Some(ref idx) = self.index {
            for &i in &self.fuzzy_recs {
                if let Some(p) = idx.packs.get(i) {
                    out.push(p.title.clone());
                }
            }
        }
        out
    }

    /// Build the Cheats tab body elements placed inside the right-side museum drawer.
    pub fn build_tab_rows(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
    ) -> Vec<Element<OverlayMsg>> {
        match &self.subview {
            CheatSubView::Main => self.build_main_view(session, s),
            CheatSubView::Library => self.build_library_view(session, s),
            CheatSubView::ManualForm { editing_idx, draft_desc, draft_code } => {
                self.build_manual_form(session, s, *editing_idx, draft_desc, draft_code)
            }
        }
    }

    /// Optional modal layer (Detail inspector or on-screen Keyboard) placed above the drawer.
    pub fn build_modal(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
    ) -> Option<Element<OverlayMsg>> {
        if let Some((_, ref kb)) = self.keyboard {
            return Some(kb.view(|m| OverlayMsg::Cheat(CheatMsg::Keyboard(m))));
        }
        if let Some(idx) = self.detail_idx {
            if let Some(entry) = session.cheats.entries.get(idx) {
                return Some(build_detail_modal(idx, entry, session, s));
            }
        }
        None
    }

    fn build_main_view(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
    ) -> Vec<Element<OverlayMsg>> {
        let zh = s.zh;
        let emu_ok = session.supports_emu_cheats();
        let ram_ok = session.supports_ram_cheats();
        let total = session.cheats.entries.len();
        let active_count = session.cheats.enabled_count();
        let has_lib = self.index.as_ref().is_some_and(|i| !i.packs.is_empty());
        let lib_count = self.index.as_ref().map_or(0, |i| i.packs.len());
        let plat_label = session
            .rom_fingerprint()
            .platform
            .map_or(session.core_id.system_label(), |p| p.label());

        let mut rows: Vec<Element<OverlayMsg>> = Vec::new();

        // --- Case 1: No cheats loaded yet (Smart Fallback / Guided Discovery) ---
        if total == 0 {
            let hero_title = if zh {
                format!("未精准匹配 · {}", session.rom.stem)
            } else {
                format!("No Exact Match · {}", session.rom.stem)
            };
            let hero_sub = if has_lib {
                if zh {
                    "汉化或改版 ROM 指纹与原版不同 · 可选相近原版或搜离线库".to_string()
                } else {
                    "ROM hack / translation CRC differs · pick a match or browse DB".to_string()
                }
            } else if zh {
                "该机种暂无内置库 · 支持手动添加金手指码".to_string()
            } else {
                "No built-in DB for this system · add custom codes below".to_string()
            };
            rows.push(hero_status_card(
                hero_title,
                if zh { "未收录".into() } else { "NO MATCH".into() },
                false,
                HeroAccent::Muted,
                vec![engine_pill(emu_ok, ram_ok, zh)],
                hero_sub,
            ));

            let mut focused_first = false;
            if let Some(ref idx) = self.index {
                if !self.fuzzy_recs.is_empty() {
                    rows.push(section(if zh {
                        "智能推荐 · 离线库相近原版"
                    } else {
                        "Suggested Matches · Offline Library"
                    }));
                    for &pack_i in &self.fuzzy_recs {
                        let Some(pack) = idx.packs.get(pack_i) else { continue };
                        let compat = pack.compatible_count(emu_ok, ram_ok);
                        let detail = format_pack_detail(pack.region.as_str(), pack.cheat_count, compat, zh);
                        let mut r = list_row(pack.title.clone())
                            .icon(Icon::Star)
                            .detail(detail)
                            .trailing(Trailing::Value(if zh { "载入".into() } else { "Load".into() }))
                            .role(Role::Primary)
                            .key(format!("rag-cheat-rec-{pack_i}"))
                            .on_press_hint(
                                OverlayMsg::Cheat(CheatMsg::LoadPack(pack_i)),
                                if zh { "载入" } else { "Load" },
                            );
                        if !focused_first {
                            r = r.autofocus();
                            focused_first = true;
                        }
                        rows.push(r);
                    }
                }
            }

            rows.push(section(if zh { "浏览与录入" } else { "Browse & Add" }));
            if has_lib {
                let lib_title = if zh {
                    format!("浏览 / 搜索 {plat_label} 离线库 ({lib_count} 款)")
                } else {
                    format!("Browse {plat_label} Offline Library ({lib_count})")
                };
                let mut r = list_row(lib_title)
                    .icon(Icon::Grid)
                    .detail(if zh {
                        "按游戏原名或区服毫秒级本地检索 · 无需联网"
                    } else {
                        "Instant local search by title or region · 100% offline"
                    })
                    .trailing(Trailing::Chevron)
                    .key("rag-cheat-open-lib")
                    .on_press(OverlayMsg::Cheat(CheatMsg::OpenLibrary));
                if !focused_first {
                    r = r.autofocus();
                    focused_first = true;
                }
                rows.push(r);
            }

            let mut add_row = list_row(if zh { "手动添加金手指码" } else { "Add Custom Cheat Code" })
                .icon(Icon::Bolt)
                .detail(if zh {
                    "录入 GameShark / Action Replay / Game Genie 或 RAM 锁定"
                } else {
                    "Enter GameShark / Action Replay / Game Genie or RAM lock"
                })
                .trailing(Trailing::Chevron)
                .key("rag-cheat-open-manual")
                .on_press(OverlayMsg::Cheat(CheatMsg::OpenManualAdd));
            if !focused_first {
                add_row = add_row.autofocus();
            }
            rows.push(add_row);
            return rows;
        }

        // --- Case 2: Cheats Loaded / Auto-Bound (Hero Card + Chips + Clean Toggle List) ---
        let (hero_title, source_pill, accent) = match &session.cheats.source {
            CheatSourceMeta::Builtin { pack_title, match_kind, .. } => {
                let badge = if match_kind == "crc32" {
                    (
                        if zh { "✓ CRC32 匹配".into() } else { "✓ CRC32".into() },
                        rgb(0x4BD49A),
                    )
                } else if let Some(ser) = match_kind.strip_prefix("serial:") {
                    (
                        if zh { format!("✓ 编号 {ser}") } else { format!("✓ {ser}") },
                        rgb(0x4BD49A),
                    )
                } else {
                    (
                        if zh { "离线内置库".into() } else { "Built-in DB".into() },
                        rgb(0xEBB854),
                    )
                };
                (
                    pack_title.clone(),
                    badge,
                    if active_count > 0 { HeroAccent::Gold } else { HeroAccent::Emerald },
                )
            }
            CheatSourceMeta::Bundled => (
                session.rom.stem.clone(),
                (
                    if zh { "游戏包内置".into() } else { "Bundled".into() },
                    rgb(0xEBB854),
                ),
                if active_count > 0 { HeroAccent::Gold } else { HeroAccent::Emerald },
            ),
            CheatSourceMeta::Custom => (
                session.rom.stem.clone(),
                (
                    if zh { "自定义列表".into() } else { "Custom".into() },
                    rgb(0xEBB854),
                ),
                HeroAccent::Gold,
            ),
            CheatSourceMeta::None => (
                session.rom.stem.clone(),
                (
                    if zh { "本地 .cht".into() } else { "Local .cht".into() },
                    rgb(0x9BA4B6),
                ),
                if active_count > 0 { HeroAccent::Gold } else { HeroAccent::Emerald },
            ),
        };

        let status_pill = if active_count > 0 {
            if zh { format!("{active_count} 已启用") } else { format!("{active_count} ON") }
        } else if zh {
            "全部关闭".to_string()
        } else {
            "ALL OFF".to_string()
        };
        let summary_text = if zh {
            format!("共 {total} 条 · 离线秒开")
        } else {
            format!("{total} cheats · Offline")
        };

        rows.push(hero_status_card(
            hero_title,
            status_pill,
            active_count > 0,
            accent,
            vec![source_pill, engine_pill(emu_ok, ram_ok, zh)],
            summary_text,
        ));

        // Compact horizontal filter & action chip bar (sized so all 6 chips fit cleanly on 640x480).
        let mut chips: Vec<Element<OverlayMsg>> = vec![
            chip(
                if zh { format!("全部 {total}") } else { format!("All {total}") },
                self.filter == CheatFilter::All,
            )
            .key("rag-cheat-chip-all")
            .on_press(OverlayMsg::Cheat(CheatMsg::SetFilter(CheatFilter::All))),
            chip(
                if zh { format!("已开 {active_count}") } else { format!("On {active_count}") },
                self.filter == CheatFilter::ActiveOnly,
            )
            .key("rag-cheat-chip-active")
            .on_press(OverlayMsg::Cheat(CheatMsg::SetFilter(CheatFilter::ActiveOnly))),
        ];

        if self.list_query.is_empty() {
            chips.push(
                chip(if zh { "筛选" } else { "Filter" }, false)
                    .key("rag-cheat-chip-search")
                    .on_press(OverlayMsg::Cheat(CheatMsg::OpenListFilter)),
            );
        } else {
            chips.push(
                chip(format!("「{}」×", self.list_query), true)
                    .key("rag-cheat-chip-search")
                    .on_press(OverlayMsg::Cheat(CheatMsg::ClearListFilter)),
            );
        }

        if has_lib {
            chips.push(
                chip(if zh { "换包" } else { "Library" }, false)
                    .key("rag-cheat-chip-lib")
                    .on_press(OverlayMsg::Cheat(CheatMsg::OpenLibrary)),
            );
        }

        chips.push(
            chip(if zh { "+ 加码" } else { "+ Add" }, false)
                .key("rag-cheat-chip-add")
                .on_press(OverlayMsg::Cheat(CheatMsg::OpenManualAdd)),
        );

        if active_count > 0 {
            chips.push(
                chip(if zh { "全关" } else { "Off" }, false)
                    .key("rag-cheat-chip-off")
                    .on_press(OverlayMsg::Cheat(CheatMsg::DisableAll)),
            );
        }

        rows.push(
            row(chips)
                .gap(6.0)
                .padding(Insets { top: 2.0, right: 2.0, bottom: 4.0, left: 2.0 })
                .scroll()
                .key("rag-cheat-chip-bar")
                .fill_width(),
        );

        // Partition entries into compatible vs unsupported (preserving original indices).
        let q_tokens: Vec<String> = self
            .list_query
            .split_whitespace()
            .map(|w| w.to_ascii_lowercase())
            .collect();

        let mut compat_idxs: Vec<usize> = Vec::new();
        let mut unsup_idxs: Vec<usize> = Vec::new();
        for (idx, entry) in session.cheats.entries.iter().enumerate() {
            if self.filter == CheatFilter::ActiveOnly && !entry.enabled {
                continue;
            }
            if !q_tokens.is_empty() {
                let hay = entry.desc.to_ascii_lowercase();
                if !q_tokens.iter().all(|t| hay.contains(t.as_str())) {
                    continue;
                }
            }
            if entry.is_supported(emu_ok, ram_ok) {
                compat_idxs.push(idx);
            } else {
                unsup_idxs.push(idx);
            }
        }

        if compat_idxs.is_empty() && unsup_idxs.is_empty() {
            let empty_msg = if self.filter == CheatFilter::ActiveOnly {
                if zh { "当前没有已启用的金手指" } else { "No active cheats right now" }
            } else if !self.list_query.is_empty() {
                if zh { "没有匹配该关键词的金手指" } else { "No cheats match this filter" }
            } else {
                s.no_cheats
            };
            rows.push(
                surface([
                    text(empty_msg)
                        .style(Type::Body)
                        .role(Role::OnSurfaceVariant)
                        .text_align(Align::Center)
                        .fill_width(),
                    button(if zh { "显示全部金手指" } else { "Show All Cheats" })
                        .button_style(ButtonStyle::Tonal)
                        .key("rag-cheat-reset-filter")
                        .autofocus()
                        .on_press(OverlayMsg::Cheat(if !self.list_query.is_empty() {
                            CheatMsg::ClearListFilter
                        } else {
                            CheatMsg::SetFilter(CheatFilter::All)
                        })),
                ])
                .gap(12.0)
                .align(Align::Center)
                .padding(Insets::xy(18.0, 22.0))
                .color(alpha(rgb(0x191F2E), 0.9))
                .radius(14.0)
                .fill_width(),
            );
            return rows;
        }

        let shown_compat = compat_idxs.len().min(self.row_limit);
        for (pos, &orig_idx) in compat_idxs.iter().take(shown_compat).enumerate() {
            let entry = &session.cheats.entries[orig_idx];
            let sub = cheat_row_subtitle(entry, zh);
            let row_icon = if entry.enabled {
                Icon::Bolt
            } else if entry.handler == CheatHandler::Retro {
                Icon::Chip
            } else {
                Icon::Star
            };
            let mut r = list_row(entry.desc.clone())
                .icon(row_icon)
                .detail(sub)
                .trailing(Trailing::Switch(entry.enabled))
                .key(format!("rag-cheat-row-{orig_idx}"))
                .on_press_hint(
                    OverlayMsg::ToggleCheat(orig_idx),
                    if entry.enabled {
                        if zh { "关闭" } else { "Disable" }
                    } else if zh {
                        "启用"
                    } else {
                        "Enable"
                    },
                )
                .on_secondary(
                    OverlayMsg::Cheat(CheatMsg::OpenDetail(orig_idx)),
                    if zh { "详情" } else { "Details" },
                );
            if entry.enabled {
                r = r.role(Role::Primary);
            }
            if pos == 0 {
                r = r.autofocus();
            }
            rows.push(r);
        }

        let hidden_more = compat_idxs.len().saturating_sub(shown_compat);
        if hidden_more > 0 {
            rows.push(
                list_row(if zh {
                    format!("展开更多（剩余 {hidden_more} 条 · 按 Y 可关键词筛选）")
                } else {
                    format!("Show More ({hidden_more} remaining · press Y to filter)")
                })
                .icon(Icon::ChevronDown)
                .trailing(Trailing::Chevron)
                .key("rag-cheat-show-more")
                .on_press(OverlayMsg::Cheat(CheatMsg::ShowMoreRows)),
            );
        }

        if !unsup_idxs.is_empty() {
            rows.push(divider());
            rows.push(section(if zh {
                format!("当前核心暂不支持的条目 ({})", unsup_idxs.len())
            } else {
                format!("Unsupported on This Core ({})", unsup_idxs.len())
            }));
            for &orig_idx in unsup_idxs.iter().take(24) {
                let entry = &session.cheats.entries[orig_idx];
                rows.push(
                    list_row(entry.desc.clone())
                        .icon(Icon::Lock)
                        .detail(if zh {
                            "需核心原生引擎支持 · 当前核心仅支持 RAM 锁定"
                        } else {
                            "Requires emulator cheat engine · core supports RAM cheats only"
                        })
                        .trailing(Trailing::Value(if zh { "暂不支持".into() } else { "N/A".into() }))
                        .key(format!("rag-cheat-unsup-{orig_idx}"))
                        .disabled(true),
                );
            }
        }

        rows
    }

    fn build_library_view(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
    ) -> Vec<Element<OverlayMsg>> {
        let zh = s.zh;
        let emu_ok = session.supports_emu_cheats();
        let ram_ok = session.supports_ram_cheats();
        let plat_label = session
            .rom_fingerprint()
            .platform
            .map_or(session.core_id.system_label(), |p| p.label());
        let total_packs = self.index.as_ref().map_or(0, |i| i.packs.len());

        let mut rows: Vec<Element<OverlayMsg>> = Vec::new();
        rows.push(
            row([
                button(if zh { "← 返回" } else { "← Back" })
                    .button_style(ButtonStyle::Tonal)
                    .key("rag-cheat-lib-back")
                    .on_press(OverlayMsg::Cheat(CheatMsg::CloseSubView)),
                text(if zh {
                    format!("{plat_label} 离线库 · {total_packs} 款")
                } else {
                    format!("{plat_label} Library · {total_packs}")
                })
                .style(Type::BodyStrong)
                .color(rgb(0xFFE19B))
                .fill_width(),
            ])
            .gap(10.0)
            .align(Align::Center)
            .fill_width(),
        );

        let ph = if zh {
            "点击输入游戏关键词筛选（如 Pokemon / Mario / Contra）"
        } else {
            "Press A to filter by game title (e.g. Pokemon, Mario)"
        };
        rows.push(
            field(self.lib_query.clone(), ph)
                .key("rag-cheat-lib-field")
                .autofocus()
                .on_press_hint(
                    OverlayMsg::Cheat(CheatMsg::OpenLibrarySearch),
                    if zh { "键盘搜索" } else { "Search" },
                ),
        );

        let region_chips: Vec<Element<OverlayMsg>> = RegionFilter::ALL
            .iter()
            .map(|&rf| {
                chip(rf.label(zh), self.lib_region == rf)
                    .key(format!("rag-cheat-reg-{rf:?}"))
                    .on_press(OverlayMsg::Cheat(CheatMsg::SetRegion(rf)))
            })
            .collect();
        rows.push(
            row(region_chips)
                .gap(7.0)
                .scroll()
                .key("rag-cheat-reg-bar")
                .fill_width(),
        );

        let Some(ref idx) = self.index else {
            rows.push(
                text(if zh { "未找到 cheats.ragdb 离线数据库" } else { "Offline cheats.ragdb not found" })
                    .style(Type::Caption)
                    .role(Role::OnSurfaceVariant),
            );
            return rows;
        };

        let hits = idx.filter(
            &self.lib_query,
            self.lib_region.query_token(),
            emu_ok,
            ram_ok,
            MAX_LIB_ROWS,
        );
        let current_title = match &session.cheats.source {
            CheatSourceMeta::Builtin { pack_title, .. } => Some(pack_title.as_str()),
            _ => None,
        };

        if hits.is_empty() {
            rows.push(
                text(if zh {
                    "当前关键词或区服下无匹配游戏 · 按 Y 换关键词"
                } else {
                    "No games matched · press Y to change query"
                })
                .style(Type::Body)
                .role(Role::OnSurfaceVariant)
                .padding(Insets::xy(12.0, 20.0)),
            );
            return rows;
        }

        for pack_i in hits {
            let pack = &idx.packs[pack_i];
            let is_cur = current_title == Some(pack.title.as_str());
            let compat = pack.compatible_count(emu_ok, ram_ok);
            let detail = format_pack_detail(&pack.region, pack.cheat_count, compat, zh);
            let mut r = list_row(pack.title.clone())
                .icon(if is_cur { Icon::Check } else { Icon::Gamepad })
                .detail(detail)
                .trailing(if is_cur {
                    Trailing::Value(if zh { "当前".into() } else { "Active".into() })
                } else {
                    Trailing::Chevron
                })
                .key(format!("rag-cheat-pack-{pack_i}"))
                .on_press_hint(
                    OverlayMsg::Cheat(CheatMsg::LoadPack(pack_i)),
                    if zh { "载入" } else { "Load" },
                );
            if is_cur {
                r = r.role(Role::Primary);
            }
            rows.push(r);
        }

        rows
    }

    fn build_manual_form(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
        editing_idx: Option<usize>,
        draft_desc: &str,
        draft_code: &str,
    ) -> Vec<Element<OverlayMsg>> {
        let zh = s.zh;
        let emu_ok = session.supports_emu_cheats();
        let ram_ok = session.supports_ram_cheats();
        let hint_fmt = session
            .rom_fingerprint()
            .platform
            .map_or(
                if zh { "地址=数值（例：0x008E=9）" } else { "ADDR=VALUE (e.g. 0x008E=9)" },
                |p| p.code_format_hint(zh),
            );

        let heading = match (editing_idx.is_some(), zh) {
            (true, true) => "编辑自定义金手指",
            (true, false) => "Edit Custom Cheat",
            (false, true) => "手动添加金手指",
            (false, false) => "Add Custom Cheat",
        };

        let validation = CheatSet::parse_manual_input(
            if draft_desc.trim().is_empty() { "Custom" } else { draft_desc.trim() },
            draft_code,
            emu_ok,
            ram_ok,
            true,
        );
        let can_save = validation.is_ok();
        let (status_text, status_color, status_bg) = match &validation {
            Ok(parsed) => {
                let msg = match parsed.handler {
                    CheatHandler::Emulator => {
                        let groups = parsed.code.split('+').count();
                        if zh {
                            format!("✓ 格式校验通过 · 识别为 {groups} 组核心金手指码")
                        } else {
                            format!("✓ Valid · {groups} core cheat group(s)")
                        }
                    }
                    CheatHandler::Retro => {
                        if zh {
                            format!("✓ 格式校验通过 · {}", parsed.display_code())
                        } else {
                            format!("✓ Valid · {}", parsed.display_code())
                        }
                    }
                };
                (msg, rgb(0x4BD49A), alpha(rgb(0x4BD49A), 0.14))
            }
            Err(_) if draft_code.trim().is_empty() => (
                if zh {
                    format!("提示：{hint_fmt}")
                } else {
                    format!("Format: {hint_fmt}")
                },
                rgb(0x9BA4B6),
                alpha(rgb(0x252B3C), 0.8),
            ),
            Err(err) => (
                if zh { format!("格式有误：{err}") } else { format!("Invalid: {err}") },
                rgb(0xF2686F),
                alpha(rgb(0xF2686F), 0.15),
            ),
        };

        vec![
            row([
                button(if zh { "← 返回" } else { "← Back" })
                    .button_style(ButtonStyle::Tonal)
                    .key("rag-cheat-form-back")
                    .on_press(OverlayMsg::Cheat(CheatMsg::CloseSubView)),
                text(heading)
                    .style(Type::BodyStrong)
                    .color(rgb(0xFFE19B))
                    .fill_width(),
            ])
            .gap(10.0)
            .align(Align::Center)
            .fill_width(),
            section(if zh {
                "1. 金手指名称（留空自动编号）"
            } else {
                "1. Name (optional)"
            }),
            field(
                draft_desc.to_string(),
                if zh { "例如：无限生命 / 无限金币" } else { "e.g. Infinite Lives" },
            )
            .key("rag-cheat-form-desc")
            .on_press_hint(
                OverlayMsg::Cheat(CheatMsg::EditDraftDesc),
                if zh { "输入名称" } else { "Edit Name" },
            ),
            section(if zh { "2. 金手指代码" } else { "2. Cheat Code" }),
            field(draft_code.to_string(), hint_fmt)
                .key("rag-cheat-form-code")
                .autofocus()
                .on_press_hint(
                    OverlayMsg::Cheat(CheatMsg::EditDraftCode),
                    if zh { "输入代码" } else { "Edit Code" },
                ),
            surface([text(status_text)
                .style(Type::Caption)
                .color(status_color)
                .wrap()
                .fill_width()])
            .padding(Insets::xy(14.0, 10.0))
            .color(status_bg)
            .radius(10.0)
            .fill_width(),
            row([
                button(if editing_idx.is_some() {
                    if zh { "保存修改" } else { "Save Changes" }
                } else if zh {
                    "保存并立即启用"
                } else {
                    "Save & Enable"
                })
                .button_style(ButtonStyle::Filled)
                .key("rag-cheat-form-save")
                .disabled(!can_save)
                .fill_width()
                .on_press(OverlayMsg::Cheat(CheatMsg::SaveManualForm)),
                button(if zh { "取消" } else { "Cancel" })
                    .button_style(ButtonStyle::Tonal)
                    .key("rag-cheat-form-cancel")
                    .fill_width()
                    .on_press(OverlayMsg::Cheat(CheatMsg::CloseSubView)),
            ])
            .gap(10.0)
            .fill_width(),
        ]
    }
}

/// Apply a `CheatMsg` to `panel` and `session`. Returns `Some(toast_text)` on user feedback.
pub fn apply_cheat_msg(
    msg: CheatMsg,
    panel: &mut CheatsPanelState,
    session: &mut EmulatorSession,
    db: Option<&CheatsDb>,
    s: &UiStrings,
) -> Option<String> {
    let zh = s.zh;
    match msg {
        CheatMsg::SetFilter(f) => {
            panel.filter = f;
            panel.row_limit = MAX_CHEAT_ROWS;
            None
        }
        CheatMsg::OpenListFilter => {
            let kb = Keyboard::new(
                if zh { "筛选当前金手指列表" } else { "Filter Cheats" },
                panel.list_query.clone(),
            )
            .max_len(48);
            panel.keyboard = Some((KeyboardTarget::ListFilter, kb));
            None
        }
        CheatMsg::ClearListFilter => {
            panel.list_query.clear();
            panel.row_limit = MAX_CHEAT_ROWS;
            None
        }
        CheatMsg::OpenLibrary => {
            panel.subview = CheatSubView::Library;
            panel.detail_idx = None;
            None
        }
        CheatMsg::CloseSubView => {
            panel.subview = CheatSubView::Main;
            panel.detail_idx = None;
            None
        }
        CheatMsg::OpenLibrarySearch => {
            let kb = Keyboard::new(
                if zh { "搜索离线内置金手指库（英文原名）" } else { "Search Offline Cheat Library" },
                panel.lib_query.clone(),
            )
            .ime_enabled(false)
            .max_len(48);
            panel.keyboard = Some((KeyboardTarget::LibrarySearch, kb));
            None
        }
        CheatMsg::SetRegion(r) => {
            panel.lib_region = r;
            None
        }
        CheatMsg::CycleRegion => {
            panel.lib_region = panel.lib_region.next();
            None
        }
        CheatMsg::LoadPack(pack_idx) => {
            let (Some(db), Some(ref idx)) = (db, &panel.index) else {
                return Some(if zh { "离线金手指库不可用" } else { "Offline DB unavailable" }.into());
            };
            let pack = idx.packs.get(pack_idx)?;
            let raw = match db.read_pack_cht(pack) {
                Ok(t) => t,
                Err(e) => return Some(e),
            };
            let set = CheatSet::parse_builtin_pack(
                &raw,
                pack.platform.slug(),
                &pack.title,
                "manual",
            );
            let n = set.entries.len();
            let title = pack.title.clone();
            session.replace_cheats(set);
            panel.subview = CheatSubView::Main;
            panel.filter = CheatFilter::All;
            panel.list_query.clear();
            panel.row_limit = MAX_CHEAT_ROWS;
            Some(if zh {
                format!("已载入 {n} 条金手指（默认全关）：{title}")
            } else {
                format!("Loaded {n} cheats (all OFF): {title}")
            })
        }
        CheatMsg::OpenDetail(idx) => {
            if idx < session.cheats.entries.len() {
                panel.detail_idx = Some(idx);
            }
            None
        }
        CheatMsg::CloseDetail => {
            panel.detail_idx = None;
            None
        }
        CheatMsg::ToggleFromDetail(idx) => {
            let res = session.toggle_cheat(idx);
            panel.detail_idx = None;
            match res {
                Some(true) => Some(if zh { "已开启金手指" } else { "Cheat enabled" }.into()),
                Some(false) => Some(if zh { "已关闭金手指" } else { "Cheat disabled" }.into()),
                None => Some(if zh { "当前核心不支持此条金手指" } else { "Unsupported on this core" }.into()),
            }
        }
        CheatMsg::EditFromDetail(idx) => {
            panel.detail_idx = None;
            let entry = session.cheats.entries.get(idx)?;
            let code = match entry.handler {
                CheatHandler::Emulator => entry.code.clone(),
                CheatHandler::Retro => {
                    let bits = match entry.memory_search_size {
                        4 => ":16",
                        5 => ":32",
                        _ => "",
                    };
                    format!("0x{:X}={}{bits}", entry.address, entry.value)
                }
            };
            panel.subview = CheatSubView::ManualForm {
                editing_idx: Some(idx),
                draft_desc: entry.desc.clone(),
                draft_code: code,
            };
            None
        }
        CheatMsg::DeleteFromDetail(idx) => {
            panel.detail_idx = None;
            if session.remove_cheat(idx) {
                Some(if zh { "已删除自定义金手指" } else { "Deleted custom cheat" }.into())
            } else {
                None
            }
        }
        CheatMsg::OpenManualAdd => {
            panel.detail_idx = None;
            panel.subview = CheatSubView::ManualForm {
                editing_idx: None,
                draft_desc: String::new(),
                draft_code: String::new(),
            };
            None
        }
        CheatMsg::EditDraftDesc => {
            if let CheatSubView::ManualForm { ref draft_desc, .. } = panel.subview {
                let kb = Keyboard::new(
                    if zh { "输入金手指名称" } else { "Cheat Name" },
                    draft_desc.clone(),
                )
                .max_len(64);
                panel.keyboard = Some((KeyboardTarget::ManualDesc, kb));
            }
            None
        }
        CheatMsg::EditDraftCode => {
            if let CheatSubView::ManualForm { ref draft_code, .. } = panel.subview {
                let kb = Keyboard::new(
                    if zh { "输入金手指代码（多行用 + 分隔）" } else { "Cheat Code (+ separated)" },
                    draft_code.clone(),
                )
                .ime_enabled(false)
                .max_len(180);
                panel.keyboard = Some((KeyboardTarget::ManualCode, kb));
            }
            None
        }
        CheatMsg::SaveManualForm => {
            let CheatSubView::ManualForm { editing_idx, draft_desc, draft_code } = &panel.subview else {
                return None;
            };
            let custom_n = session.cheats.entries.iter().filter(|e| e.custom).count() + 1;
            let desc = if draft_desc.trim().is_empty() {
                if zh { format!("自定义金手指 #{custom_n}") } else { format!("Custom Cheat #{custom_n}") }
            } else {
                draft_desc.trim().to_string()
            };
            let keep_enabled = match *editing_idx {
                Some(idx) => session.cheats.entries.get(idx).is_some_and(|e| e.enabled),
                None => true,
            };
            let parsed = match CheatSet::parse_manual_input(
                &desc,
                draft_code,
                session.supports_emu_cheats(),
                session.supports_ram_cheats(),
                keep_enabled,
            ) {
                Ok(e) => e,
                Err(err) => return Some(err),
            };
            let toast = if let Some(idx) = *editing_idx {
                session.edit_cheat(idx, parsed);
                if zh { format!("已更新：{desc}") } else { format!("Updated: {desc}") }
            } else {
                session.add_cheat(parsed);
                if zh { format!("已保存并启用：{desc}") } else { format!("Saved & enabled: {desc}") }
            };
            panel.subview = CheatSubView::Main;
            panel.filter = CheatFilter::All;
            panel.list_query.clear();
            Some(toast)
        }
        CheatMsg::DisableAll => {
            let n = session.disable_all_cheats();
            if panel.filter == CheatFilter::ActiveOnly {
                panel.filter = CheatFilter::All;
            }
            if n > 0 {
                Some(if zh { format!("已关闭全部 {n} 条金手指") } else { format!("Disabled all {n} cheats") })
            } else {
                None
            }
        }
        CheatMsg::ShowMoreRows => {
            panel.row_limit = panel.row_limit.saturating_add(MAX_CHEAT_ROWS);
            None
        }
        CheatMsg::Keyboard(km) => {
            let (target, mut kb) = panel.keyboard.take()?;
            match kb.update(km) {
                Some(KeyboardEvent::Submit(val)) => {
                    match target {
                        KeyboardTarget::ListFilter => {
                            panel.list_query = val.trim().to_string();
                            panel.row_limit = MAX_CHEAT_ROWS;
                        }
                        KeyboardTarget::LibrarySearch => {
                            panel.lib_query = val.trim().to_string();
                        }
                        KeyboardTarget::ManualDesc => {
                            if let CheatSubView::ManualForm { ref mut draft_desc, .. } = panel.subview {
                                *draft_desc = val.trim().to_string();
                            }
                        }
                        KeyboardTarget::ManualCode => {
                            if let CheatSubView::ManualForm { ref mut draft_code, .. } = panel.subview {
                                *draft_code = val.trim().to_string();
                            }
                        }
                    }
                }
                Some(KeyboardEvent::Cancel) => {}
                None => {
                    panel.keyboard = Some((target, kb));
                }
            }
            None
        }
    }
}

#[derive(Clone, Copy)]
enum HeroAccent {
    Gold,
    Emerald,
    Muted,
}

fn engine_pill(emu_ok: bool, ram_ok: bool, zh: bool) -> (String, raylib_sys::Color) {
    match (emu_ok, ram_ok, zh) {
        (true, true, true) => ("双引擎".into(), rgb(0x56C9E8)),
        (true, true, false) => ("Dual Engine".into(), rgb(0x56C9E8)),
        (true, false, true) => ("核心引擎".into(), rgb(0x56C9E8)),
        (true, false, false) => ("Core Engine".into(), rgb(0x56C9E8)),
        (false, true, true) => ("RAM 引擎".into(), rgb(0x56C9E8)),
        (false, true, false) => ("RAM Engine".into(), rgb(0x56C9E8)),
        (false, false, true) => ("仅本地".into(), rgb(0x9BA4B6)),
        (false, false, false) => ("Local Only".into(), rgb(0x9BA4B6)),
    }
}

fn cheat_row_subtitle(entry: &CheatEntry, zh: bool) -> String {
    let engine = match entry.handler {
        CheatHandler::Emulator => if zh { "核心原生引擎" } else { "Core Engine" },
        CheatHandler::Retro => {
            let bits = match entry.memory_search_size {
                0 => "1-bit",
                1 => "2-bit",
                2 => "4-bit",
                3 => "8-bit",
                4 => "16-bit",
                5 => "32-bit",
                _ => "8-bit",
            };
            return if entry.custom {
                if zh { format!("自定义 · RAM 锁定 ({bits})") } else { format!("Custom · RAM Lock ({bits})") }
            } else if zh {
                format!("RAM 内存锁定 · {bits}")
            } else {
                format!("RAM Lock · {bits}")
            };
        }
    };
    if entry.custom {
        if zh { format!("自定义 · {engine}") } else { format!("Custom · {engine}") }
    } else {
        engine.to_string()
    }
}

fn format_pack_detail(region: &str, total: u16, compat: u16, zh: bool) -> String {
    let reg = if region.is_empty() {
        String::new()
    } else {
        format!("{region} · ")
    };
    if compat == total {
        if zh { format!("{reg}{total} 条 · 全兼容") } else { format!("{reg}{total} cheats · Full") }
    } else if compat > 0 {
        if zh { format!("{reg}共 {total} 条 · {compat} 条可用") } else { format!("{reg}{compat}/{total} compatible") }
    } else if zh {
        format!("{reg}共 {total} 条 · 需核心引擎")
    } else {
        format!("{reg}{total} cheats · Core engine required")
    }
}

/// Custom Museum-Brass Hero Status Card rendered via `rayui::Painter` SDF batch.
fn hero_status_card(
    title: String,
    right_pill: String,
    right_pill_active: bool,
    accent: HeroAccent,
    badges: Vec<(String, raylib_sys::Color)>,
    trailing_note: String,
) -> Element<OverlayMsg> {
    custom(move |p, r, _| {
        p.draw_pass(|p| {
            let accent_col = match accent {
                HeroAccent::Gold => rgb(0xEBB854),
                HeroAccent::Emerald => rgb(0x4BD49A),
                HeroAccent::Muted => rgb(0x7C869C),
            };
            let bg = rgb(0x1B2131);
            let bd = match accent {
                HeroAccent::Gold => alpha(rgb(0xEBB854), 0.44),
                HeroAccent::Emerald => alpha(rgb(0x4BD49A), 0.36),
                HeroAccent::Muted => rgb(0x30384D),
            };
            p.rect(r.x, r.y, r.w, r.h, 13.0, bg);
            p.outline(r.x, r.y, r.w, r.h, 13.0, 1.3, bd);
            // Crisp vertical museum accent bar on the left edge.
            p.rect(r.x + 1.5, r.y + 8.0, 4.0, (r.h - 16.0).max(8.0), 2.0, accent_col);

            // Top row: right-side active status pill + fitted pack title.
            let pad_l = 16.0;
            let pad_r = 12.0;
            let top_cy = r.y + 26.0;
            let pill_fs = 16.0;
            let pill_w = p.measure(&right_pill, pill_fs, Weight::Bold) + 22.0;
            let pill_h = 26.0;
            let pill_x = r.right() - pad_r - pill_w;
            let (pill_bg, pill_bd, pill_fg) = if right_pill_active {
                (alpha(rgb(0xEBB854), 0.22), alpha(rgb(0xEBB854), 0.76), rgb(0xFFE19B))
            } else {
                (alpha(rgb(0x2A3246), 0.90), alpha(rgb(0x525D78), 0.62), rgb(0x9BA4B6))
            };
            p.rect(pill_x, top_cy - pill_h * 0.5, pill_w, pill_h, pill_h * 0.5, pill_bg);
            p.outline(pill_x, top_cy - pill_h * 0.5, pill_w, pill_h, pill_h * 0.5, 1.1, pill_bd);
            p.text_center(&right_pill, pill_x + pill_w * 0.5, top_cy, pill_fs, Weight::Bold, pill_fg);

            let title_max_w = (pill_x - (r.x + pad_l) - 10.0).max(40.0);
            let title_fit = p.fit(&title, title_max_w, 20.0, Weight::Bold);
            p.text_mid(&title_fit, r.x + pad_l, top_cy, 20.0, Weight::Bold, rgb(0xF5F6FA));

            // Bottom row: micro-pills (match kind + engine) + readable summary note.
            let bot_cy = r.y + 59.0;
            let mut x = r.x + pad_l;
            let badge_fs = 15.5;
            let badge_h = 25.0;
            for (label, col) in &badges {
                let bw = p.measure(label, badge_fs, Weight::Bold) + 18.0;
                if x + bw > r.right() - pad_r {
                    break;
                }
                p.rect(x, bot_cy - badge_h * 0.5, bw, badge_h, badge_h * 0.5, alpha(*col, 0.16));
                p.outline(x, bot_cy - badge_h * 0.5, bw, badge_h, badge_h * 0.5, 1.1, alpha(*col, 0.55));
                p.text_center(label, x + bw * 0.5, bot_cy, badge_fs, Weight::Bold, *col);
                x += bw + 8.0;
            }
            let note_max_w = (r.right() - pad_r - x).max(0.0);
            if note_max_w > 30.0 && !trailing_note.is_empty() {
                let note_fit = p.fit(&trailing_note, note_max_w, 16.0, Weight::Regular);
                p.text_mid(&note_fit, x + 2.0, bot_cy, 16.0, Weight::Regular, rgb(0xA4AEBF));
            }
        });
    })
    .fill_width()
    .height(Size::Fixed(84.0))
}

/// Centered modal card showing full cheat title, source, exact hex/RAM code, and actions.
fn build_detail_modal(
    idx: usize,
    entry: &CheatEntry,
    session: &EmulatorSession,
    s: &UiStrings,
) -> Element<OverlayMsg> {
    let zh = s.zh;
    let engine_tag = match entry.handler {
        CheatHandler::Emulator => if zh { "Core 核心引擎" } else { "Core Engine" },
        CheatHandler::Retro => if zh { "RAM 内存引擎" } else { "RAM Engine" },
    };
    let source_line = if entry.custom {
        if zh { "来源：自定义金手指 (/save/cheats)" } else { "Source: Custom (/save/cheats)" }
    } else if matches!(session.cheats.source, CheatSourceMeta::Builtin { .. }) {
        if zh { "来源：离线内置库 (libretro-database)" } else { "Source: Offline DB (libretro-database)" }
    } else {
        if zh { "来源：本地 .cht 文件" } else { "Source: Local .cht" }
    };

    let mut actions = vec![
        button(if entry.enabled {
            if zh { "关闭此金手指" } else { "Disable Cheat" }
        } else if zh {
            "启用此金手指"
        } else {
            "Enable Cheat"
        })
        .button_style(ButtonStyle::Filled)
        .key("rag-cheat-modal-toggle")
        .autofocus()
        .fill_width()
        .on_press(OverlayMsg::Cheat(CheatMsg::ToggleFromDetail(idx))),
    ];

    if entry.custom {
        actions.push(
            button(if zh { "编辑" } else { "Edit" })
                .button_style(ButtonStyle::Tonal)
                .key("rag-cheat-modal-edit")
                .fill_width()
                .on_press(OverlayMsg::Cheat(CheatMsg::EditFromDetail(idx))),
        );
        actions.push(
            button(if zh { "删除" } else { "Delete" })
                .button_style(ButtonStyle::Danger)
                .key("rag-cheat-modal-del")
                .fill_width()
                .on_press(OverlayMsg::Cheat(CheatMsg::DeleteFromDetail(idx))),
        );
    } else {
        actions.push(
            button(if zh { "返回列表" } else { "Close" })
                .button_style(ButtonStyle::Tonal)
                .key("rag-cheat-modal-close")
                .fill_width()
                .on_press(OverlayMsg::Cheat(CheatMsg::CloseDetail)),
        );
    }

    let code_box = surface([text(entry.display_code())
        .style(Type::Body)
        .color(rgb(0xFFE19B))
        .wrap()
        .fill_width()])
    .padding(Insets::xy(16.0, 12.0))
    .color(rgb(0x0E121B))
    .radius(12.0)
    .border()
    .fill_width();

    let card = surface([
        row([
            text(entry.desc.clone())
                .style(Type::Title)
                .color(rgb(0xFFE19B))
                .wrap()
                .fill_width(),
            text(engine_tag)
                .style(Type::Caption)
                .color(rgb(0x56C9E8)),
        ])
        .gap(10.0)
        .align(Align::Center)
        .fill_width(),
        text(source_line)
            .style(Type::Caption)
            .role(Role::OnSurfaceVariant)
            .fill_width(),
        code_box,
        row(actions).gap(10.0).fill_width(),
    ])
    .gap(14.0)
    .padding(Insets::all(22.0))
    .color(rgb(0x171C29))
    .radius(18.0)
    .elevation(3)
    .border()
    .width(Size::Fixed(560.0));

    let scrim = Element::new(Widget::Scrim).fill();
    stack([
        scrim,
        column([card])
            .center()
            .fill(),
    ])
    .fill()
    .modal()
    .appear()
    .on_back_hint(
        OverlayMsg::Cheat(CheatMsg::CloseDetail),
        if zh { "返回" } else { "Back" },
    )
}
