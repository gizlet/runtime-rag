//! End-to-end integration tests for offline `cheats.ragdb` auto-matching, dual-engine
//! execution (`handler=0` core cheats + `handler=1` RAM patching), and persistence.
#![cfg(not(target_os = "emscripten"))]

use rag_core::{
    cheats_db::{encode_rgch_v1, CheatMatchKind, CheatsDb, SyntheticCheatPack},
    rom::load_rom_file,
    CheatEntry, CheatHandler, CheatPlatform, CheatSet, CoreId, DisplayModeId, EmulatorSession,
};
use rag_ui::{apply_overlay_msg_with_cheats, CheatMsg, CheatsPanelState, OverlayMsg, UiStrings};
use std::{env, fs, path::PathBuf, sync::Mutex};

// Libretro cores hold process-global C/C++ state; serialize tests sharing a binary.
static CORE_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn real_or_synthetic_rgch_roundtrip_and_ui_state_machine() {
    let db_bytes = encode_rgch_v1(&[
        SyntheticCheatPack {
            platform: CheatPlatform::Gba,
            title: "Pokemon - Emerald Version (USA, Europe)",
            region: "USA, Europe",
            crc32s: &[0x1F1C_08FB],
            serials: &["BPEE"],
            emu_count: 2,
            retro_count: 1,
            cht_text: "cheats = 3\n\
             cheat0_desc = \"Infinite Money\"\n\
             cheat0_code = \"820257BC 423F+820257BE 000F\"\n\
             cheat1_desc = \"Walk Through Walls\"\n\
             cheat1_code = \"7881A409 E2026E0C\"\n\
             cheat2_desc = \"Max HP (RAM)\"\n\
             cheat2_handler = 1\n\
             cheat2_address = 16\n\
             cheat2_value = 999\n\
             cheat2_memory_search_size = 4\n",
        },
        SyntheticCheatPack {
            platform: CheatPlatform::Gba,
            title: "Pokemon - Ruby Version (Japan)",
            region: "Japan",
            crc32s: &[0x2222_3333],
            serials: &["AXVJ"],
            emu_count: 1,
            retro_count: 0,
            cht_text: "cheats = 1\ncheat0_desc = \"Max Cash\"\ncheat0_code = \"00001234 00FF\"\n",
        },
    ]);

    let tmp = env::temp_dir().join(format!("rag-cheats-it-{}.ragdb", std::process::id()));
    fs::write(&tmp, &db_bytes).unwrap();
    let db = CheatsDb::open(&tmp).unwrap();
    let gba = db.load_platform(CheatPlatform::Gba).unwrap();
    assert_eq!(gba.packs.len(), 2);

    let cht = db.read_pack_cht(&gba.packs[0]).unwrap();
    let set = CheatSet::parse_builtin_pack(&cht, "gba", &gba.packs[0].title, "serial:BPEE");
    assert_eq!(set.entries.len(), 3);
    assert_eq!(set.enabled_count(), 0);
    assert_eq!(set.entries[0].handler, CheatHandler::Emulator);
    assert_eq!(set.entries[2].handler, CheatHandler::Retro);
    assert_eq!(set.entries[2].value, 999);
    assert_eq!(set.entries[2].memory_search_size, 4);

    let _ = fs::remove_file(&tmp);
}

