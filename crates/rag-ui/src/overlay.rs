//! Native `rayui` L2 translucent right-side museum drawer.
//!
//! Leaves the left viewport gently veiled so the paused 3D HD-2D / Green LCD / Amber / CRT
//! game stays clearly visible and updates **live in real time** as visual settings change.
//! Organized into 4 clean tabs (`Quick`, `Visuals`, `Saves`, `System`) switchable anywhere
//! with `L1`/`R1`, styled in RAG's cohesive warm museum-brass theme (`#EBB854`), with a
//! native Gizlet bottom gamepad hint bar.

use crate::cheats_ui::{apply_cheat_msg, CheatMsg, CheatSubView, CheatsPanelState};
use crate::i18n::UiStrings;
use rag_core::{
    CheatsDb, CoreId, DisplayModeId, EmulatorSession, GbPaletteId, NesPaletteId, R2Action,
    SlotInfo, WswanRotation,
};
use rag_render::{
    aspect_mode_desc, aspect_mode_label, mode_desc_label, mode_short_label, view_preset_label,
};
use rayui::element::{Align, Element, Justify, Size, Trailing, Widget};
use rayui::geom::{Insets, Rect};
use rayui::icons::Icon;
use rayui::images::ImageSource;
use rayui::layout::{layout, LayoutCx};
use rayui::paint::Painter;
use rayui::platform::input::Input as UiInput;
use rayui::platform::status::Status;
use rayui::runtime::Runtime;
use rayui::shell::Strings as ShellStrings;
use rayui::theme::{alpha, rgb, ColorScheme, Density, Role, Theme, Type};
use rayui::widgets::{column, divider, icon, image, list_row, row, spacer, stack, surface, tabs, text};

const TAB_COUNT: usize = 5;
pub const CHEATS_TAB_INDEX: usize = 4;

/// Cohesive warm museum-brass dark theme shared by `Painter` and `OverlayView`.
pub fn rag_theme() -> Theme {
    let mut colors = ColorScheme::dark().with_primary(rgb(0xEBB854));
    colors.background_top = rgb(0x161922);
    colors.background_bottom = rgb(0x0D1017);
    colors.surface = rgb(0x181C28);
    colors.surface_variant = rgb(0x252B3C);
    colors.outline = rgb(0x363F54);
    colors.on_surface = rgb(0xF5F6FA);
    colors.on_surface_variant = rgb(0x9BA4B6);
    colors.faint = rgb(0x697285);
    colors.primary_bright = rgb(0xFFE19B);
    colors.on_primary = rgb(0x181208);
    colors.error = rgb(0xF2686F);
    colors.success = rgb(0x4BD49A);

    let mut theme = Theme::with_colors(colors);
    theme.density = Density {
        margin: 28.0,
        gap: 12.0,
        padding: 18.0,
        row_height: 62.0,
        control_height: 50.0,
        ..Density::compact()
    };
    theme
}

#[derive(Clone, Debug)]
pub enum OverlayMsg {
    SelectTab(usize),
    Resume,
    OpenRewind,
    StartReplay,
    ExportScreenshot,
    ExportReplay,
    SaveSlot(usize),
    LoadSlot(usize),
    CycleDisplayMode(i8),
    CycleAspectMode(i8),
    AdjustDepth(i8),
    SetDepth(f32),
    CycleViewPreset(i8),
    CyclePalette(i8),
    CycleWswanRotation(i8),
    ToggleGhosting,
    CycleBulletSpeed(i8),
    CycleFfSpeed(i8),
    CycleR2Action(i8),
    ToggleRunAhead,
    ToggleRewindRing,
    ToggleAutoResume,
    ToggleCheat(usize),
    Cheat(CheatMsg),
    ResetGame,
    QuitGame,
}

pub struct OverlayView {
    pub rt: Runtime,
    pub theme: Theme,
    pub status: Status,
    pub active_tab: usize,
    pub cheats_panel: CheatsPanelState,
}

impl Default for OverlayView {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayView {
    pub fn new() -> Self {
        Self {
            rt: Runtime::new(),
            theme: rag_theme(),
            status: Status::default(),
            active_tab: 0,
            cheats_panel: CheatsPanelState::new(),
        }
    }

    pub fn set_tab(&mut self, tab: usize) {
        self.active_tab = tab % TAB_COUNT;
    }

