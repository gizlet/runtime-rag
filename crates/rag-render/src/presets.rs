//! Color palettes and per-system display presets for `rag-render`.

use rag_core::{AspectMode, DisplayModeId, GbPaletteId, Hd2dViewPreset};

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

/// Vintage warm amber handheld monochrome palette (dark espresso -> glowing amber gold).
pub fn amber_palette_colors() -> GbPaletteColors {
    GbPaletteColors {
        shades: [
            [0.102, 0.051, 0.012], // #1a0d03
            [0.388, 0.204, 0.047], // #63340c
            [0.788, 0.494, 0.110], // #c97e1c
            [0.969, 0.773, 0.353], // #f7c55a
        ],
        shadow_tint: [0.080, 0.036, 0.008],
    }
}

/// Human-readable short display mode badge.
pub fn mode_short_label(mode: DisplayModeId, zh: bool) -> &'static str {
    match (mode, zh) {
        (DisplayModeId::SharpPixel, true) => "原生锐利像素",
        (DisplayModeId::SharpPixel, false) => "Sharp Pixel",
        (DisplayModeId::LightCrt, true) => "经典 CRT 电视",
        (DisplayModeId::LightCrt, false) => "Classic CRT",
        (DisplayModeId::GbMicroRelief, true) => "GB 微浮雕玻璃",
        (DisplayModeId::GbMicroRelief, false) => "GB Micro-Relief",
        (DisplayModeId::GbaLcd, true) => "GBA 原机校色 LCD",
        (DisplayModeId::GbaLcd, false) => "GBA LCD",
        (DisplayModeId::RetroGreenLcd, true) => "怀旧豆绿掌机屏",
        (DisplayModeId::RetroGreenLcd, false) => "Retro Green LCD",
        (DisplayModeId::PocketAmberLcd, true) => "复古琥珀单色屏",
        (DisplayModeId::PocketAmberLcd, false) => "Pocket Amber LCD",
        (DisplayModeId::Hd2dStatic, true) => "HD-2D 静态剧场",
        (DisplayModeId::Hd2dStatic, false) => "HD-2D Static",
        (DisplayModeId::Hd2dDynamic, true) => "HD-2D 动态剧场",
        (DisplayModeId::Hd2dDynamic, false) => "HD-2D Dynamic",
    }
}

/// One-line visual description shown under the display mode picker.
pub fn mode_desc_label(mode: DisplayModeId, zh: bool) -> &'static str {
    match (mode, zh) {
        (DisplayModeId::SharpPixel, true) => "防抖锐利双线性 · 无滤镜原汁原味",
        (DisplayModeId::SharpPixel, false) => "Anti-shimmer sharp bilinear · pure pixels",
        (DisplayModeId::LightCrt, true) => "曲屏扫描线 · 荧光粉微光与暗角",
        (DisplayModeId::LightCrt, false) => "Curved scanlines · soft phosphor bloom",
        (DisplayModeId::GbMicroRelief, true) => "反光玻璃点阵 · 墨迹微浮雕动态投影",
        (DisplayModeId::GbMicroRelief, false) => "Reflective glass · floating ink shadows",
        (DisplayModeId::GbaLcd, true) => "AGB 实机色域校正 · 液晶格栅与残影",
        (DisplayModeId::GbaLcd, false) => "Authentic AGB color matrix · LCD grid",
        (DisplayModeId::RetroGreenLcd, true) => "经典豆绿反光液晶点阵 · 360° 微浮雕阴影",
        (DisplayModeId::RetroGreenLcd, false) => "Classic olive-green dot-matrix · micro-relief",
        (DisplayModeId::PocketAmberLcd, true) => "暖金琥珀单色液晶 · 复古掌机玻璃质感",
        (DisplayModeId::PocketAmberLcd, false) => "Warm amber monochrome dot-matrix glass",
        (DisplayModeId::Hd2dStatic, true) => "3D 透视分层 · 景深柔焦与固定画廊光影",
        (DisplayModeId::Hd2dStatic, false) => "3D perspective layers · fixed studio light",
        (DisplayModeId::Hd2dDynamic, true) => "3D 透视分层 · 呼吸视差与右摇杆 360° 观景",
        (DisplayModeId::Hd2dDynamic, false) => "3D perspective layers · right-stick orbit & shadows",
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

/// Human-readable short viewport aspect ratio preset label.
pub fn aspect_mode_label(mode: AspectMode, zh: bool) -> &'static str {
    match (mode, zh) {
        (AspectMode::Native, true) => "原生比例",
        (AspectMode::Native, false) => "Native",
        (AspectMode::Ratio4x3, true) => "4:3",
        (AspectMode::Ratio4x3, false) => "4:3",
        (AspectMode::Full, true) => "铺满拉伸",
        (AspectMode::Full, false) => "Full Stretch",
        (AspectMode::Integer, true) => "整数缩放",
        (AspectMode::Integer, false) => "Integer Scale",
    }
}

/// One-line description shown under the viewport aspect ratio picker.
pub fn aspect_mode_desc(mode: AspectMode, zh: bool) -> &'static str {
    match (mode, zh) {
        (AspectMode::Native, true) => "按核心原生比例居中显示",
        (AspectMode::Native, false) => "Centered at core's native aspect ratio",
        (AspectMode::Ratio4x3, true) => "标准 4:3 画面 · 消除 FC/SFC 左右黑边",
        (AspectMode::Ratio4x3, false) => "Classic 4:3 frame · fills 4:3 handheld screens",
        (AspectMode::Full, true) => "无黑边铺满全屏（按屏幕比例拉伸）",
        (AspectMode::Full, false) => "Stretch edge-to-edge to fill entire screen",
        (AspectMode::Integer, true) => "像素整数倍点对点缩放 · 零畸变最锐利",
        (AspectMode::Integer, false) => "Exact integer pixel multiples · crispest grid",
    }
}
