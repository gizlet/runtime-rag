//! Bilingual zh-CN / en UI strings driven by `GIZLET_LANG`.

#[derive(Clone, Copy, Debug)]
pub struct UiStrings {
    pub zh: bool,
    pub resume: &'static str,
    pub rewind: &'static str,
    pub replay_15s: &'static str,
    pub screenshot: &'static str,
    pub export_replay: &'static str,
    pub reset_game: &'static str,
    pub quit_game: &'static str,
    pub save_slots: &'static str,
    pub slot_auto: &'static str,
    pub slot_empty: &'static str,
    pub save_btn: &'static str,
    pub load_btn: &'static str,
    pub display_section: &'static str,
    pub display_mode: &'static str,
    pub hd2d_depth: &'static str,
    pub hd2d_view: &'static str,
    pub palette: &'static str,
    pub lcd_ghosting: &'static str,
    pub gameplay_section: &'static str,
    pub bullet_speed: &'static str,
    pub ff_speed: &'static str,
    pub r2_action: &'static str,
    pub run_ahead: &'static str,
    pub rewind_ring: &'static str,
    pub auto_resume: &'static str,
    pub cheats_section: &'static str,
    pub no_cheats: &'static str,
    pub rewind_title: &'static str,
    pub replay_banner: &'static str,
    pub bullet_pill: &'static str,
    pub ff_pill: &'static str,
    pub exit_hold: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub played_prefix: &'static str,
}

impl UiStrings {
    pub fn from_env() -> Self {
        let lang = std::env::var("GIZLET_LANG").unwrap_or_default();
        let zh = !lang.to_ascii_lowercase().starts_with("en");
        if zh { Self::ZH } else { Self::EN }
    }

    pub const ZH: Self = Self {
        zh: true,
        resume: "继续游玩",
        rewind: "时光回溯轴",
        replay_15s: "精彩回放 (15s)",
        screenshot: "保存截图",
        export_replay: "导出回放",
        reset_game: "重启游戏",
        quit_game: "保存并退出",
        save_slots: "即时存档槽（A 存 · X 读 · 退出自动存 AUTO）",
        slot_auto: "自动档",
        slot_empty: "空槽位",
        save_btn: "存",
        load_btn: "读",
        display_section: "画面与 HD-2D 立体剧场",
        display_mode: "显示模式（Select+R1 快切）",
        hd2d_depth: "HD-2D 层间景深",
        hd2d_view: "HD-2D 3D 视角（L1/R1）",
        palette: "机种调色板",
        lcd_ghosting: "LCD 残影帧混合",
        gameplay_section: "时间操控与延迟",
        bullet_speed: "子弹时间倍率 (WSOLA)",
        ff_speed: "快进倍率",
        r2_action: "R2 快捷键",
        run_ahead: "1 帧 Run-Ahead 降延迟",
        rewind_ring: "时光回溯缓冲 (32 MiB)",
        auto_resume: "退出自动续玩 (auto.state)",
        cheats_section: "金手指 (/save/cheats)",
        no_cheats: "未加载 .cht 金手指文件",
        rewind_title: "时光回溯",
        replay_banner: "↺ 精彩回放 · A 接管续打 · X 切 0.5×/1× · B 退出",
        bullet_pill: "● BULLET TIME",
        ff_pill: "▶▶ FAST FORWARD",
        exit_hold: "按住 Select+Start 退出",
        on: "开",
        off: "关",
        played_prefix: "已游玩",
    };

    pub const EN: Self = Self {
        zh: false,
        resume: "Resume",
        rewind: "Rewind Timeline",
        replay_15s: "Highlight Replay (15s)",
        screenshot: "Save Screenshot",
        export_replay: "Export Replay",
        reset_game: "Reset Game",
        quit_game: "Save & Quit",
        save_slots: "Save States (A Save · X Load · Auto on Exit)",
        slot_auto: "AUTO",
        slot_empty: "Empty",
        save_btn: "Save",
        load_btn: "Load",
        display_section: "Display & HD-2D Theater",
        display_mode: "Display Mode (Select+R1)",
        hd2d_depth: "HD-2D Depth",
        hd2d_view: "HD-2D 3D View (L1/R1)",
        palette: "Palette",
        lcd_ghosting: "LCD Frame Blend",
        gameplay_section: "Time Control & Latency",
        bullet_speed: "Bullet Time (WSOLA)",
        ff_speed: "Fast Forward",
        r2_action: "R2 Hotkey",
        run_ahead: "1-Frame Run-Ahead",
        rewind_ring: "Rewind Ring (32 MiB)",
        auto_resume: "Auto-Resume on Exit",
        cheats_section: "Cheats (/save/cheats)",
        no_cheats: "No .cht cheats loaded",
        rewind_title: "Rewind",
        replay_banner: "↺ REPLAY · A Takeover · X Toggle 0.5×/1× · B Exit",
        bullet_pill: "● BULLET TIME",
        ff_pill: "▶▶ FAST FORWARD",
        exit_hold: "Hold Select+Start to Exit",
        on: "On",
        off: "Off",
        played_prefix: "Played",
    };

    pub fn format_playtime(&self, secs: u64) -> String {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if h > 0 {
            format!("{} {h}h {m:02}m", self.played_prefix)
        } else {
            format!("{} {m}m", self.played_prefix)
        }
    }

    pub fn seed_text(&self) -> Vec<String> {
        vec![
            self.resume.into(),
            self.rewind.into(),
            self.replay_15s.into(),
            self.screenshot.into(),
            self.export_replay.into(),
            self.reset_game.into(),
            self.quit_game.into(),
            self.save_slots.into(),
            self.slot_auto.into(),
            self.slot_empty.into(),
            self.display_section.into(),
            self.display_mode.into(),
            self.hd2d_depth.into(),
            self.hd2d_view.into(),
            self.palette.into(),
            self.lcd_ghosting.into(),
            self.gameplay_section.into(),
            self.bullet_speed.into(),
            self.ff_speed.into(),
            self.r2_action.into(),
            self.run_ahead.into(),
            self.rewind_ring.into(),
            self.auto_resume.into(),
            self.cheats_section.into(),
            self.no_cheats.into(),
            self.rewind_title.into(),
            self.replay_banner.into(),
            self.bullet_pill.into(),
            self.ff_pill.into(),
            self.exit_hold.into(),
            "锐利像素轻量微浮雕玻璃原机校色静态动态剧场视差正面微缩俯视左侧立体右侧广角影盒视角预设快切快跳秒从此处复活暂停逐帧取消保调音频槽位已保存已读取已导出截图回放快进子弹时间时光回溯总缓冲0123456789.:/%×±+-←→◀▶↺●()[]".into(),
        ]
    }
}
