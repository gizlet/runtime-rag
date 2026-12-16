//! Color palettes and per-system display presets for `rag-render`.

use rag_core::{DisplayModeId, GbPaletteId, Hd2dViewPreset};

/// Four-shade Game Boy palette in linear-ish sRGB `[0.0..1.0]` ordered darkest -> lightest.
#[derive(Clone, Copy, Debug)]
pub struct GbPaletteColors {
    pub shades: [[f32; 3]; 4],
    pub shadow_tint: [f32; 3],
}

pub fn gb_palette_colors(id: GbPaletteId) -> GbPaletteColors {
    match id {
        GbPaletteId::DmgGreen => GbPaletteColors {
            shades: [
                [0.059, 0.220, 0.059], // #0f380f
                [0.188, 0.384, 0.188], // #306230
                [0.545, 0.675, 0.059], // #8bac0f
                [0.608, 0.737, 0.059], // #9bbc0f
            ],
            shadow_tint: [0.059, 0.220, 0.059],
        },
        GbPaletteId::PocketOlive => GbPaletteColors {
            shades: [
                [0.110, 0.125, 0.098], // #1c2019
                [0.310, 0.341, 0.278], // #4f5747
                [0.545, 0.580, 0.498], // #8b947f
                [0.769, 0.796, 0.722], // #c4cbb8
            ],
            shadow_tint: [0.090, 0.105, 0.080],
        },
        GbPaletteId::GbLightCyan => GbPaletteColors {
            shades: [
                [0.039, 0.157, 0.196], // #0a2832
                [0.106, 0.349, 0.408], // #1b5968
                [0.239, 0.639, 0.659], // #3da3a8
                [0.482, 0.910, 0.863], // #7be8dc
            ],
            shadow_tint: [0.025, 0.120, 0.155],
        },
        GbPaletteId::ClassicGray => GbPaletteColors {
            shades: [
                [0.08, 0.08, 0.09],
                [0.34, 0.34, 0.36],
                [0.64, 0.64, 0.66],
                [0.91, 0.91, 0.92],
            ],
            shadow_tint: [0.06, 0.06, 0.08],
        },
    }
}

/// Human-readable short display mode badge.
pub fn mode_short_label(mode: DisplayModeId, zh: bool) -> &'static str {
    match (mode, zh) {
        (DisplayModeId::SharpPixel, true) => "锐利像素",
        (DisplayModeId::SharpPixel, false) => "Sharp Pixel",
        (DisplayModeId::LightCrt, true) => "轻量 CRT",
        (DisplayModeId::LightCrt, false) => "Light CRT",
        (DisplayModeId::GbMicroRelief, true) => "GB 微浮雕玻璃",
        (DisplayModeId::GbMicroRelief, false) => "GB Micro-Relief",
        (DisplayModeId::GbaLcd, true) => "GBA 原机校色 LCD",
        (DisplayModeId::GbaLcd, false) => "GBA LCD",
        (DisplayModeId::Hd2dStatic, true) => "HD-2D 静态剧场",
        (DisplayModeId::Hd2dStatic, false) => "HD-2D Static",
        (DisplayModeId::Hd2dDynamic, true) => "HD-2D 动态剧场",
        (DisplayModeId::Hd2dDynamic, false) => "HD-2D Dynamic",
    }
}

/// Human-readable short HD-2D 3D camera angle preset label.
pub fn view_preset_label(view: Hd2dViewPreset, zh: bool) -> &'static str {
    match (view, zh) {
        (Hd2dViewPreset::Auto, true) => "正面剧场",
        (Hd2dViewPreset::Auto, false) => "Front Theater",
        (Hd2dViewPreset::DioramaTop, true) => "微缩俯视",
        (Hd2dViewPreset::DioramaTop, false) => "Diorama Top",
        (Hd2dViewPreset::Left3d, true) => "左侧立体",
        (Hd2dViewPreset::Left3d, false) => "Left 3D",
        (Hd2dViewPreset::Right3d, true) => "右侧立体",
        (Hd2dViewPreset::Right3d, false) => "Right 3D",
        (Hd2dViewPreset::WideStage, true) => "广角影盒",
        (Hd2dViewPreset::WideStage, false) => "Wide Shadow-Box",
    }
}