    /// Build the declarative `rayui` L2 translucent right-side museum drawer.
    pub fn build_tree(
        &self,
        session: &EmulatorSession,
        s: &UiStrings,
        screen_w: f32,
    ) -> Element<OverlayMsg> {
        let core = session.core_id;
        let tab = self.active_tab % TAB_COUNT;

        // Compact header: warm gold game title + subtle core/playtime tag.
        let header = row([
            icon(Icon::Gamepad, 26.0).role(Role::Primary),
            text(session.rom.stem.clone())
                .style(Type::Title)
                .color(rgb(0xEBB854)),
            spacer().fill_width(),
            text(format!(
                "{} · {}",
                core.system_label(),
                s.format_playtime(session.meta.play_seconds)
            ))
            .style(Type::Caption)
            .role(Role::OnSurfaceVariant),
        ])
        .gap(10.0)
        .align(Align::Center)
        .fill_width();

        let tab_labels = vec![
            s.tab_quick.to_string(),
            s.tab_visuals.to_string(),
            s.tab_saves.to_string(),
            s.tab_system.to_string(),
            s.tab_cheats.to_string(),
        ];
        let tab_bar = tabs(tab_labels, tab, OverlayMsg::SelectTab);

        let tab_rows = match tab {
            0 => build_quick_tab(session, s),
            1 => build_visuals_tab(session, s),
            2 => build_saves_tab(session, s),
            3 => build_system_tab(session, s),
            _ => self.cheats_panel.build_tab_rows(session, s),
        };

        let subview_tag = if tab == CHEATS_TAB_INDEX {
            match self.cheats_panel.subview {
                CheatSubView::Main => "main",
                CheatSubView::Library => "lib",
                CheatSubView::ManualForm { .. } => "form",
            }
        } else {
            "std"
        };

        let body = column(tab_rows)
            .gap(6.0)
            .scroll()
            .key(format!("rag-tab-body-{tab}-{subview_tag}"))
            .fill();

        let drawer_w = (screen_w * 0.62).clamp(520.0, 620.0).min((screen_w - 28.0).max(280.0));
        let drawer = surface([header, tab_bar, body])
            .gap(10.0)
            .padding(Insets { top: 16.0, right: 18.0, bottom: 12.0, left: 18.0 })
            .color(alpha(rgb(0x111520), 0.92))
            .radius(22.0)
            .elevation(3)
            .border()
            .width(Size::Fixed(drawer_w))
            .fill_height();

        let drawer_row = row([spacer().fill_width(), drawer])
            .justify(Justify::End)
            .padding(Insets { top: 14.0, right: 16.0, bottom: 10.0, left: 16.0 })
            .fill();

        let hint_strip = surface([Element::new(Widget::HintBar).fill()])
            .color(alpha(rgb(0x0B0E16), 0.88))
            .radius(0.0)
            .fill_width()
            .height(Size::Fixed(56.0));

        let in_cheat_subview = tab == CHEATS_TAB_INDEX && self.cheats_panel.subview != CheatSubView::Main;
        let mut foreground = column([drawer_row, hint_strip])
            .fill()
            .focus_scope();

        if !in_cheat_subview {
            foreground = foreground.on_page(move |delta| {
                let next = (tab as i64 + delta as i64).rem_euclid(TAB_COUNT as i64) as usize;
                OverlayMsg::SelectTab(next)
            });
        }

        if tab == CHEATS_TAB_INDEX {
            match self.cheats_panel.subview {
                CheatSubView::Main => {
                    foreground = foreground.on_back_hint(
                        OverlayMsg::Resume,
                        if s.zh { "继续" } else { "Resume" },
                    );
                    if !session.cheats.entries.is_empty() {
                        if self.cheats_panel.list_query.is_empty() {
                            foreground = foreground.on_tertiary(
                                OverlayMsg::Cheat(CheatMsg::OpenListFilter),
                                if s.zh { "筛选" } else { "Filter" },
                            );
                        } else {
                            foreground = foreground.on_tertiary(
                                OverlayMsg::Cheat(CheatMsg::ClearListFilter),
                                if s.zh { "清筛选" } else { "Clear" },
                            );
                        }
                        if session.cheats.enabled_count() > 0 {
                            foreground = foreground.on_menu(
                                OverlayMsg::Cheat(CheatMsg::DisableAll),
                                if s.zh { "全关" } else { "All Off" },
                            );
                        }
                    } else if self.cheats_panel.index.as_ref().is_some_and(|i| !i.packs.is_empty()) {
                        foreground = foreground.on_tertiary(
                            OverlayMsg::Cheat(CheatMsg::OpenLibrary),
                            if s.zh { "搜离线库" } else { "Browse DB" },
                        );
                    }
                }
                CheatSubView::Library => {
                    foreground = foreground
                        .on_back_hint(
                            OverlayMsg::Cheat(CheatMsg::CloseSubView),
                            if s.zh { "返回" } else { "Back" },
                        )
                        .on_tertiary(
                            OverlayMsg::Cheat(CheatMsg::OpenLibrarySearch),
                            if s.zh { "搜索" } else { "Search" },
                        )
                        .on_secondary(
                            OverlayMsg::Cheat(CheatMsg::CycleRegion),
                            if s.zh { "切区服" } else { "Region" },
                        );
                }
                CheatSubView::ManualForm { .. } => {
                    foreground = foreground.on_back_hint(
                        OverlayMsg::Cheat(CheatMsg::CloseSubView),
                        if s.zh { "取消" } else { "Cancel" },
                    );
                }
            }
        } else {
            foreground = foreground.on_back_hint(
                OverlayMsg::Resume,
                if s.zh { "继续" } else { "Resume" },
            );
        }

        // Gentle veil over the left live game viewport so live shader/3D changes shine right through!
        let mut layers = vec![
            surface([])
                .color(alpha(rgb(0x06080E), 0.28))
                .radius(0.0)
                .fill(),
            foreground,
        ];
        if tab == CHEATS_TAB_INDEX {
            if let Some(modal) = self.cheats_panel.build_modal(session, s) {
                layers.push(modal);
            }
        }
        stack(layers).fill()
    }

