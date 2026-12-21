//! Exercise live mode changes and automatic resume with a real patched core.
#![cfg(not(target_os = "emscripten"))]

use rag_core::{rom::load_rom_file, CoreId, DisplayModeId, EmulatorSession};
use rag_ui::{apply_overlay_msg, OverlayMsg, UiStrings};
use std::{env, fs, path::PathBuf};

#[test]
#[ignore = "scripts/ci-desktop.sh supplies the native Nestopia library and synthetic ROM"]
fn session_mode_survives_menu_saves_but_never_replaces_the_saved_preference() {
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
#[ignore = "scripts/ci-desktop.sh supplies the native bsnes-mercury library"]
fn snes_mode1_crossing_bg_priorities_never_invert() {
    let core = CoreId::BsnesMercuryPerformance;
    let library = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap()).join(core.lib_filename());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());
    let save = fixtures.join("save/snes-priority");
    fs::create_dir_all(&save).unwrap();

    // Synthetic 32 KiB LoROM: Mode 1 with BG1 prio 6 (green) vs BG2 prio 8 (red) at col 2,
    // and BG1 prio 9 (green) vs BG2 prio 5 (red) at col 6 (tile row 4, visible row y=31).
    let mut rom = vec![0u8; 0x8000];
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
    rom[0x7FD7] = 0x05;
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
