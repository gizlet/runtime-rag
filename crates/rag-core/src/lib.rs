//! `rag-core`: Shared four-platform emulation core logic for RAG (Retro Again).

pub mod cheats;
pub mod core_id;
pub mod libretro;
pub mod replay;
pub mod rewind;
pub mod rom;
pub mod saves;
pub mod session;
pub mod wsola;

pub use core_id::CoreId;
pub use libretro::{LayerFrame, LayerKind, LayerSlice, LibretroCore, VideoFrame};
pub use saves::{
    AspectMode, DisplayModeId, GameMeta, GbPaletteId, Hd2dViewPreset, NesPaletteId, R2Action,
    RagConfig, SaveStore, SlotInfo, WswanRotation,
};
pub use session::{EmulatorSession, PlayMode};
