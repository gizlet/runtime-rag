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