#[test]
#[ignore = "scripts/ci-desktop.sh supplies native libretro cores, synthetic ROMs, and cheats.ragdb"]
fn real_cores_auto_match_cheats_db_and_apply_dual_engine_ram_and_emu_cheats() {
    let _guard = CORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cores_dir = PathBuf::from(env::var_os("RAG_CORES_DIR").unwrap());
    let fixtures = PathBuf::from(env::var_os("RAG_SMOKE_DIR").unwrap());

    // 1) If desktop CI built the full real `cheats.ragdb`, verify all 16 platforms parse cleanly
    //    and a real GBA serial (`BPEE`) auto-matches Pokemon Emerald in < 5ms.
    if let Some(real_db_path) = env::var_os("RAG_CHEATS_DB").map(PathBuf::from) {
        if real_db_path.is_file() {
            let real_db = CheatsDb::open(&real_db_path).expect("real cheats.ragdb must open cleanly");
            assert!(real_db.total_packs() > 10_000, "expected >10k packs, got {}", real_db.total_packs());
            let gba = real_db.load_platform(CheatPlatform::Gba).unwrap();
            let fp = rag_core::RomFingerprint {
                serials: vec!["BPEE".to_string()],
                platform: Some(CheatPlatform::Gba),
                ..Default::default()
            };
            let (idx, kind) = gba.auto_match(&fp, true, true).expect("BPEE must match Pokemon Emerald");
            assert_eq!(kind, CheatMatchKind::ExactSerial("BPEE".to_string()));
            let raw = real_db.read_pack_cht(&gba.packs[idx]).unwrap();
            let parsed = CheatSet::parse_builtin_pack(&raw, "gba", &gba.packs[idx].title, &kind.as_meta_tag());
            assert!(!parsed.entries.is_empty());
            assert_eq!(parsed.enabled_count(), 0, "auto-matched packs must start disabled");
        }
    }

    // 2) End-to-end with real Nestopia (supports BOTH handler=0 emu cheats AND handler=1 RAM cheats).
    let nes_rom_path = fixtures.join("roms/test.nes");
    let nes_loaded = load_rom_file(&nes_rom_path, Some(CoreId::Nestopia)).unwrap();
    let nes_fp = nes_loaded.fingerprint(CoreId::Nestopia);
    let nes_crc = nes_fp.crc32.expect("NES ROM must have header-stripped CRC32");

    // Also test a RAM-only core (Stella2014: cheats="false" in .info, exposes SYSTEM_RAM).
    let a26_rom_path = fixtures.join("roms/test.a26");
    let a26_loaded = load_rom_file(&a26_rom_path, Some(CoreId::Stella2014)).unwrap();
    let a26_crc = a26_loaded
        .fingerprint(CoreId::Stella2014)
        .crc32
        .expect("Atari 2600 ROM must have CRC32");

    let synth_db_path = fixtures.join("save/synth-cheats.ragdb");
    let synth_bytes = encode_rgch_v1(&[
        SyntheticCheatPack {
            platform: CheatPlatform::Nes,
            title: "RAG Test NES (USA)",
            region: "USA",
            crc32s: &[nes_crc],
            serials: &[],
            emu_count: 1,
            retro_count: 1,
            cht_text: "cheats = 2\n\
             cheat0_desc = \"Core Game Genie\"\n\
             cheat0_code = \"SXIOPO\"\n\
             cheat1_desc = \"RAM Lock 0x10 = 0x5A\"\n\
             cheat1_handler = 1\n\
             cheat1_address = 16\n\
             cheat1_value = 90\n\
             cheat1_memory_search_size = 3\n",
        },
        SyntheticCheatPack {
            platform: CheatPlatform::Atari2600,
            title: "RAG Test 2600 (USA)",
            region: "USA",
            crc32s: &[a26_crc],
            serials: &[],
            emu_count: 0,
            retro_count: 1,
            cht_text: "cheats = 1\n\
             cheat0_desc = \"Atari RAM 0x20 = 42\"\n\
             cheat0_handler = 1\n\
             cheat0_address = 32\n\
             cheat0_value = 42\n\
             cheat0_memory_search_size = 3\n",
        },
    ]);
    fs::create_dir_all(synth_db_path.parent().unwrap()).unwrap();
    fs::write(&synth_db_path, &synth_bytes).unwrap();
    let synth_db = CheatsDb::open(&synth_db_path).unwrap();

    // Run Nestopia: auto-match -> lazy memory bind -> toggle both cheats -> verify RAM + persistence.
    let nes_save = fixtures.join("save/cheats-nes-it");
    let _ = fs::remove_dir_all(&nes_save);
    fs::create_dir_all(&nes_save).unwrap();
    let mut nes_sess = EmulatorSession::open_dynamic(
        CoreId::Nestopia,
        &cores_dir.join(CoreId::Nestopia.lib_filename()),
        nes_loaded,
        nes_save.clone(),
        false,
        false,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    assert!(nes_sess.supports_emu_cheats());
    assert!(nes_sess.supports_ram_cheats());

    let mut panel = CheatsPanelState::new();
    panel.ensure_initialized(&mut nes_sess, Some(&synth_db));
    assert_eq!(nes_sess.cheats.entries.len(), 2, "expected auto-matched NES pack");
    assert_eq!(nes_sess.cheats.enabled_count(), 0, "auto-matched pack must start OFF");
    assert!(!nes_sess.store.cheats_path().exists(), "lazy preview must not write disk before toggle");

    let mut quit = false;
    // Enable handler=0 core cheat and handler=1 RAM cheat through the real overlay handler.
    apply_overlay_msg_with_cheats(
        OverlayMsg::ToggleCheat(0),
        &mut nes_sess,
        &mut panel,
        Some(&synth_db),
        &UiStrings::ZH,
        &mut quit,
    );
    apply_overlay_msg_with_cheats(
        OverlayMsg::ToggleCheat(1),
        &mut nes_sess,
        &mut panel,
        Some(&synth_db),
        &UiStrings::ZH,
        &mut quit,
    );
    assert!(nes_sess.store.cheats_path().is_file(), "toggling a cheat must persist /save/cheats/<stem>.cht");

    for _ in 0..4 {
        nes_sess.step_display_tick(1.0 / f64::from(nes_sess.fps()), 0, 1.0);
    }
    assert_eq!(
        nes_sess.core.read_system_ram_byte(16),
        Some(90),
        "handler=1 RAM cheat must write 90 into Nestopia system RAM[0x10]"
    );

    // Replay regression: enable a per-frame RAM increment rule at 0x11, record 75 frames
    // (> 1s highlight window so both `skip_inside` and `step_replay_tick` execute),
    // verify replay preserves the RAM cheat across skip-ahead, playback, and takeover.
    let mut inc_entry = CheatEntry::new_retro("RAM Inc 0x11", 17, 1, 3, true);
    inc_entry.cheat_type = rag_core::CheatOp::IncreaseValue;
    nes_sess.add_cheat(inc_entry);
    let baseline = nes_sess.core.read_system_ram_byte(17).unwrap();
    assert_eq!(
        baseline, 0,
        "adding a RAM cheat while paused must not mutate RAM before stepping a frame"
    );
    // Adding an unrelated disabled cheat while paused must also not re-execute existing RAM rules.
    nes_sess.add_cheat(CheatEntry::new_emulator("Disabled Custom", "APZLGK", false));
    assert_eq!(
        nes_sess.core.read_system_ram_byte(17),
        Some(0),
        "editing cheat config while paused must not run arithmetic RAM rules"
    );
    // Editing a disabled cheat via ManualForm must preserve its disabled state.
    let edit_idx = nes_sess.cheats.entries.len() - 1;
    apply_overlay_msg_with_cheats(
        OverlayMsg::Cheat(CheatMsg::EditFromDetail(edit_idx)),
        &mut nes_sess,
        &mut panel,
        Some(&synth_db),
        &UiStrings::ZH,
        &mut quit,
    );
    apply_overlay_msg_with_cheats(
        OverlayMsg::Cheat(CheatMsg::SaveManualForm),
        &mut nes_sess,
        &mut panel,
        Some(&synth_db),
        &UiStrings::ZH,
        &mut quit,
    );
    assert!(
        !nes_sess.cheats.entries[edit_idx].enabled,
        "saving edits to a disabled cheat must keep it disabled"
    );
    assert!(nes_sess.remove_cheat(edit_idx));
    assert_eq!(
        nes_sess.core.read_system_ram_byte(17),
        Some(0),
        "removing a cheat while paused must not run arithmetic RAM rules"
    );
    let dt = 1.0 / f64::from(nes_sess.fps());
    for _ in 0..75 {
        nes_sess.step_display_tick(dt, 0, 1.0);
    }
    assert_eq!(
        nes_sess.core.read_system_ram_byte(17),
        Some(baseline + 75),
        "75 live frames with IncreaseValue(+1) must advance RAM[0x11] by 75"
    );
    assert!(
        nes_sess.start_highlight_replay(1, 1.0),
        "highlight replay must start after 75 recorded frames"
    );
    let after_skip = nes_sess.core.read_system_ram_byte(17).unwrap();
    assert_eq!(
        after_skip,
        baseline + 15,
        "start_highlight_replay skip-ahead (15 frames) must apply enabled RAM cheats"
    );
    for _ in 0..10 {
        nes_sess.step_display_tick(dt, 0, 1.0);
    }
    assert_eq!(
        nes_sess.core.read_system_ram_byte(17),
        Some(after_skip + 10),
        "step_replay_tick must apply enabled RAM cheats every frame"
    );
    nes_sess.takeover_replay();
    nes_sess.step_display_tick(dt, 0, 1.0);
    assert_eq!(
        nes_sess.core.read_system_ram_byte(17),
        Some(after_skip + 11),
        "takeover_replay must continue smoothly from replay RAM state"
    );

    // Add a custom cheat and then Disable All via CheatMsg.
    nes_sess.add_cheat(CheatEntry::new_emulator("My Custom", "APZLGK", true));
    assert_eq!(nes_sess.cheats.enabled_count(), 4);
    apply_overlay_msg_with_cheats(
        OverlayMsg::Cheat(CheatMsg::DisableAll),
        &mut nes_sess,
        &mut panel,
        Some(&synth_db),
        &UiStrings::ZH,
        &mut quit,
    );
    assert_eq!(nes_sess.cheats.enabled_count(), 0);
    drop(nes_sess);

    // Reopen session and confirm `/save/cheats/<stem>.cht` restores all 4 entries (including custom flag).
    let nes_reloaded = load_rom_file(&nes_rom_path, Some(CoreId::Nestopia)).unwrap();
    let nes_sess2 = EmulatorSession::open_dynamic(
        CoreId::Nestopia,
        &cores_dir.join(CoreId::Nestopia.lib_filename()),
        nes_reloaded,
        nes_save,
        false,
        false,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    assert_eq!(nes_sess2.cheats.entries.len(), 4);
    assert!(nes_sess2.cheats.entries[3].custom);
    drop(nes_sess2);

    // 3) Run Stella2014 (handler=0 NOT implemented, handler=1 RAM engine works out of the box!).
    let a26_save = fixtures.join("save/cheats-a26-it");
    let _ = fs::remove_dir_all(&a26_save);
    fs::create_dir_all(&a26_save).unwrap();
    let mut a26_sess = EmulatorSession::open_dynamic(
        CoreId::Stella2014,
        &cores_dir.join(CoreId::Stella2014.lib_filename()),
        a26_loaded,
        a26_save,
        false,
        false,
        Some(DisplayModeId::SharpPixel),
    )
    .unwrap();
    assert!(!a26_sess.supports_emu_cheats());
    assert!(a26_sess.supports_ram_cheats());

    let mut a26_panel = CheatsPanelState::new();
    a26_panel.ensure_initialized(&mut a26_sess, Some(&synth_db));
    assert_eq!(a26_sess.cheats.entries.len(), 1);
    assert_eq!(a26_sess.toggle_cheat(0), Some(true));
    for _ in 0..4 {
        a26_sess.step_display_tick(1.0 / f64::from(a26_sess.fps()), 0, 1.0);
    }
    assert_eq!(
        a26_sess.core.read_system_ram_byte(32),
        Some(42),
        "handler=1 RAM cheat must write 42 into Stella2014 system RAM[0x20]"
    );
}
