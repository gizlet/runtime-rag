//! `rag-ui`: Native `rayui` L2 overlay menu, Visual Rewind Timeline bar,
//! Highlight Replay & Bullet Time HUD, `gizlet-device-input` controller bridge,
//! and `/run/gizlet/power.sock` awake lease client.

pub mod controls;
pub mod i18n;
pub mod overlay;
pub mod power;
pub mod timeline;

pub use controls::{HotkeyEvents, RagControls};
pub use i18n::UiStrings;
pub use overlay::{apply_overlay_msg, rag_theme, OverlayMsg, OverlayView};
pub use power::PowerLease;
pub use timeline::HudTimeline;