    /// Process input, update layout, and draw the `rayui` overlay on top of the current frame.
    pub fn process_and_draw(
        &mut self,
        painter: &mut Painter,
        session: &EmulatorSession,
        strings: &UiStrings,
        input: &UiInput,
        swap_ab: bool,
        now: f64,
        dt: f32,
    ) -> Vec<OverlayMsg> {
        let screen = Rect::new(0.0, 0.0, painter.w, painter.h);
        let el = self.build_tree(session, strings, painter.w);

        let raw_msgs = {
            let rt = &self.rt;
            let offset = |id| rt.offset(id);
            let mut lcx = LayoutCx { theme: &self.theme, measure: painter, offset: &offset };
            let l = layout(&el, screen, &mut lcx);
            self.rt.process(&l, input, &self.theme, now)
        };

        let mut msgs = Vec::with_capacity(raw_msgs.len());
        let mut tab_changed = false;
        for m in raw_msgs {
            if let OverlayMsg::SelectTab(idx) = m {
                let next = idx % TAB_COUNT;
                if next != self.active_tab {
                    self.active_tab = next;
                    tab_changed = true;
                }
            } else {
                msgs.push(m);
            }
        }

        // Rebuild any newly encountered glyphs cleanly before drawing.
        let _ = painter.fonts.rebuild_if_needed();

        let el_draw = if tab_changed {
            self.build_tree(session, strings, painter.w)
        } else {
            el
        };

        let rt = &self.rt;
        let offset = |id| rt.offset(id);
        let mut lcx = LayoutCx { theme: &self.theme, measure: painter, offset: &offset };
        let l = layout(&el_draw, screen, &mut lcx);
        self.rt.validate_focus(&l, now);
        let _ = self.rt.step(&l, &self.theme, now, dt);
        let shell = if strings.zh { ShellStrings::ZH } else { ShellStrings::EN };
        let hints = self.rt.hints(&l, &shell);
        painter.time = now;
        self.rt.draw(painter, &l, &self.status, &hints, swap_ab, now);
        painter.images.end_frame();
        msgs
    }
}

fn build_quick_tab(session: &EmulatorSession, s: &UiStrings) -> Vec<Element<OverlayMsg>> {
    let rw_secs = (session.rewind.len() as f32 * 0.5).round() as u32;
    let rewind_detail = if rw_secs > 0 {
        if s.zh {
            format!("已缓冲约 {rw_secs} 秒 · 逐帧 / ±5 秒复活")
        } else {
            format!("~{rw_secs}s buffered · frame / ±5s scrub")
        }
    } else {
        s.rewind_empty_detail.to_string()
    };

    vec![
        list_row(s.resume)
            .icon(Icon::Gamepad)
            .role(Role::Primary)
            .key("rag-resume")
            .autofocus()
            .on_press(OverlayMsg::Resume),
        list_row(s.rewind)
            .icon(Icon::Clock)
            .detail(rewind_detail)
            .trailing(Trailing::Chevron)
            .key("rag-rewind")
            .on_press(OverlayMsg::OpenRewind),
        list_row(s.replay_15s)
            .icon(Icon::Restart)
            .detail(s.replay_detail)
            .trailing(Trailing::Chevron)
            .key("rag-replay")
            .on_press(OverlayMsg::StartReplay),
        list_row(s.screenshot)
            .icon(Icon::Star)
            .detail(s.screenshot_detail)
            .trailing(Trailing::Chevron)
            .key("rag-shot")
            .on_press(OverlayMsg::ExportScreenshot),
        divider(),
        list_row(s.reset_game)
            .icon(Icon::Restart)
            .key("rag-reset")
            .on_press(OverlayMsg::ResetGame),
        list_row(s.quit_game)
            .icon(Icon::Power)
            .role(Role::Error)
            .key("rag-quit")
            .on_press(OverlayMsg::QuitGame),
    ]
}

fn build_visuals_tab(session: &EmulatorSession, s: &UiStrings) -> Vec<Element<OverlayMsg>> {
    let core = session.core_id;
    let cfg = &session.config;
    let mode_label = mode_short_label(session.display_mode(), s.zh);
    let mode_desc = mode_desc_label(session.display_mode(), s.zh);
    let aspect_label = aspect_mode_label(cfg.aspect_mode, s.zh);
    let aspect_desc = aspect_mode_desc(cfg.aspect_mode, s.zh);
    let depth_norm = (cfg.hd2d_depth / 1.6).clamp(0.0, 1.0);
    let depth_label = format!("{:.1}×", cfg.hd2d_depth);
    let view_label = view_preset_label(cfg.hd2d_view, s.zh);
    let pal_label = match core {
        CoreId::Nestopia => nes_pal_label(cfg.nes_palette, s.zh),
        CoreId::Gambatte => gb_pal_label(cfg.gb_palette, s.zh),
        CoreId::Mgba => if s.zh { "GBA 原机校色" } else { "GBA Color Matrix" },
        _ => if s.zh { "原机调色板" } else { "Native Palette" },
    };

    let mut rows = vec![
        list_row(s.display_mode)
            .icon(Icon::Star)
            .detail(mode_desc)
            .trailing(Trailing::Choice(mode_label.to_string()))
            .key("rag-display-mode")
            .autofocus()
            .on_press(OverlayMsg::CycleDisplayMode(1))
            .on_adjust(OverlayMsg::CycleDisplayMode),
        list_row(s.aspect_mode)
            .icon(Icon::Grid)
            .detail(aspect_desc)
            .trailing(Trailing::Choice(aspect_label.to_string()))
            .key("rag-aspect-mode")
            .on_press(OverlayMsg::CycleAspectMode(1))
            .on_adjust(OverlayMsg::CycleAspectMode),
    ];

    if core.supports_hd2d_layers() {
        rows.push(
            list_row(s.hd2d_view)
                .icon(Icon::Grid)
                .detail(s.hd2d_view_detail)
                .trailing(Trailing::Choice(view_label.to_string()))
                .key("rag-hd2d-view")
                .on_press(OverlayMsg::CycleViewPreset(1))
                .on_adjust(OverlayMsg::CycleViewPreset),
        );
        rows.push(
            list_row(s.hd2d_depth)
                .icon(Icon::Sun)
                .detail(s.hd2d_depth_detail)
                .trailing(Trailing::Slider(depth_norm, Some(depth_label)))
                .key("rag-hd2d-depth")
                .on_change(OverlayMsg::SetDepth, 0.125),
        );
    }

    if matches!(core, CoreId::Nestopia | CoreId::Gambatte) {
        rows.push(
            list_row(s.palette)
                .icon(Icon::Chip)
                .trailing(Trailing::Choice(pal_label.to_string()))
                .key("rag-palette")
                .on_press(OverlayMsg::CyclePalette(1))
                .on_adjust(OverlayMsg::CyclePalette),
        );
    }

    if core == CoreId::BeetleWswan {
        let rot_label = wswan_rot_label(cfg.wswan_rotation, s.zh);
        rows.push(
            list_row(s.wswan_rotation)
                .icon(Icon::Restart)
                .detail(s.wswan_rotation_detail)
                .trailing(Trailing::Choice(rot_label.to_string()))
                .key("rag-wswan-rotation")
                .on_press(OverlayMsg::CycleWswanRotation(1))
                .on_adjust(OverlayMsg::CycleWswanRotation),
        );
    }

    rows.push(
        list_row(s.lcd_ghosting)
            .icon(Icon::Clock)
            .detail(s.ghosting_detail)
            .trailing(Trailing::Switch(cfg.lcd_ghosting))
            .key("rag-ghosting")
            .on_press(OverlayMsg::ToggleGhosting),
    );
    rows
}

fn build_saves_tab(session: &EmulatorSession, s: &UiStrings) -> Vec<Element<OverlayMsg>> {
    let slots = session.store.all_slots();
    let mut rows: Vec<Element<OverlayMsg>> = Vec::new();

    // Compact gallery of real saved slot thumbnails (only shown when PNG screenshots exist;
    // avoids empty placeholder spotlight blobs!).
    let thumbs: Vec<Element<OverlayMsg>> = slots
        .iter()
        .take(5)
        .filter(|sl| sl.exists && sl.thumb_path.is_file())
        .take(4)
        .map(|sl| {
            let tag = if sl.slot == 0 {
                "AUTO".to_string()
            } else {
                format!("#{}", sl.slot)
            };
            column([
                image(ImageSource::File(sl.thumb_path.clone()))
                    .aspect(4.0 / 3.0)
                    .radius(10.0),
                text(tag)
                    .style(Type::Caption)
                    .role(Role::OnSurfaceVariant)
                    .text_align(Align::Center),
            ])
            .gap(4.0)
            .align(Align::Center)
            .width(Size::Fixed(118.0))
        })
        .collect();
    if !thumbs.is_empty() {
        rows.push(
            row(thumbs)
                .gap(10.0)
                .padding(Insets { top: 2.0, right: 4.0, bottom: 6.0, left: 4.0 })
                .fill_width(),
        );
        rows.push(divider());
    }

    for (idx, slot) in slots.iter().take(5).enumerate() {
        rows.push(build_slot_row(slot, s, idx == 0));
    }
    rows.push(divider());
    rows.push(
        list_row(s.export_replay)
            .icon(Icon::Restart)
            .detail(s.export_replay_detail)
            .trailing(Trailing::Chevron)
            .key("rag-export-rgr")
            .on_press(OverlayMsg::ExportReplay),
    );
    rows
}

fn build_slot_row(slot: &SlotInfo, s: &UiStrings, first: bool) -> Element<OverlayMsg> {
    let title = if slot.slot == 0 {
        s.slot_auto.to_string()
    } else if s.zh {
        format!("即时存档槽 {}", slot.slot)
    } else {
        format!("Save Slot {}", slot.slot)
    };
    let detail = if slot.slot == 0 {
        if slot.exists { s.slot_auto_ready } else { s.slot_auto_empty }
    } else if slot.exists {
        s.slot_saved_detail
    } else {
        s.slot_empty_detail
    };
    let tag = if slot.exists { s.slot_saved_tag } else { s.slot_empty };

    let mut r = list_row(title)
        .icon(if slot.slot == 0 { Icon::Clock } else { Icon::Storage })
        .detail(detail)
        .trailing(Trailing::Value(tag.to_string()))
        .key(format!("rag-slot-{}", slot.slot));

    if slot.exists {
        r = r.role(Role::Primary);
    }
    if first {
        r = r.autofocus();
    }

    if slot.slot == 0 {
        r.on_press_hint(OverlayMsg::LoadSlot(0), s.load_btn)
    } else {
        r.on_press_hint(OverlayMsg::SaveSlot(slot.slot), s.save_btn)
            .on_secondary(OverlayMsg::LoadSlot(slot.slot), s.load_btn)
    }
}

fn build_system_tab(session: &EmulatorSession, s: &UiStrings) -> Vec<Element<OverlayMsg>> {
    let core = session.core_id;
    let cfg = &session.config;
    let mut rows = vec![
        list_row(s.r2_action)
            .icon(Icon::Bolt)
            .detail(s.r2_detail)
            .trailing(Trailing::Choice(r2_label(cfg.r2_action, s.zh).to_string()))
            .key("rag-r2-action")
            .autofocus()
            .on_press(OverlayMsg::CycleR2Action(1))
            .on_adjust(OverlayMsg::CycleR2Action),
        list_row(s.bullet_speed)
            .icon(Icon::Clock)
            .detail(s.bullet_detail)
            .trailing(Trailing::Choice(format!("{:.2}×", cfg.bullet_speed)))
            .key("rag-bullet-speed")
            .on_press(OverlayMsg::CycleBulletSpeed(1))
            .on_adjust(OverlayMsg::CycleBulletSpeed),
        list_row(s.ff_speed)
            .icon(Icon::Bolt)
            .trailing(Trailing::Choice(format!("{:.0}×", cfg.fast_forward_speed)))
            .key("rag-ff-speed")
            .on_press(OverlayMsg::CycleFfSpeed(1))
            .on_adjust(OverlayMsg::CycleFfSpeed),
    ];

    if matches!(core, CoreId::Nestopia | CoreId::Gambatte) {
        rows.push(
            list_row(s.run_ahead)
                .icon(Icon::Chip)
                .detail(s.run_ahead_detail)
                .trailing(Trailing::Switch(cfg.run_ahead))
                .key("rag-run-ahead")
                .on_press(OverlayMsg::ToggleRunAhead),
        );
    }

    rows.push(
        list_row(s.rewind_ring)
            .icon(Icon::Storage)
            .detail(s.rewind_ring_detail)
            .trailing(Trailing::Switch(cfg.rewind_enabled))
            .key("rag-rewind-ring")
            .on_press(OverlayMsg::ToggleRewindRing),
    );
    rows.push(
        list_row(s.auto_resume)
            .icon(Icon::Check)
            .detail(s.auto_resume_detail)
            .trailing(Trailing::Switch(cfg.auto_resume))
            .key("rag-auto-resume")
            .on_press(OverlayMsg::ToggleAutoResume),
    );
    rows
}

fn gb_pal_label(p: GbPaletteId, zh: bool) -> &'static str {
    match (p, zh) {
        (GbPaletteId::DmgGreen, true) => "DMG 经典绿",
        (GbPaletteId::DmgGreen, false) => "DMG Green",
        (GbPaletteId::PocketOlive, true) => "Pocket 橄榄灰",
        (GbPaletteId::PocketOlive, false) => "Pocket Olive",
        (GbPaletteId::GbLightCyan, true) => "GB Light 背光青",
        (GbPaletteId::GbLightCyan, false) => "GB Light Cyan",
        (GbPaletteId::ClassicGray, true) => "纯净灰度",
        (GbPaletteId::ClassicGray, false) => "Classic Gray",
    }
}

