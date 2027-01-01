//! `rag-core`: Shared four-platform emulation core logic for RAG (Retro Again).

pub mod cheats;
pub mod cheats_db;
pub mod core_id;
pub mod libretro;
pub mod replay;
pub mod rewind;
pub mod rom;
pub mod saves;
pub mod session;
pub mod wsola;

pub use cheats::{CheatEntry, CheatHandler, CheatOp, CheatSet, CheatSourceMeta};
pub use cheats_db::{CheatMatchKind, CheatPackRef, CheatsDb, PlatformCheatIndex};
pub use core_id::{CheatPlatform, CoreId};
pub use libretro::{LayerFrame, LayerKind, LayerSlice, LibretroCore, VideoFrame};
pub use rom::RomFingerprint;
pub use saves::{
    AspectMode, DisplayModeId, GameMeta, GbPaletteId, Hd2dViewPreset, NesPaletteId, R2Action,
    RagConfig, SaveStore, SlotInfo, WswanRotation,
};
pub use session::{EmulatorSession, PlayMode};
