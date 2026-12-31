//! `rag-render`: Cross-platform GLES 3.0 / WebGL 2.0 / OpenGL 3.3 L1 screen filters
//! and L2 PPU-layered HD-2D diorama renderer.

pub mod presets;
pub mod shaders;
pub mod stage;

pub use presets::{
    amber_palette_colors, aspect_mode_desc, aspect_mode_label, gb_palette_colors, mode_desc_label,
    mode_short_label, view_preset_label, GbPaletteColors,
};
pub use stage::{RenderParams, StageRenderer};