fn nes_pal_label(p: NesPaletteId, zh: bool) -> &'static str {
    match (p, zh) {
        (NesPaletteId::Canonical, true) => "NTSC 经典标准",
        (NesPaletteId::Canonical, false) => "NTSC Canonical",
        (NesPaletteId::Consumer, true) => "电视 NTSC 暖色",
        (NesPaletteId::Consumer, false) => "Consumer NTSC",
        (NesPaletteId::PvmRgb, true) => "PVM 彩监 RGB",
        (NesPaletteId::PvmRgb, false) => "PVM RGB",
        (NesPaletteId::SonyCxa, true) => "Sony CXA2025AS",
        (NesPaletteId::SonyCxa, false) => "Sony CXA2025AS",
    }
}

fn r2_label(a: R2Action, zh: bool) -> &'static str {
    match (a, zh) {
        (R2Action::FastForward, true) => "快进",
        (R2Action::FastForward, false) => "Fast Forward",
        (R2Action::BulletTime, true) => "子弹时间",
        (R2Action::BulletTime, false) => "Bullet Time",
        (R2Action::Rewind, true) => "时光回溯",
        (R2Action::Rewind, false) => "Rewind",
    }
}

fn wswan_rot_label(r: WswanRotation, zh: bool) -> &'static str {
    match (r, zh) {
        (WswanRotation::Manual, true) => "手动 (Select)",
        (WswanRotation::Manual, false) => "Manual (Select)",
        (WswanRotation::Landscape, true) => "横屏锁定",
        (WswanRotation::Landscape, false) => "Landscape",
        (WswanRotation::Portrait, true) => "竖屏锁定",
        (WswanRotation::Portrait, false) => "Portrait",
    }
}

