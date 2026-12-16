//! Native `rayui` L2 pause & configuration overlay.
//!
//! Uses `rayui`'s declarative widget tree (`column`, `row`, `button`, `list_row`, `section`,
//! `image`), focus navigation, and `Painter` over a dark translucent scrim so the paused game
//! stays visible behind the menu with zero RGUI heritage.

use crate::i18n::UiStrings;
use rag_core::{CoreId, DisplayModeId, EmulatorSession, GbPaletteId, NesPaletteId, R2Action, SlotInfo};
use rag_render::{mode_short_label, view_preset_label};
use rayui::element::{Align, ButtonStyle, Element, Size, Trailing};
use rayui::geom::{Insets, Rect};
use rayui::images::ImageSource;
use rayui::layout::{layout, LayoutCx};
use rayui::paint::Painter;
use rayui::platform::input::Input as UiInput;
use rayui::platform::status::Status;
use rayui::runtime::Runtime;
use rayui::shell::Strings as ShellStrings;
use rayui::theme::{alpha, rgb, Role, Theme, Type};
use rayui::widgets::{button, column, list_row, row, section, spacer, stack, surface, text, tile};

#[derive(Clone, Debug)]
pub enum OverlayMsg {
    Resume,
    OpenRewind,
    StartReplay,
    ExportScreenshot,
    ExportReplay,
    SaveSlot(usize),
    LoadSlot(usize),
    CycleDisplayMode(i8),
    AdjustDepth(i8),
    CycleViewPreset(i8),
    CyclePalette(i8),
    ToggleGhosting,
    CycleBulletSpeed(i8),
    CycleFfSpeed(i8),
    CycleR2Action(i8),
    ToggleRunAhead,
    ToggleRewindRing,
    ToggleAutoResume,
    ToggleCheat(usize),
    ResetGame,
    QuitGame,
}

