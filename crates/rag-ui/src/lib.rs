//! `rag-ui`: Native `rayui` L2 overlay menu, Visual Rewind Timeline bar,
//! Highlight Replay & Bullet Time HUD, `gizlet-device-input` controller bridge,
//! and `/run/gizlet/power.sock` awake lease client.

pub mod cheats_ui;
pub mod controls;
pub mod i18n;
pub mod overlay;
pub mod power;
pub mod timeline;

pub use cheats_ui::{CheatMsg, CheatsPanelState};
pub use controls::{HotkeyEvents, RagControls};
pub use i18n::UiStrings;
pub use overlay::{
    apply_overlay_msg, apply_overlay_msg_with_cheats, rag_theme, OverlayMsg, OverlayView,
    CHEATS_TAB_INDEX,
};
pub use power::PowerLease;
pub use timeline::HudTimeline;