/// Apply an `OverlayMsg` to the active `EmulatorSession`. Returns `Some(toast_text)` on feedback,
/// and sets `*want_quit = true` when the user chooses Quit.
pub fn apply_overlay_msg(
    msg: OverlayMsg,
    session: &mut EmulatorSession,
    s: &UiStrings,
    want_quit: &mut bool,
) -> Option<String> {
    let mut dummy = CheatsPanelState::new();
    apply_overlay_msg_with_cheats(msg, session, &mut dummy, None, s, want_quit)
}

/// Full overlay message handler including the dedicated `Cheats` tab state machine and `CheatsDb`.
pub fn apply_overlay_msg_with_cheats(
    msg: OverlayMsg,
    session: &mut EmulatorSession,
    cheats_panel: &mut CheatsPanelState,
    cheats_db: Option<&CheatsDb>,
    s: &UiStrings,
    want_quit: &mut bool,
) -> Option<String> {
    match msg {
        OverlayMsg::SelectTab(_) => None,
        OverlayMsg::Resume => {
            session.mode = rag_core::PlayMode::Live;
            None
        }
        OverlayMsg::OpenRewind => {
            if session.enter_rewind() {
                None
            } else {
                Some(if s.zh { "回溯缓冲尚未积累历史帧" } else { "Rewind buffer empty" }.into())
            }
        }
        OverlayMsg::StartReplay => {
            if session.start_highlight_replay(15, 0.5) {
                None
            } else {
                Some(if s.zh { "尚无足够回放记录" } else { "Not enough replay history" }.into())
            }
        }
        OverlayMsg::ExportScreenshot => match session.export_screenshot() {
            Ok(p) => Some(if s.zh {
                format!("已保存截图: {}", p.file_name().unwrap_or_default().to_string_lossy())
            } else {
                format!("Saved screenshot: {}", p.file_name().unwrap_or_default().to_string_lossy())
            }),
            Err(e) => Some(e),
        },
        OverlayMsg::ExportReplay => match session.export_replay() {
            Ok(p) => Some(if s.zh {
                format!("已导出回放: {}", p.file_name().unwrap_or_default().to_string_lossy())
            } else {
                format!("Exported replay: {}", p.file_name().unwrap_or_default().to_string_lossy())
            }),
            Err(e) => Some(e),
        },
        OverlayMsg::SaveSlot(slot) => match session.save_slot(slot) {
            Ok(()) => Some(if s.zh { format!("已保存到槽位 {slot}") } else { format!("Saved to Slot {slot}") }),
            Err(e) => Some(e),
        },
        OverlayMsg::LoadSlot(slot) => match session.load_slot(slot) {
            Ok(()) => {
                session.mode = rag_core::PlayMode::Live;
                Some(if s.zh { format!("已读取槽位 {slot}") } else { format!("Loaded Slot {slot}") })
            }
            Err(e) => Some(e),
        },
        OverlayMsg::CycleDisplayMode(dir) => {
            let list = DisplayModeId::modes_for(session.core_id);
            let cur = list.iter().position(|&m| m == session.display_mode()).unwrap_or(0);
            let next = if dir < 0 {
                (cur + list.len() - 1) % list.len()
            } else {
                (cur + 1) % list.len()
            };
            let m = list[next];
            session.set_display_mode(m);
            Some(mode_short_label(m, s.zh).to_string())
        }
        OverlayMsg::CycleAspectMode(dir) => {
            session.config.aspect_mode = session.config.aspect_mode.cycle(dir);
            let _ = session.store.save_config(&session.config);
            let label = aspect_mode_label(session.config.aspect_mode, s.zh);
            Some(if s.zh { format!("画面比例：{label}") } else { format!("Aspect: {label}") })
        }
        OverlayMsg::AdjustDepth(dir) => {
            session.config.hd2d_depth = (session.config.hd2d_depth + dir as f32 * 0.2).clamp(0.0, 1.6);
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::SetDepth(norm) => {
            let stepped = ((norm.clamp(0.0, 1.0) * 1.6) * 5.0).round() / 5.0;
            session.config.hd2d_depth = stepped.clamp(0.0, 1.6);
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleViewPreset(dir) => {
            session.config.hd2d_view = session.config.hd2d_view.cycle(dir);
            let _ = session.store.save_config(&session.config);
            let label = view_preset_label(session.config.hd2d_view, s.zh);
            Some(if s.zh { format!("视角：{label}") } else { format!("View: {label}") })
        }
        OverlayMsg::CyclePalette(dir) => {
            match session.core_id {
                CoreId::Nestopia => {
                    let all = NesPaletteId::ALL;
                    let cur = all.iter().position(|&p| p == session.config.nes_palette).unwrap_or(0);
                    let next = if dir < 0 { (cur + all.len() - 1) % all.len() } else { (cur + 1) % all.len() };
                    session.config.nes_palette = all[next];
                    session.apply_palette_vars();
                }
                CoreId::Gambatte => {
                    let all = GbPaletteId::ALL;
                    let cur = all.iter().position(|&p| p == session.config.gb_palette).unwrap_or(0);
                    let next = if dir < 0 { (cur + all.len() - 1) % all.len() } else { (cur + 1) % all.len() };
                    session.config.gb_palette = all[next];
                }
                _ => {}
            }
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleWswanRotation(dir) => {
            session.config.wswan_rotation = session.config.wswan_rotation.cycle(dir);
            session.apply_wswan_rotation();
            let _ = session.store.save_config(&session.config);
            let label = wswan_rot_label(session.config.wswan_rotation, s.zh);
            Some(if s.zh { format!("屏幕方向：{label}") } else { format!("Orientation: {label}") })
        }
        OverlayMsg::ToggleGhosting => {
            session.config.lcd_ghosting = !session.config.lcd_ghosting;
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleBulletSpeed(dir) => {
            const SPEEDS: [f32; 3] = [0.50, 0.35, 0.25];
            let i = SPEEDS
                .iter()
                .position(|&x| (x - session.config.bullet_speed).abs() < 0.03)
                .unwrap_or(1);
            let next = if dir < 0 { (i + SPEEDS.len() - 1) % SPEEDS.len() } else { (i + 1) % SPEEDS.len() };
            session.config.bullet_speed = SPEEDS[next];
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleFfSpeed(dir) => {
            const SPEEDS: [f32; 3] = [2.0, 3.0, 4.0];
            let i = SPEEDS
                .iter()
                .position(|&x| (x - session.config.fast_forward_speed).abs() < 0.2)
                .unwrap_or(1);
            let next = if dir < 0 { (i + SPEEDS.len() - 1) % SPEEDS.len() } else { (i + 1) % SPEEDS.len() };
            session.config.fast_forward_speed = SPEEDS[next];
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleR2Action(dir) => {
            const ALL: [R2Action; 3] = [R2Action::FastForward, R2Action::BulletTime, R2Action::Rewind];
            let i = ALL.iter().position(|&x| x == session.config.r2_action).unwrap_or(0);
            let next = if dir < 0 { (i + ALL.len() - 1) % ALL.len() } else { (i + 1) % ALL.len() };
            session.config.r2_action = ALL[next];
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::ToggleRunAhead => {
            session.config.run_ahead = !session.config.run_ahead;
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::ToggleRewindRing => {
            session.config.rewind_enabled = !session.config.rewind_enabled;
            if !session.config.rewind_enabled {
                session.rewind.clear();
            }
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::ToggleAutoResume => {
            session.config.auto_resume = !session.config.auto_resume;
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::ToggleCheat(idx) => {
            match session.toggle_cheat(idx) {
                Some(true) => Some(if s.zh { "已开启金手指" } else { "Cheat enabled" }.into()),
                Some(false) => Some(if s.zh { "已关闭金手指" } else { "Cheat disabled" }.into()),
                None => Some(if s.zh { "当前核心不支持此条金手指" } else { "Unsupported on this core" }.into()),
            }
        }
        OverlayMsg::Cheat(cmsg) => apply_cheat_msg(cmsg, cheats_panel, session, cheats_db, s),
        OverlayMsg::ResetGame => {
            session.core.reset();
            session.rewind.clear();
            session.replay_rec.clear();
            session.mode = rag_core::PlayMode::Live;
            Some(if s.zh { "已重置游戏" } else { "Game reset" }.into())
        }
        OverlayMsg::QuitGame => {
            *want_quit = true;
            None
        }
    }
}