pub struct OverlayView {
    pub rt: Runtime,
    pub theme: Theme,
    pub shell_strings: ShellStrings,
    pub status: Status,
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
            theme: Theme::default(),
            shell_strings: ShellStrings::current(),
            status: Status::default(),
        }
    }

    /// Build the declarative `rayui` L2 overlay tree from live session state.
    pub fn build_tree(&self, session: &EmulatorSession, s: &UiStrings) -> Element<OverlayMsg> {
        let core = session.core_id;
        let cfg = &session.config;
        let slots = session.store.all_slots();

        let header = row([
            column([
                text(format!("RAG · {}", session.rom.stem))
                    .style(Type::Title)
                    .color(rgb(0xEBB854)),
                text(format!(
                    "{} ({}) · {}",
                    core.system_label(),
                    core.canonical_name(),
                    s.format_playtime(session.meta.play_seconds)
                ))
                .style(Type::Caption)
                .role(Role::OnSurfaceVariant),
            ])
            .gap(2.0),
            spacer().fill_width(),
            button(s.resume)
                .key("rag-resume")
                .autofocus()
                .on_press(OverlayMsg::Resume),
        ])
        .align(Align::Center)
        .fill_width();

        // Quick Action Row
        let quick_actions = row([
            button(s.rewind)
                .key("rag-rewind")
                .button_style(ButtonStyle::Tonal)
                .on_press(OverlayMsg::OpenRewind),
            button(s.replay_15s)
                .key("rag-replay")
                .button_style(ButtonStyle::Tonal)
                .on_press(OverlayMsg::StartReplay),
            button(s.screenshot)
                .key("rag-shot")
                .button_style(ButtonStyle::Tonal)
                .on_press(OverlayMsg::ExportScreenshot),
            button(s.export_replay)
                .key("rag-export-rgr")
                .button_style(ButtonStyle::Tonal)
                .on_press(OverlayMsg::ExportReplay),
        ])
        .gap(10.0)
        .fill_width();

        // 4 Manual Screenshot Save Slots + Auto slot indicator
        let slot_cards: Vec<Element<OverlayMsg>> = slots
            .iter()
            .take(5)
            .map(|slot| build_slot_card(slot, s))
            .collect();
        let slots_row = row(slot_cards).gap(10.0).fill_width();

        // Display & HD-2D section
        let mode_label = mode_short_label(cfg.display_mode, s.zh);
        let depth_label = format!("{:.1}×", cfg.hd2d_depth);
        let view_label = view_preset_label(cfg.hd2d_view, s.zh);
        let pal_label = match core {
            CoreId::Nestopia => nes_pal_label(cfg.nes_palette, s.zh),
            CoreId::Gambatte => gb_pal_label(cfg.gb_palette, s.zh),
            CoreId::Mgba => if s.zh { "GBA 原机校色" } else { "GBA Color Matrix" },
        };

        let mut rows: Vec<Element<OverlayMsg>> = vec![
            section(s.save_slots),
            slots_row,
            section(s.display_section),
            list_row(s.display_mode)
                .key("rag-display-mode")
                .trailing(Trailing::Choice(mode_label.to_string()))
                .on_press(OverlayMsg::CycleDisplayMode(1))
                .on_adjust(OverlayMsg::CycleDisplayMode),
            list_row(s.hd2d_depth)
                .key("rag-hd2d-depth")
                .trailing(Trailing::Choice(depth_label))
                .on_press(OverlayMsg::AdjustDepth(1))
                .on_adjust(OverlayMsg::AdjustDepth),
            list_row(s.hd2d_view)
                .key("rag-hd2d-view")
                .trailing(Trailing::Choice(view_label.to_string()))
                .on_press(OverlayMsg::CycleViewPreset(1))
                .on_adjust(OverlayMsg::CycleViewPreset),
        ];

        if core != CoreId::Mgba {
            rows.push(
                list_row(s.palette)
                    .key("rag-palette")
                    .trailing(Trailing::Choice(pal_label.to_string()))
                    .on_press(OverlayMsg::CyclePalette(1))
                    .on_adjust(OverlayMsg::CyclePalette),
            );
        }

        rows.push(
            list_row(s.lcd_ghosting)
                .key("rag-ghosting")
                .trailing(Trailing::Switch(cfg.lcd_ghosting))
                .on_press(OverlayMsg::ToggleGhosting),
        );

        // Gameplay & Time Control section
        rows.push(section(s.gameplay_section));
        rows.push(
            list_row(s.bullet_speed)
                .key("rag-bullet-speed")
                .trailing(Trailing::Choice(format!("{:.2}×", cfg.bullet_speed)))
                .on_press(OverlayMsg::CycleBulletSpeed(1))
                .on_adjust(OverlayMsg::CycleBulletSpeed),
        );
        rows.push(
            list_row(s.ff_speed)
                .key("rag-ff-speed")
                .trailing(Trailing::Choice(format!("{:.0}×", cfg.fast_forward_speed)))
                .on_press(OverlayMsg::CycleFfSpeed(1))
                .on_adjust(OverlayMsg::CycleFfSpeed),
        );
        rows.push(
            list_row(s.r2_action)
                .key("rag-r2-action")
                .trailing(Trailing::Choice(r2_label(cfg.r2_action, s.zh).to_string()))
                .on_press(OverlayMsg::CycleR2Action(1))
                .on_adjust(OverlayMsg::CycleR2Action),
        );
        if matches!(core, CoreId::Nestopia | CoreId::Gambatte) {
            rows.push(
                list_row(s.run_ahead)
                    .key("rag-run-ahead")
                    .trailing(Trailing::Switch(cfg.run_ahead))
                    .on_press(OverlayMsg::ToggleRunAhead),
            );
        }
        rows.push(
            list_row(s.rewind_ring)
                .key("rag-rewind-ring")
                .trailing(Trailing::Switch(cfg.rewind_enabled))
                .on_press(OverlayMsg::ToggleRewindRing),
        );
        rows.push(
            list_row(s.auto_resume)
                .key("rag-auto-resume")
                .trailing(Trailing::Switch(cfg.auto_resume))
                .on_press(OverlayMsg::ToggleAutoResume),
        );

        // Cheats section
        rows.push(section(s.cheats_section));
        if session.cheats.entries.is_empty() {
            rows.push(
                text(s.no_cheats)
                    .style(Type::Caption)
                    .role(Role::OnSurfaceVariant),
            );
        } else {
            for (idx, cheat) in session.cheats.entries.iter().enumerate() {
                rows.push(
                    list_row(cheat.desc.clone())
                        .key(format!("rag-cheat-{idx}"))
                        .detail(cheat.code.clone())
                        .trailing(Trailing::Switch(cheat.enabled))
                        .on_press(OverlayMsg::ToggleCheat(idx)),
                );
            }
        }

        let footer = row([
            button(s.reset_game)
                .key("rag-reset")
                .button_style(ButtonStyle::Tonal)
                .on_press(OverlayMsg::ResetGame),
            spacer().fill_width(),
            button(s.quit_game)
                .key("rag-quit")
                .button_style(ButtonStyle::Danger)
                .on_press(OverlayMsg::QuitGame),
        ])
        .fill_width();

        let body = column(rows).gap(8.0).scroll().key("rag-menu-scroll").fill();

        let panel = surface([header, quick_actions, body, footer])
            .gap(12.0)
            .padding(Insets::all(18.0))
            .color(alpha(rgb(0x131722), 0.94))
            .radius(18.0)
            .elevation(2)
            .border()
            .fill()
            .max_width(880.0)
            .max_height(672.0)
            .focus_scope()
            .on_back(OverlayMsg::Resume);

        stack([
            surface([])
                .color(alpha(rgb(0x07090F), 0.68))
                .radius(0.0)
                .fill(),
            column([panel])
                .padding(Insets::all(16.0))
                .center()
                .fill(),
        ])
        .fill()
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
        let el = self.build_tree(session, strings);

        let msgs = {
            let rt = &self.rt;
            let offset = |id| rt.offset(id);
            let mut lcx = LayoutCx { theme: &self.theme, measure: painter, offset: &offset };
            let l = layout(&el, screen, &mut lcx);
            self.rt.process(&l, input, &self.theme, now)
        };

        // Rebuild any newly encountered glyphs cleanly before drawing.
        let _ = painter.fonts.rebuild_if_needed();

        let rt = &self.rt;
        let offset = |id| rt.offset(id);
        let mut lcx = LayoutCx { theme: &self.theme, measure: painter, offset: &offset };
        let l = layout(&el, screen, &mut lcx);
        self.rt.validate_focus(&l, now);
        let _ = self.rt.step(&l, &self.theme, now, dt);
        let hints = self.rt.hints(&l, &self.shell_strings);
        painter.time = now;
        self.rt.draw(painter, &l, &self.status, &hints, swap_ab, now);
        painter.images.end_frame();
        msgs
    }
}

