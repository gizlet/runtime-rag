//! Exercise live mode changes and automatic resume with a real patched core.
#![cfg(not(target_os = "emscripten"))]

use rag_core::{
    libretro::{RETRO_DEVICE_ID_JOYPAD_X, RETRO_DEVICE_ID_JOYPAD_Y},
    rom::load_rom_file,
    AspectMode, CoreId, DisplayModeId, EmulatorSession, LayerKind, WswanRotation,
};
use rag_render::StageRenderer;
use rag_ui::{apply_overlay_msg, OverlayMsg, UiStrings};
use std::{env, fs, path::PathBuf, sync::Mutex};

// Libretro cores hold process-global C/C++ state; serialize tests sharing a binary.
static CORE_LOCK: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native Nestopia library and synthetic ROM"]
fn session_mode_survives_menu_saves_but_never_replaces_the_saved_preference() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    use DisplayModeId::*;
    let core = CoreId::Nestopia;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/display-mode");
    fs::create_dir_all(&save).unwrap();
    fs::write(
        save.join("rag.json"),
        r#"{"display_mode":"pocket-amber-lcd","volume":0.5,"run_ahead":false}"#,
    )
    .unwrap();
    let open = |mode| {
        let rom = load_rom_file(&fixtures.join("roms/test.nes"), None).unwrap();
        EmulatorSession::open_dynamic(core, &library, rom, save.clone(), false, true, mode).unwrap()
    };

    for launch in [SharpPixel, Hd2dDynamic, SharpPixel] {
        let mut session = open(Some(launch));
        assert_eq!(session.display_mode(), launch);
        assert_eq!(session.config.volume, 0.5);
        if let Some(state) = session.store.read_slot(0) {
            // Nestopia normalizes some internal fields when it loads a snapshot.
            // Compare the automatic restore with an explicit restore of the same slot.
            let resumed = session.core.serialize().unwrap();
            assert!(session.core.unserialize(&state));
            assert!(session.core.serialize().unwrap() == resumed, "auto-resume");
        }
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
        assert_eq!(!session.layers.slices.is_empty(), launch.is_hd2d());

        let mut quit = false;
        let previous = session.config.run_ahead;
        for msg in [OverlayMsg::CycleDisplayMode(1), OverlayMsg::ToggleRunAhead] {
            apply_overlay_msg(msg, &mut session, &UiStrings::EN, &mut quit);
        }
        assert_eq!(session.display_mode(), launch.cycle_next(core));
        let saved = session.store.load_config(core);
        assert_eq!(saved.display_mode, PocketAmberLcd);
        assert_eq!(saved.run_ahead, !previous);
        session.checkpoint_live_progress();
        assert_eq!(session.display_mode(), launch.cycle_next(core));
        assert_eq!(session.store.load_config(core).display_mode, PocketAmberLcd);
        session.shutdown_save();
        assert!(session.store.read_slot(0).is_some());
        assert_eq!(session.store.load_config(core).display_mode, PocketAmberLcd);
    }

    let mut desktop = open(None);
    assert_eq!(desktop.display_mode(), PocketAmberLcd);
    desktop.set_display_mode(LightCrt);
    assert_eq!(desktop.store.load_config(core).display_mode, LightCrt);
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native snes9x2010 library"]
fn snes_mode1_crossing_bg_priorities_never_invert() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::Snes9x2010;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/snes-priority");
    fs::create_dir_all(&save).unwrap();

    // Synthetic 128 KiB LoROM (valid header size exponent 0x07): Mode 1 with BG1 prio 11 (green) vs
    // BG2 prio 14 (red) at col 2, and BG1 prio 15 (green) vs BG2 prio 10 (red) at col 6 (tile row 4, visible row y=31).
    let mut rom = vec![0u8; 0x20000];
    let code: &[u8] = &[
        0x78, 0x18, 0xFB, 0xE2, 0x20, 0xC2, 0x10,
        0xA9, 0x80, 0x8D, 0x00, 0x21, // force blank
        0xA9, 0x01, 0x8D, 0x05, 0x21, // BGMODE = 1
        0xA9, 0x04, 0x8D, 0x07, 0x21, // BG1SC = $0400
        0xA9, 0x08, 0x8D, 0x08, 0x21, // BG2SC = $0800
        0xA9, 0x00, 0x8D, 0x0B, 0x21, // BG12NBA = $0000
        0xA9, 0x03, 0x8D, 0x2C, 0x21, // TM = BG1 | BG2
        0xA9, 0x80, 0x8D, 0x15, 0x21, // VMAIN = $80
        // Tile 1 at VRAM word $0010 (row 0 = color 1 across 8 px).
        0xA2, 0x10, 0x00, 0x8E, 0x16, 0x21,
        0xA9, 0xFF, 0x8D, 0x18, 0x21,
        0xA9, 0x00, 0x8D, 0x19, 0x21,
        // BG1 (word $0400): (col 2, row 4) lo prio=6, (col 6, row 4) hi prio=9.
        0xA2, 0x82, 0x04, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21,
        0xA9, 0x00, 0x8D, 0x19, 0x21,
        0xA2, 0x86, 0x04, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21,
        0xA9, 0x20, 0x8D, 0x19, 0x21,
        // BG2 (word $0800): (col 2, row 4) hi prio=8, (col 6, row 4) lo prio=5.
        0xA2, 0x82, 0x08, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21,
        0xA9, 0x24, 0x8D, 0x19, 0x21,
        0xA2, 0x86, 0x08, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21,
        0xA9, 0x04, 0x8D, 0x19, 0x21,
        // CGRAM[0] = blue, CGRAM[1] = green, CGRAM[17] = red.
        0xA9, 0x00, 0x8D, 0x21, 0x21,
        0xA9, 0x00, 0x8D, 0x22, 0x21,
        0xA9, 0x7C, 0x8D, 0x22, 0x21,
        0xA9, 0xE0, 0x8D, 0x22, 0x21,
        0xA9, 0x03, 0x8D, 0x22, 0x21,
        0xA9, 17, 0x8D, 0x21, 0x21,
        0xA9, 0x1F, 0x8D, 0x22, 0x21,
        0xA9, 0x00, 0x8D, 0x22, 0x21,
        0xA9, 0x0F, 0x8D, 0x00, 0x21, // INIDISP = full brightness
        0x80, 0xFE,
    ];
    rom[..code.len()].copy_from_slice(code);
    rom[0x7FC0..0x7FD5].copy_from_slice(b"GIZLET PRIO CROSS    ");
    rom[0x7FD5] = 0x20;
    rom[0x7FD7] = 0x07;
    let check: u16 = rom.iter().fold(0x1FEu16, |acc, &b| acc.wrapping_add(u16::from(b)));
    rom[0x7FDC..0x7FDE].copy_from_slice(&(check ^ 0xFFFF).to_le_bytes());
    rom[0x7FDE..0x7FE0].copy_from_slice(&check.to_le_bytes());
    rom[0x7FFC..0x7FFE].copy_from_slice(&0x8000u16.to_le_bytes());

    let rom_path = fixtures.join("roms/snes-priority.sfc");
    fs::write(&rom_path, &rom).unwrap();
    let loaded = load_rom_file(&rom_path, Some(core)).unwrap();
    let mut session = EmulatorSession::open_dynamic(
        core,
        &library,
        loaded,
        save,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..4 {
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
    }
    assert!(!session.layers.fallback_2d, "expected layered HD-2D output");
    let composite = |x: usize, y: usize| -> [u8; 4] {
        let mut px = [0u8; 4];
        for s in &session.layers.slices {
            let (sx, sy) = if s.width == 1 && s.height == 1 { (0, 0) } else { (x, y) };
            let off = (sy * usize::from(s.width) + sx) * 4;
            if s.rgba[off + 3] != 0 {
                px.copy_from_slice(&s.rgba[off..off + 4]);
            }
        }
        px
    };
    let left = composite(2 * 8 + 4, 31);
    let right = composite(6 * 8 + 4, 31);
    assert!(left[0] > 200 && left[1] < 20, "expected BG2 prio 8 (red) over BG1 prio 6, got {left:?}");
    assert!(right[1] > 200 && right[0] < 20, "expected BG1 prio 9 (green) over BG2 prio 5, got {right:?}");
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native snes9x2010 library"]
fn snes_mode1_mixed_bg3_hud_and_bg_near_mid_layers() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::Snes9x2010;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/snes-bg3-hud");
    fs::create_dir_all(&save).unwrap();

    // Synthetic 128 KiB LoROM: Mode 1 with bg3_priority=1 ($2105 = $09):
    // - BG3 has both p=17 HUD tile (col 2, row 1, white) and p=3 cloud tile (col 10, row 4, yellow).
    // - OBJ #0 (p=16, cyan) overlaps the BG3 HUD + BG1 p=11 (green) at (col 2, row 1).
    // - BG1 p=15 (green) overlaps BG2 p=10 (red) at (col 4, row 4): BG1 -> BG_NEAR, BG2 -> BG_MID.
    let mut rom = vec![0u8; 0x20000];
    let mut code: Vec<u8> = vec![
        0x78, 0x18, 0xFB, 0xE2, 0x20, 0xC2, 0x10,
        0xA9, 0x80, 0x8D, 0x00, 0x21, // INIDISP = force blank
        0xA9, 0x00, 0x8D, 0x01, 0x21, // OBSEL = $0000, 8x8
        0xA9, 0x09, 0x8D, 0x05, 0x21, // BGMODE = Mode 1 + bg3_priority
        0xA9, 0x04, 0x8D, 0x07, 0x21, // BG1SC = $0400
        0xA9, 0x08, 0x8D, 0x08, 0x21, // BG2SC = $0800
        0xA9, 0x0C, 0x8D, 0x09, 0x21, // BG3SC = $0C00
        0xA9, 0x00, 0x8D, 0x0B, 0x21, // BG12NBA = $0000
        0xA9, 0x02, 0x8D, 0x0C, 0x21, // BG34NBA = $2000
        0xA9, 0x17, 0x8D, 0x2C, 0x21, // TM = BG1 | BG2 | BG3 | OBJ
        0xA9, 0x80, 0x8D, 0x15, 0x21, // VMAIN = $80
        // 4bpp Tile 1 at VRAM word $0010 (all 8 rows = color 1).
        0xA2, 0x10, 0x00, 0x8E, 0x16, 0x21,
    ];
    for _ in 0..8 {
        code.extend_from_slice(&[0xA9, 0xFF, 0x8D, 0x18, 0x21, 0xA9, 0x00, 0x8D, 0x19, 0x21]);
    }
    // 2bpp Tile 1 for BG3 at VRAM word $2008 (all 8 rows = color 1).
    code.extend_from_slice(&[0xA2, 0x08, 0x20, 0x8E, 0x16, 0x21]);
    for _ in 0..8 {
        code.extend_from_slice(&[0xA9, 0xFF, 0x8D, 0x18, 0x21, 0xA9, 0x00, 0x8D, 0x19, 0x21]);
    }
    code.extend_from_slice(&[
        // BG1 ($0400): (col 2, row 1) = $0001 (p=5), (col 4, row 4) = $2001 (p=8).
        0xA2, 0x22, 0x04, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21, 0xA9, 0x00, 0x8D, 0x19, 0x21,
        0xA2, 0x84, 0x04, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21, 0xA9, 0x20, 0x8D, 0x19, 0x21,
        // BG2 ($0800): (col 4, row 4) = $0401 (pal 1 red, p=4).
        0xA2, 0x84, 0x08, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21, 0xA9, 0x04, 0x8D, 0x19, 0x21,
        // BG3 ($0C00): (col 2, row 1) = $2801 (pal 2 white, p=10 HUD), (col 10, row 4) = $0C01 (pal 3 yellow, p=1 cloud).
        0xA2, 0x22, 0x0C, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21, 0xA9, 0x28, 0x8D, 0x19, 0x21,
        0xA2, 0x8A, 0x0C, 0x8E, 0x16, 0x21,
        0xA9, 0x01, 0x8D, 0x18, 0x21, 0xA9, 0x0C, 0x8D, 0x19, 0x21,
        // Hide all 128 OAM entries offscreen (Y = 240), then write Sprite #0 at (x=16, y=7, tile=1, prio=3/p=9).
        0x9C, 0x02, 0x21, 0x9C, 0x03, 0x21, // OAMADD = 0
        0xA2, 0x80, 0x00, // LDX #128
        0xA9, 0x00, 0x8D, 0x04, 0x21, // X = 0
        0xA9, 0xF0, 0x8D, 0x04, 0x21, // Y = 240
        0xA9, 0x00, 0x8D, 0x04, 0x21, // tile = 0
        0xA9, 0x00, 0x8D, 0x04, 0x21, // attr = 0
        0xCA, 0xD0, 0xE9, // DEX; BNE -23
        0x9C, 0x02, 0x21, 0x9C, 0x03, 0x21, // OAMADD = 0
        0xA9, 16, 0x8D, 0x04, 0x21, // X = 16
        0xA9, 7, 0x8D, 0x04, 0x21, // Y = 7 (visible dy=7..14)
        0xA9, 1, 0x8D, 0x04, 0x21, // tile = 1
        0xA9, 0x30, 0x8D, 0x04, 0x21, // prio 3 (p=9), pal 0
        // CGRAM: [0]=blue, [1]=green, [9]=white, [13]=yellow, [17]=red, [129]=cyan.
        0xA9, 0, 0x8D, 0x21, 0x21, 0xA9, 0x00, 0x8D, 0x22, 0x21, 0xA9, 0x7C, 0x8D, 0x22, 0x21,
        0xA9, 0xE0, 0x8D, 0x22, 0x21, 0xA9, 0x03, 0x8D, 0x22, 0x21,
        0xA9, 9, 0x8D, 0x21, 0x21, 0xA9, 0xFF, 0x8D, 0x22, 0x21, 0xA9, 0x7F, 0x8D, 0x22, 0x21,
        0xA9, 13, 0x8D, 0x21, 0x21, 0xA9, 0xFF, 0x8D, 0x22, 0x21, 0xA9, 0x03, 0x8D, 0x22, 0x21,
        0xA9, 17, 0x8D, 0x21, 0x21, 0xA9, 0x1F, 0x8D, 0x22, 0x21, 0xA9, 0x00, 0x8D, 0x22, 0x21,
        0xA9, 129, 0x8D, 0x21, 0x21, 0xA9, 0xE0, 0x8D, 0x22, 0x21, 0xA9, 0x7F, 0x8D, 0x22, 0x21,
        0xA9, 0x0F, 0x8D, 0x00, 0x21, // INIDISP = full brightness
        0x80, 0xFE,
    ]);
    rom[..code.len()].copy_from_slice(&code);
    rom[0x7FC0..0x7FD5].copy_from_slice(b"GIZLET BG3 HUD TEST  ");
    rom[0x7FD5] = 0x20;
    rom[0x7FD7] = 0x07;
    let check: u16 = rom.iter().fold(0x1FEu16, |acc, &b| acc.wrapping_add(u16::from(b)));
    rom[0x7FDC..0x7FDE].copy_from_slice(&(check ^ 0xFFFF).to_le_bytes());
    rom[0x7FDE..0x7FE0].copy_from_slice(&check.to_le_bytes());
    rom[0x7FFC..0x7FFE].copy_from_slice(&0x8000u16.to_le_bytes());

    let rom_path = fixtures.join("roms/snes-bg3-hud.sfc");
    fs::write(&rom_path, &rom).unwrap();
    let loaded = load_rom_file(&rom_path, Some(core)).unwrap();
    let mut session = EmulatorSession::open_dynamic(
        core,
        &library,
        loaded,
        save,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..4 {
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
    }
    assert!(!session.layers.fallback_2d, "mixed Mode 1 BG3 HUD must stay layered");

    let px_of = |kind: LayerKind, x: usize, y: usize| -> [u8; 4] {
        let s = session
            .layers
            .slices
            .iter()
            .find(|s| s.kind == kind)
            .unwrap_or_else(|| panic!("missing layer {kind:?}"));
        let (sx, sy) = if s.width == 1 && s.height == 1 { (0, 0) } else { (x, y) };
        let off = (sy * usize::from(s.width) + sx) * 4;
        [s.rgba[off], s.rgba[off + 1], s.rgba[off + 2], s.rgba[off + 3]]
    };

    let hud = px_of(LayerKind::Hud, 20, 10);
    assert!(hud[0] > 200 && hud[1] > 200 && hud[2] > 200 && hud[3] == 255, "expected white BG3 HUD, got {hud:?}");

    let spr = px_of(LayerKind::SprFront, 20, 10);
    assert!(spr[0] < 20 && spr[1] > 200 && spr[2] > 200 && spr[3] == 255, "expected cyan SprFront behind HUD, got {spr:?}");

    let cloud = px_of(LayerKind::BgFar, 84, 34);
    assert!(cloud[0] > 200 && cloud[1] > 200 && cloud[2] < 20 && cloud[3] == 255, "expected yellow BG3 cloud in BgFar, got {cloud:?}");

    let near = px_of(LayerKind::BgNear, 36, 34);
    assert!(near[0] < 20 && near[1] > 200 && near[2] < 20 && near[3] == 255, "expected green BG1 in BgNear, got {near:?}");

    let mid = px_of(LayerKind::BgMid, 36, 34);
    assert!(mid[0] > 200 && mid[1] < 20 && mid[2] < 20 && mid[3] == 255, "expected red BG2 preserved in BgMid behind BgNear, got {mid:?}");

    // Switching back to SharpPixel must stop the core from emitting layer callbacks.
    let prev_layer_seq = session.layers.frame_seq;
    session.set_display_mode(DisplayModeId::SharpPixel);
    for _ in 0..2 {
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
    }
    assert_eq!(
        session.layers.frame_seq, prev_layer_seq,
        "switching to sharp-pixel must stop core layer callbacks"
    );
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native snes9x2010 library"]
fn snes_mode7_and_color_math_fallback_cleanly_to_2d() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::Snes9x2010;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());

    // 1) Mode 7 frame must cleanly trigger fallback_2d = true while still rendering 2D video.
    let make_rom = |title: &[u8; 21], code: &[u8]| -> Vec<u8> {
        let mut rom = vec![0u8; 0x20000];
        rom[..code.len()].copy_from_slice(code);
        rom[0x7FC0..0x7FD5].copy_from_slice(title);
        rom[0x7FD5] = 0x20;
        rom[0x7FD7] = 0x07;
        let check: u16 = rom.iter().fold(0x1FEu16, |acc, &b| acc.wrapping_add(u16::from(b)));
        rom[0x7FDC..0x7FDE].copy_from_slice(&(check ^ 0xFFFF).to_le_bytes());
        rom[0x7FDE..0x7FE0].copy_from_slice(&check.to_le_bytes());
        rom[0x7FFC..0x7FFE].copy_from_slice(&0x8000u16.to_le_bytes());
        rom
    };

    let m7_code: &[u8] = &[
        0x78, 0x18, 0xFB, 0xE2, 0x20, 0xC2, 0x10,
        0xA9, 0x80, 0x8D, 0x00, 0x21, // INIDISP = force blank
        0xA9, 0x07, 0x8D, 0x05, 0x21, // BGMODE = Mode 7
        0xA9, 0x01, 0x8D, 0x2C, 0x21, // TM = BG1
        0xA9, 0x0F, 0x8D, 0x00, 0x21, // INIDISP = full brightness
        0x80, 0xFE,
    ];
    let m7_path = fixtures.join("roms/snes-mode7-fb.sfc");
    fs::write(&m7_path, make_rom(b"GIZLET MODE7 FALLBACK", m7_code)).unwrap();
    let save1 = fixtures.join("save/snes-mode7-fb");
    fs::create_dir_all(&save1).unwrap();
    let mut sess1 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&m7_path, Some(core)).unwrap(),
        save1,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..4 {
        sess1.step_display_tick(1.0 / f64::from(sess1.fps()), 0, 1.0);
    }
    assert!(sess1.layers.fallback_2d, "Mode 7 frame must fall back cleanly to 2D");
    assert_eq!((sess1.video.width, sess1.video.height), (256, 224));
    drop(sess1);

    // 2) Active fixed-color math (CGADSUB halve + non-zero COLDATA) must fall back to 2D.
    let cm_code: &[u8] = &[
        0x78, 0x18, 0xFB, 0xE2, 0x20, 0xC2, 0x10,
        0xA9, 0x80, 0x8D, 0x00, 0x21, // INIDISP = force blank
        0xA9, 0x01, 0x8D, 0x05, 0x21, // BGMODE = Mode 1
        0xA9, 0x01, 0x8D, 0x2C, 0x21, // TM = BG1
        0xA9, 0x00, 0x8D, 0x30, 0x21, // CGWSEL = fixed color math everywhere
        0xA9, 0x61, 0x8D, 0x31, 0x21, // CGADSUB = add + halve on BG1 & backdrop
        0xA9, 0xEF, 0x8D, 0x32, 0x21, // COLDATA = non-zero R/G/B fixed color
        0xA9, 0x0F, 0x8D, 0x00, 0x21, // INIDISP = full brightness
        0x80, 0xFE,
    ];
    let cm_path = fixtures.join("roms/snes-colormath-fb.sfc");
    fs::write(&cm_path, make_rom(b"GIZLET MATH FALLBACK ", cm_code)).unwrap();
    let save2 = fixtures.join("save/snes-colormath-fb");
    fs::create_dir_all(&save2).unwrap();
    let mut sess2 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&cm_path, Some(core)).unwrap(),
        save2,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..4 {
        sess2.step_display_tick(1.0 / f64::from(sess2.fps()), 0, 1.0);
    }
    assert!(sess2.layers.fallback_2d, "active color math must fall back cleanly to 2D");
    assert_eq!((sess2.video.width, sess2.video.height), (256, 224));
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native snes9x2010 library"]
fn snes_upgrade_from_bsnes_preserves_legacy_auto_save_and_boots_cleanly() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::Snes9x2010;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let rom_path = fixtures.join("roms/test.sfc");

    // 1) Upgrade with existing meta.json pointing to bsnes_mercury_performance:
    //    must archive auto.state / auto.png / slot1.state before writing new snes9x2010 states.
    let save1 = fixtures.join("save/snes-upgrade-meta");
    let _ = fs::remove_dir_all(&save1);
    fs::create_dir_all(save1.join("states")).unwrap();
    fs::create_dir_all(save1.join("saves")).unwrap();
    let legacy_auto = b"BSNES_LEGACY_AUTO_STATE_BYTES";
    let legacy_png = b"BSNES_LEGACY_AUTO_PNG";
    let legacy_slot1 = b"BSNES_LEGACY_SLOT1_BYTES";
    let battery_sram = vec![0x42u8; 2048];
    fs::write(
        save1.join("meta.json"),
        r#"{"rom_name":"test","core":"bsnes_mercury_performance","play_seconds":300,"launch_count":5,"last_played_unix":1700000000}"#,
    )
    .unwrap();
    fs::write(save1.join("states/auto.state"), legacy_auto).unwrap();
    fs::write(save1.join("states/auto.png"), legacy_png).unwrap();
    fs::write(save1.join("states/slot1.state"), legacy_slot1).unwrap();
    fs::write(save1.join("saves/test.srm"), &battery_sram).unwrap();

    let mut sess1 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&rom_path, Some(core)).unwrap(),
        save1.clone(),
        false,
        true,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    for _ in 0..4 {
        sess1.step_display_tick(1.0 / f64::from(sess1.fps()), 0, 1.0);
    }
    sess1.shutdown_save();
    drop(sess1);

    let legacy_dir = save1.join("states/legacy/bsnes_mercury_performance");
    assert_eq!(fs::read(legacy_dir.join("auto.state")).unwrap(), legacy_auto);
    assert_eq!(fs::read(legacy_dir.join("auto.png")).unwrap(), legacy_png);
    assert_eq!(fs::read(legacy_dir.join("slot1.state")).unwrap(), legacy_slot1);
    assert!(legacy_dir.join("meta.json").is_file());
    assert_eq!(fs::read(save1.join("saves/test.srm")).unwrap(), battery_sram);

    let updated_meta = fs::read_to_string(save1.join("meta.json")).unwrap();
    assert!(updated_meta.contains("\"core\": \"snes9x2010\""), "meta={updated_meta}");
    assert!(updated_meta.contains("\"launch_count\": 6"), "meta={updated_meta}");

    // The newly written auto.state must now be a valid snes9x2010 state.
    let new_auto = fs::read(save1.join("states/auto.state")).unwrap();
    assert_ne!(new_auto, legacy_auto);
    let mut sess_reopen = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&rom_path, Some(core)).unwrap(),
        save1.clone(),
        false,
        true,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    let resumed_state = sess_reopen.store.read_slot(0).unwrap();
    assert!(sess_reopen.core.unserialize(&resumed_state));
    drop(sess_reopen);

    // 2) Orphaned incompatible auto.state with no meta.json must also be archived, not overwritten.
    let save2 = fixtures.join("save/snes-upgrade-nometa");
    let _ = fs::remove_dir_all(&save2);
    fs::create_dir_all(save2.join("states")).unwrap();
    fs::write(save2.join("states/auto.state"), legacy_auto).unwrap();
    let mut sess2 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&rom_path, Some(core)).unwrap(),
        save2.clone(),
        false,
        true,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    for _ in 0..4 {
        sess2.step_display_tick(1.0 / f64::from(sess2.fps()), 0, 1.0);
    }
    sess2.shutdown_save();
    drop(sess2);

    assert_eq!(
        fs::read(save2.join("states/legacy/incompatible/auto.state")).unwrap(),
        legacy_auto
    );
    assert_ne!(fs::read(save2.join("states/auto.state")).unwrap(), legacy_auto);
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native beetle-wswan library"]
fn wswan_high_prio_sprite_clears_spr_back_and_supports_rotation_and_xy_aliases() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::BeetleWswan;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/wswan-regress");
    let _ = fs::remove_dir_all(&save);
    fs::create_dir_all(&save).unwrap();

    // 128 KiB WSC ROM:
    // - 4bpp packed mode (port $60 = $E0 -> wsVMode=7).
    // - Sprite 0 (high prio, green) completely covers Sprite 1 (low prio, red) at (40, 20).
    // - Endless loop polls Y cursor keys via port $B5 (ButtonWhich=1):
    //   Y1 (X alias) -> yellow backdrop; Y3 (Y alias) -> magenta backdrop; else blue backdrop.
    let mut rom = vec![0u8; 0x20000];
    let code: &[u8] = &[
        0xFA, // cli
        0x31, 0xC0, // xor ax, ax
        0x8E, 0xD8, // mov ds, ax
        0x8E, 0xC0, // mov es, ax
        0xB0, 0xE0, 0xE6, 0x60, // out 0x60, 0xE0 (4bpp packed color)
        // Palette 8 color 1 = green ($00F0), color 2 = red ($0F00)
        0xC7, 0x06, 0x02, 0xFF, 0xF0, 0x00, // mov word [0xFF02], 0x00F0
        0xC7, 0x06, 0x04, 0xFF, 0x00, 0x0F, // mov word [0xFF04], 0x0F00
        // Fill tile 1 ($4020, 32B) with 0x11 and tile 2 ($4040, 32B) with 0x22
        0xFC, // cld
        0xBF, 0x20, 0x40, 0xB9, 0x20, 0x00, 0xB0, 0x11, 0xF3, 0xAA,
        0xBF, 0x40, 0x40, 0xB9, 0x20, 0x00, 0xB0, 0x22, 0xF3, 0xAA,
        // Sprite table at $0200 (SPRBase = 1):
        // Sprite 0: tile=1, attr=0x20 (high prio, pal 0 -> 8), y=20, x=40
        0xC7, 0x06, 0x00, 0x02, 0x01, 0x20,
        0xC7, 0x06, 0x02, 0x02, 20, 40,
        // Sprite 1: tile=2, attr=0x00 (low prio, pal 0 -> 8), y=20, x=40
        0xC7, 0x06, 0x04, 0x02, 0x02, 0x00,
        0xC7, 0x06, 0x06, 0x02, 20, 40,
        0xB0, 0x01, 0xE6, 0x04, // out 0x04, 1 (SPRBase)
        0xB0, 0x00, 0xE6, 0x05, // out 0x05, 0 (SpriteStart)
        0xB0, 0x02, 0xE6, 0x06, // out 0x06, 2 (SpriteCount)
        0xB0, 0x00, 0xE6, 0x01, // out 0x01, 0 (BGColor = pal 0 col 0)
        0xB0, 0x04, 0xE6, 0x00, // out 0x00, 4 (DispControl = sprites on)
        0xB0, 0x01, 0xE6, 0x14, // out 0x14, 1 (LCD on)
        // loop: poll Y cursor group (ButtonWhich = 0x1 -> out 0xB5, 0x10; in al, 0xB5)
        0xB0, 0x10, 0xE6, 0xB5, // out 0xB5, 0x10
        0xE4, 0xB5, // in al, 0xB5
        0xA8, 0x01, 0x74, 0x08, // test al, 1 (Y1); jz +8
        0xC7, 0x06, 0x00, 0xFE, 0xF0, 0x0F, // mov word [0xFE00], 0x0FF0 (yellow)
        0xEB, 0xEE, // jmp loop
        0xA8, 0x04, 0x74, 0x08, // test al, 4 (Y3); jz +8
        0xC7, 0x06, 0x00, 0xFE, 0x0F, 0x0F, // mov word [0xFE00], 0x0F0F (magenta)
        0xEB, 0xE0, // jmp loop
        0xC7, 0x06, 0x00, 0xFE, 0x0F, 0x00, // mov word [0xFE00], 0x000F (blue)
        0xEB, 0xD6, // jmp loop
    ];
    rom[0x10000..0x10000 + code.len()].copy_from_slice(code);
    // Reset at FFFF:0000 (file offset 0x1FFF0) -> jmp far 0xF000:0x0000
    rom[0x1FFF0..0x1FFF5].copy_from_slice(&[0xEA, 0x00, 0x00, 0x00, 0xF0]);
    rom[0x1FFF6] = 0x01;
    rom[0x1FFF7] = 0x01; // WSC
    rom[0x1FFF8] = 0x01;
    rom[0x1FFFA] = 0x00;
    let checksum: u16 = rom[..rom.len() - 2]
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)));
    let end = rom.len();
    rom[end - 2..].copy_from_slice(&checksum.to_le_bytes());

    let rom_path = fixtures.join("roms/wswan-regress.wsc");
    fs::write(&rom_path, &rom).unwrap();
    let loaded = load_rom_file(&rom_path, Some(core)).unwrap();
    let mut session = EmulatorSession::open_dynamic(
        core,
        &library,
        loaded,
        save,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();

    let step = |sess: &mut EmulatorSession, bits: u16| {
        for _ in 0..4 {
            sess.step_display_tick(1.0 / f64::from(sess.fps()), bits, 1.0);
        }
    };
    step(&mut session, 0);
    assert!(!session.layers.fallback_2d, "WSC sprites must render layered");
    assert!(
        session.layers.slices.iter().all(|s| s.kind != LayerKind::SprBack),
        "occluded low-prio sprite must not leak into SprBack"
    );
    let front = session
        .layers
        .slices
        .iter()
        .find(|s| s.kind == LayerKind::SprFront)
        .expect("expected SprFront slice");
    assert_eq!((front.width, front.height), (224, 144));
    let off = (24 * usize::from(front.width) + 44) * 4;
    let sp_px = &front.rgba[off..off + 4];
    assert!(sp_px[1] > 200 && sp_px[0] < 20 && sp_px[3] == 255, "expected green front sprite, got {sp_px:?}");

    // Horizontal X/Y buttons must trigger WonderSwan Y1 / Y3 cursors.
    step(&mut session, 1u16 << RETRO_DEVICE_ID_JOYPAD_X);
    let far_x = session.layers.slices.iter().find(|s| s.kind == LayerKind::BgFar).unwrap();
    assert!(
        far_x.rgba[0] > 200 && far_x.rgba[1] > 200 && far_x.rgba[2] < 20,
        "expected yellow backdrop on X -> Y1, got {:?}",
        &far_x.rgba[0..4]
    );
    step(&mut session, 1u16 << RETRO_DEVICE_ID_JOYPAD_Y);
    let far_y = session.layers.slices.iter().find(|s| s.kind == LayerKind::BgFar).unwrap();
    assert!(
        far_y.rgba[0] > 200 && far_y.rgba[1] < 20 && far_y.rgba[2] > 200,
        "expected magenta backdrop on Y -> Y3, got {:?}",
        &far_y.rgba[0..4]
    );

    // Live Visuals menu rotation: Manual -> Landscape -> Portrait (144x224).
    let mut quit = false;
    apply_overlay_msg(OverlayMsg::CycleWswanRotation(1), &mut session, &UiStrings::EN, &mut quit);
    assert_eq!(session.config.wswan_rotation, WswanRotation::Landscape);
    apply_overlay_msg(OverlayMsg::CycleWswanRotation(1), &mut session, &UiStrings::EN, &mut quit);
    assert_eq!(session.config.wswan_rotation, WswanRotation::Portrait);
    assert_eq!(session.store.load_config(core).wswan_rotation, WswanRotation::Portrait);
    step(&mut session, 0);
    let rot_front = session
        .layers
        .slices
        .iter()
        .find(|s| s.kind == LayerKind::SprFront)
        .expect("expected rotated SprFront slice");
    assert_eq!((rot_front.width, rot_front.height), (144, 224));
    assert!(session.aspect_ratio() < 0.7, "expected portrait aspect ratio, got {}", session.aspect_ratio());
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native beetle-pce-fast library"]
fn pce_mixed_dot_clock_and_invalid_scanline_layers() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::BeetlePceFast;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());

    // 1) Uniform dot_clock=0 with non-black overscan color: invalid bottom scanline y=242
    //    (dy=239) must be opaque black rather than transparent or collapsed into uniform blue.
    let mut rom_solid = vec![0u8; 0x8000];
    let solid_code: &[u8] = &[
        0x78, 0xD4, // sei; csh
        0xA9, 0xFF, 0x53, 0x01, // lda #$FF; tam #$01 (map hardware I/O to $0000)
        0xA9, 0x00, 0x8D, 0x00, 0x04, // VCE CR = 0 (256px)
        0xA9, 0x00, 0x8D, 0x02, 0x04, // VCE CTA lo = $00
        0xA9, 0x01, 0x8D, 0x03, 0x04, // VCE CTA hi = $01 (color $100 = overscan)
        0xA9, 0x07, 0x8D, 0x04, 0x04, // VCE CTW lo = bright blue
        0xA9, 0x00, 0x8D, 0x05, 0x04, // VCE CTW hi = 0
        0x80, 0xFE, // bra -2
    ];
    rom_solid[..solid_code.len()].copy_from_slice(solid_code);
    rom_solid[0x1FF6..0x2000].copy_from_slice(&[0x00, 0xE0].repeat(5));
    let solid_path = fixtures.join("roms/pce-overscan.pce");
    fs::write(&solid_path, &rom_solid).unwrap();
    let save1 = fixtures.join("save/pce-overscan");
    fs::create_dir_all(&save1).unwrap();
    let mut sess1 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&solid_path, Some(core)).unwrap(),
        save1,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    sess1.core.set_variable("pce_last_scanline", "242");
    for _ in 0..4 {
        sess1.step_display_tick(1.0 / f64::from(sess1.fps()), 0, 1.0);
    }
    assert!(!sess1.layers.fallback_2d, "uniform-width PCE frame must stay layered");
    let far = sess1.layers.slices.iter().find(|s| s.kind == LayerKind::BgFar).unwrap();
    assert_eq!((far.width, far.height), (256, 240));
    let top_px = &far.rgba[0..4];
    let bot_off = 239 * 256 * 4;
    let bot_px = &far.rgba[bot_off..bot_off + 4];
    assert!(top_px[2] > 200 && top_px[3] == 255, "expected opaque blue overscan, got {top_px:?}");
    assert_eq!(bot_px, &[0, 0, 0, 255], "invalid scanline y=242 must be opaque black");
    // Unload and deinit the PCE core cleanly before opening a second session on the same library.
    drop(sess1);

    // 2) Mixed dot_clock (alternating 256px and 341px mid-frame) must cleanly fall back to 2D.
    let mut rom_mixed = vec![0u8; 0x8000];
    let mixed_code: &[u8] = &[
        0x78, 0xD4, // sei; csh
        0xA9, 0xFF, 0x53, 0x01, // map hardware I/O to $0000
        0xA9, 0x00, // lda #0
        // loop: write VCE CR ($0400), delay ~1280 cycles, toggle bit 0
        0x8D, 0x00, 0x04, // sta $0400
        0xA2, 0xFF, // ldx #$FF
        0xCA, 0xD0, 0xFD, // dex; bne -3
        0x49, 0x01, // eor #1
        0x80, 0xF4, // bra loop
    ];
    rom_mixed[..mixed_code.len()].copy_from_slice(mixed_code);
    rom_mixed[0x1FF6..0x2000].copy_from_slice(&[0x00, 0xE0].repeat(5));
    let mixed_path = fixtures.join("roms/pce-mixed-width.pce");
    fs::write(&mixed_path, &rom_mixed).unwrap();
    let save2 = fixtures.join("save/pce-mixed");
    fs::create_dir_all(&save2).unwrap();
    let mut sess2 = EmulatorSession::open_dynamic(
        core,
        &library,
        load_rom_file(&mixed_path, Some(core)).unwrap(),
        save2,
        false,
        true,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..4 {
        sess2.step_display_tick(1.0 / f64::from(sess2.fps()), 0, 1.0);
    }
    assert!(sess2.layers.fallback_2d, "mixed dot_clock PCE frame must fall back to 2D");
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native beetle-pce-fast library and synthetic PCE-CD fixture"]
fn pce_cd_cue_loads_syscard3_from_bios_dir() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::BeetlePceFast;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let cue_path = fixtures.join("roms/pce_cd/test.cue");
    let save = fixtures.join("save/pce-cd-bios");
    let _ = fs::remove_dir_all(&save);
    fs::create_dir_all(&save).unwrap();

    let loaded = load_rom_file(&cue_path, Some(core)).unwrap();
    assert!(loaded.data.is_empty(), "disc images must pass by full path without reading into RAM");
    assert!(!loaded.extracted_from_zip);

    let mut session = EmulatorSession::open_dynamic(
        core,
        &library,
        loaded,
        save,
        false,
        false,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    for _ in 0..8 {
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
    }
    assert!(session.video.width > 0 && session.video.height > 0);
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native standard 2D cores"]
fn standard_2d_core_falls_back_to_2d_even_with_hd2d_mode_and_fake08_loads_p8_png() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cores_dir = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());

    // Genesis Plus GX with --mode hd2d-dynamic must still produce 2D video and 0 layer slices.
    let md_core = CoreId::GenesisPlusGx;
    assert!(!md_core.supports_hd2d_layers());
    let md_save = fixtures.join("save/md-2d-fallback");
    let _ = fs::remove_dir_all(&md_save);
    fs::create_dir_all(&md_save).unwrap();
    let md_rom = load_rom_file(&fixtures.join("roms/test.md"), None).unwrap();
    assert_eq!(md_rom.inferred_core, Some(md_core));
    let mut md_sess = EmulatorSession::open_dynamic(
        md_core,
        &cores_dir.join(md_core.lib_filename()),
        md_rom,
        md_save,
        false,
        false,
        Some(DisplayModeId::Hd2dDynamic),
    )
    .unwrap();
    for _ in 0..8 {
        md_sess.step_display_tick(1.0 / f64::from(md_sess.fps()), 0, 1.0);
    }
    assert!(md_sess.video.width > 0 && md_sess.video.height > 0, "expected 2D video output");
    assert!(md_sess.layers.slices.is_empty(), "standard 2D core must emit 0 HD-2D layer slices");
    drop(md_sess);

    // FAKE-08 must infer and run a `.p8.png` double-extension cartridge.
    let p8_core = CoreId::Fake08;
    let p8_save = fixtures.join("save/fake08-p8png");
    let _ = fs::remove_dir_all(&p8_save);
    fs::create_dir_all(&p8_save).unwrap();
    let p8_rom = load_rom_file(&fixtures.join("roms/test.p8.png"), None).unwrap();
    assert_eq!(p8_rom.inferred_core, Some(p8_core));
    assert_eq!(p8_rom.stem, "test");
    let mut p8_sess = EmulatorSession::open_dynamic(
        p8_core,
        &cores_dir.join(p8_core.lib_filename()),
        p8_rom,
        p8_save,
        false,
        false,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    for _ in 0..8 {
        p8_sess.step_display_tick(1.0 / f64::from(p8_sess.fps()), 0, 1.0);
    }
    assert_eq!((p8_sess.video.width, p8_sess.video.height), (128, 128));
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native Nestopia library and synthetic ROM"]
fn aspect_mode_cycles_persists_across_reopen_and_computes_real_nes_viewports() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let core = CoreId::Nestopia;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/aspect-mode");
    let _ = fs::remove_dir_all(&save);
    fs::create_dir_all(&save).unwrap();

    let open = |mode| {
        let rom = load_rom_file(&fixtures.join("roms/test.nes"), None).unwrap();
        EmulatorSession::open_dynamic(core, &library, rom, save.clone(), false, false, mode)
            .unwrap()
    };

    let mut session = open(Some(DisplayModeId::SharpPixel));
    assert_eq!(session.config.aspect_mode, AspectMode::Native);
    for _ in 0..4 {
        session.step_display_tick(1.0 / f64::from(session.fps()), 0, 1.0);
    }
    let src = session.base_source_size();
    let native_aspect = session.aspect_ratio();
    assert_eq!(src.0, 256);
    assert!(src.1 == 224 || src.1 == 240, "unexpected NES height {}", src.1);

    // Verify 4:3, Full, and Integer viewports on 640×480, 1024×768, and 720×720.
    let r_4x3 = StageRenderer::compute_viewport(640.0, 480.0, native_aspect, src, AspectMode::Ratio4x3, 0.0);
    assert_eq!((r_4x3.x, r_4x3.y, r_4x3.width, r_4x3.height), (0.0, 0.0, 640.0, 480.0));
    let r_full_sq = StageRenderer::compute_viewport(720.0, 720.0, native_aspect, src, AspectMode::Full, 0.0);
    assert_eq!((r_full_sq.x, r_full_sq.y, r_full_sq.width, r_full_sq.height), (0.0, 0.0, 720.0, 720.0));
    let r_int_hd = StageRenderer::compute_viewport(1024.0, 768.0, native_aspect, src, AspectMode::Integer, 0.0);
    assert_eq!(r_int_hd.width, (src.0 * 3) as f32);
    assert_eq!(r_int_hd.height, (src.1 * 3) as f32);

    // Cycle through all 4 modes via Visuals menu and verify immediate persistence + ZH/EN toast.
    let mut quit = false;
    let t1 = apply_overlay_msg(OverlayMsg::CycleAspectMode(1), &mut session, &UiStrings::ZH, &mut quit);
    assert_eq!(session.config.aspect_mode, AspectMode::Ratio4x3);
    assert_eq!(t1.as_deref(), Some("画面比例：4:3"));
    let t2 = apply_overlay_msg(OverlayMsg::CycleAspectMode(1), &mut session, &UiStrings::EN, &mut quit);
    assert_eq!(session.config.aspect_mode, AspectMode::Full);
    assert_eq!(t2.as_deref(), Some("Aspect: Full Stretch"));
    apply_overlay_msg(OverlayMsg::CycleAspectMode(1), &mut session, &UiStrings::ZH, &mut quit);
    assert_eq!(session.config.aspect_mode, AspectMode::Integer);
    apply_overlay_msg(OverlayMsg::CycleAspectMode(-1), &mut session, &UiStrings::ZH, &mut quit);
    assert_eq!(session.config.aspect_mode, AspectMode::Full);
    assert!(!quit);

    // Must persist in /save/rag.json even when Gizlet OS session_display_mode is active.
    assert_eq!(session.store.load_config(core).aspect_mode, AspectMode::Full);
    session.shutdown_save();
    drop(session);

    let reopened = open(Some(DisplayModeId::Hd2dDynamic));
    assert_eq!(reopened.config.aspect_mode, AspectMode::Full);
    assert_eq!(reopened.display_mode(), DisplayModeId::Hd2dDynamic);
}