fn build_slot_card(slot: &SlotInfo, s: &UiStrings) -> Element<OverlayMsg> {
    let title = if slot.slot == 0 {
        s.slot_auto.to_string()
    } else {
        format!("SLOT {}", slot.slot)
    };
    let status = if slot.exists {
        if s.zh { "已存" } else { "Saved" }
    } else {
        s.slot_empty
    };
    let accent = if slot.slot == 0 {
        rgb(0x2F4C7A)
    } else if slot.exists {
        rgb(0x264D3E)
    } else {
        rgb(0x232938)
    };

    let mut card = tile(title, accent)
        .detail(status)
        .height(Size::Fixed(136.0))
        .key(format!("rag-slot-{}", slot.slot));

    if slot.exists && slot.thumb_path.is_file() {
        card = card.image(ImageSource::File(slot.thumb_path.clone()));
    }

    if slot.slot == 0 {
        // AUTO slot: press A to load auto-resume state.
        card.on_press_hint(OverlayMsg::LoadSlot(0), if s.zh { "读取" } else { "Load" })
    } else {
        // Manual slots 1..4: press A to save, X (Secondary) to load!
        card.on_press_hint(OverlayMsg::SaveSlot(slot.slot), if s.zh { "保存" } else { "Save" })
            .on_secondary(OverlayMsg::LoadSlot(slot.slot), if s.zh { "读取" } else { "Load" })
    }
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

/// Apply an `OverlayMsg` to the active `EmulatorSession`. Returns `Some(toast_text)` on feedback,
/// and sets `*want_quit = true` when the user chooses Quit.
pub fn apply_overlay_msg(
    msg: OverlayMsg,
    session: &mut EmulatorSession,
    s: &UiStrings,
    want_quit: &mut bool,
) -> Option<String> {
    match msg {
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
            let cur = list.iter().position(|&m| m == session.config.display_mode).unwrap_or(0);
            let next = if dir < 0 {
                (cur + list.len() - 1) % list.len()
            } else {
                (cur + 1) % list.len()
            };
            let m = list[next];
            session.set_display_mode(m);
            Some(mode_short_label(m, s.zh).to_string())
        }
        OverlayMsg::AdjustDepth(dir) => {
            session.config.hd2d_depth = (session.config.hd2d_depth + dir as f32 * 0.2).clamp(0.0, 1.6);
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleViewPreset(dir) => {
            session.config.hd2d_view = session.config.hd2d_view.cycle(dir);
            let _ = session.store.save_config(&session.config);
            let label = view_preset_label(session.config.hd2d_view, s.zh);
            Some(if s.zh { format!("视角：{label}") } else { format!("View: {label}") })
        }
        OverlayMsg::CyclePalette(_dir) => {
            match session.core_id {
                CoreId::Nestopia => {
                    session.config.nes_palette = session.config.nes_palette.next();
                    session.apply_palette_vars();
                }
                CoreId::Gambatte => {
                    session.config.gb_palette = session.config.gb_palette.next();
                }
                CoreId::Mgba => {}
            }
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::ToggleGhosting => {
            session.config.lcd_ghosting = !session.config.lcd_ghosting;
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleBulletSpeed(_dir) => {
            const SPEEDS: [f32; 3] = [0.50, 0.35, 0.25];
            let i = SPEEDS
                .iter()
                .position(|&x| (x - session.config.bullet_speed).abs() < 0.03)
                .unwrap_or(1);
            session.config.bullet_speed = SPEEDS[(i + 1) % SPEEDS.len()];
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleFfSpeed(_dir) => {
            const SPEEDS: [f32; 3] = [2.0, 3.0, 4.0];
            let i = SPEEDS
                .iter()
                .position(|&x| (x - session.config.fast_forward_speed).abs() < 0.2)
                .unwrap_or(1);
            session.config.fast_forward_speed = SPEEDS[(i + 1) % SPEEDS.len()];
            let _ = session.store.save_config(&session.config);
            None
        }
        OverlayMsg::CycleR2Action(_dir) => {
            session.config.r2_action = session.config.r2_action.next();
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
            session.toggle_cheat(idx);
            None
        }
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
