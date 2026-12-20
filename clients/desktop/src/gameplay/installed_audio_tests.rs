use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::menu::{FrontendAssets, FrontendUi};

#[test]
fn worker_prepared_mission_assets_reuse_same_level_on_restore() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-mission-asset-reuse").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let id = "level.magic_carpet_2.night_spire";
    let mission = assets.mission_by_id(id).unwrap();
    let internal = mission.source_internal_index;
    let mut game = GameplayState::new();
    let context = game.mission_asset_context(&rt);
    let prepared = std::thread::spawn(move || context.prepare_for(Some(id), Some(internal)))
        .join().expect("mission asset worker does not panic").unwrap();
    assert!(prepared.is_some());
    rt.start_mission(Some(id), false).unwrap();
    game.bind_prepared_active_session(MissionEntry::New, &mut rt, &assets, &mixer, &mut speech, prepared).unwrap();
    let music = Arc::clone(game.music.clip().expect("mission music"));
    let sound = Arc::clone(game.sounds.values().next().expect("mission sound"));
    assert!(game.hud_assets.is_some() && game.hud_assets_low.is_some());
    assert!(game.pause_assets_current);

    let context = game.mission_asset_context(&rt);
    let reused = std::thread::spawn(move || context.prepare_for(Some(id), Some(internal)))
        .join().expect("reuse worker does not panic").unwrap();
    assert!(reused.is_none(), "the same level needs no asset re-read or decode");
    game.bind_prepared_active_session(MissionEntry::Restored, &mut rt, &assets, &mixer, &mut speech, reused).unwrap();
    assert!(Arc::ptr_eq(&music, game.music.clip().unwrap()));
    assert!(game.sounds.values().any(|candidate| Arc::ptr_eq(&sound, candidate)));
    assert!(game.pause_assets_current);
}

#[test]
fn installed_campaign_music_replaces_and_loops_its_environment_tracks() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-adaptive-music").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    mixer.set_preferences(false, 0, true, 127, false);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let mut game = GameplayState::new();
    let keys = HashSet::new();
    let mut previous_clip = None;
    for (level, track) in [
        ("level.magic_carpet_2.night_spire", 1),
        ("level.magic_carpet_2.payahandra_ruins", 2),
        ("level.magic_carpet_2.spider_cave", 3),
    ] {
        rt.start_mission(Some(level), true).unwrap();
        game.bind_active_session(MissionEntry::New, &mut rt, &assets, &mixer, &mut speech).unwrap();
        let clip = Arc::clone(game.music.clip().unwrap());
        let state = rt.music_state().unwrap();
        assert_eq!(state.track, track);
        assert_eq!(mixer.music_cursor_for_test(&clip), Some(0.0));
        if let Some(previous) = previous_clip.replace(Arc::clone(&clip)) {
            assert_eq!(mixer.music_cursor_for_test(&previous), None);
        }
        let reference = AudioMixer::new_headless();
        reference.play_music(Arc::clone(&clip), 127);
        let gain = (0..12).find_map(|_| {
            let full = reference.mix_test_peak(1_470);
            let actual = mixer.mix_test_peak(1_470);
            (full > 1_000).then_some(f64::from(actual) / f64::from(full))
        }).expect("the owner track starts with audible PCM");
        assert!((gain - 0.55).abs() < 0.002, "{level} idle gain {gain}");

        game.on_key_down(crate::sdl::SC_F6, &keys, &mut rt, speech.is_available());
        game.tick(0, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert!(!rt.preferences_ref().music_enabled);
        assert_eq!(mixer.mix_test_peak(1_470), 0, "{level} mutes without a flight turn");
        game.on_key_down(crate::sdl::SC_F6, &keys, &mut rt, speech.is_available());
        game.tick(0, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert!(rt.preferences_ref().music_enabled);
        assert_eq!(mixer.music_cursor_for_test(&clip), Some(0.0));

        let native_before_pause = rt.music_state().unwrap();
        game.handle_pause_key(&mut rt);
        game.tick(0, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert_eq!(mixer.mix_test_peak(1_470), 0, "{level} pauses cleanly");
        assert_eq!(rt.music_state().unwrap().fade_callback_count, native_before_pause.fade_callback_count);

        game.handle_pause_key(&mut rt);
        game.tick(0, &keys, &mut rt, &assets, &mixer, &mut speech);
        assert_eq!(mixer.music_cursor_for_test(&clip), Some(0.0));
        // Run the complete converted track through the same mixer used by SDL.
        let frames_to_loop = (clip.samples.len() * crate::sdl::MIX_SAMPLE_RATE as usize)
            .div_ceil(clip.sample_rate as usize);
        let blocks = frames_to_loop.div_ceil(4_096);
        let mut peak = 0;
        for _ in 0..blocks {
            peak = peak.max(mixer.mix_test_peak(4_096));
        }
        assert!(peak > 1_000 && mixer.music_cursor_for_test(&clip).unwrap() < 4_097.0,
            "{level} must wrap to the start of its own audible PCM");
        eprintln!("{level}: track {track}, idle gain {gain:.4}, loop after {frames_to_loop} frames");
    }
}

#[test]
#[ignore = "requires MC_MUSIC_COMBAT_SAVE retained ordinary flight"]
fn installed_campaign_combat_changes_music_pcm() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-adaptive-combat").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    // Isolate music in the mixer while all original gameplay events still run.
    mixer.set_preferences(false, 0, true, 127, false);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let save = std::env::var_os("MC_MUSIC_COMBAT_SAVE").expect("ordinary flight checkpoint");
    rt.load_replay_json(&std::fs::read(save).unwrap()).unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(MissionEntry::Restored, &mut rt, &assets, &mixer, &mut speech).unwrap();
    let keys = HashSet::new();
    if rt.mode() == "paused" {
        game.handle_pause_key(&mut rt);
    }
    game.tick(0, &keys, &mut rt, &assets, &mixer, &mut speech);
    let clip = Arc::clone(game.music.clip().unwrap());
    assert_eq!(mixer.music_cursor_for_test(&clip), Some(0.0));
    let reference = AudioMixer::new_headless();
    reference.play_music(clip, 127);
    let mut last_units = 0;
    let mut last_mode = 1;
    let mut first_combat = None;
    let mut measured_combat = false;
    let mut measured_return = false;
    let retreat = HashSet::from([crate::sdl::SC_UP]);
    for _ in 0..420 {
        let input = if measured_combat { &retreat } else { &keys };
        game.tick(33_333, input, &mut rt, &assets, &mixer, &mut speech);
        let row = rt.music_state().unwrap();
        assert_eq!(rt.music_state().unwrap().state_hash, row.state_hash,
            "reading the music row cannot advance its timer");
        if row.target_mode != last_mode {
            eprintln!("track {} tick {}: mode {}, units {}, player life {:?}",
                row.track, row.tick, row.target_mode, row.current_units,
                game.last_obs.as_ref().map(|obs| obs.player_life));
            last_mode = row.target_mode;
        }
        if row.current_units > 0 && last_units == 0 {
            first_combat = Some(row.tick);
            assert!(row.current_units <= 4, "the real combat fade starts at zero");
        }
        last_units = row.current_units;
        let full = reference.mix_test_peak(1_470);
        let actual = mixer.mix_test_peak(1_470);
        if full < 1_000 {
            continue;
        }
        let expected = 0.55 + 0.25 * f64::from(row.current_units) / 127.0;
        let gain = f64::from(actual) / f64::from(full);
        assert!((gain - expected).abs() < 0.002,
            "track {} at tick {}: gain {gain:.4}, expected {expected:.4} for {} units",
            row.track, row.tick, row.current_units);
        if row.current_units == 127 && !measured_combat {
            measured_combat = true;
            eprintln!("track {} tick {}: combat gain {gain:.4}", row.track, row.tick);
            game.on_mouse_motion(320, 478, 0, 400, &mut rt, &mixer);
        }
        if measured_combat && row.current_units == 0 {
            measured_return = true;
            eprintln!("track {} tick {}: returned idle gain {gain:.4} after combat at {:?}",
                row.track, row.tick, first_combat);
            break;
        }
    }
    assert!(first_combat.is_some() && measured_combat && measured_return,
        "ordinary input must exercise the full idle, combat, idle fade");
}

#[test]
fn held_fireball_does_not_repeat_after_its_click() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-click-fireball").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let id = "level.magic_carpet_2.night_spire";
    rt.start_mission(Some(id), false).unwrap();
    let mission = assets.mission_by_id(id).unwrap();
    let mut game = GameplayState::new();
    game.reset_for_level(Some(id), Some(mission.source_internal_index),
        Some(&mission.pause_profile), &rt, &mixer).unwrap();
    let keys = HashSet::new();
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    let hand = rt.hud_state().expect("live source HUD").left;
    assert_eq!((hand.model, hand.tier), (0, 0));
    game.on_mouse_button(1, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    let mut saw_active = false;
    let mut saw_expiry = false;
    for _ in 0..24 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
        let active = rt.hud_state().unwrap().left.active_value;
        if active > 0 {
            assert!(!saw_expiry, "a held click cannot restart the expired Fireball");
            saw_active = true;
        } else if saw_active {
            saw_expiry = true;
        }
    }
    assert!(saw_active && saw_expiry, "the real Fireball arms and expires");
    game.on_mouse_button(1, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.on_mouse_button(1, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(rt.hud_state().unwrap().left.active_value > 0, "a fresh click casts again");
}

#[test]
fn physical_mouse_chord_and_spell_drag_follow_source_menu_lifetime() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-mouse-menus").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let id = "level.magic_carpet_2.night_spire";
    rt.start_mission(Some(id), false).unwrap();
    let mission = assets.mission_by_id(id).unwrap();
    let mut game = GameplayState::new();
    game.reset_for_level(
        Some(id),
        Some(mission.source_internal_index),
        Some(&mission.pause_profile),
        &rt,
        &mixer,
    ).unwrap();
    let mut keys = HashSet::new();
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    let mana = game.last_obs.as_ref().unwrap().player_mana;
    for button in [1, 3] {
        game.on_mouse_button(button, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    }
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.map_open());
    game.on_mouse_button(1, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(
        game.last_obs.as_ref().unwrap().player_mana,
        mana,
        "a partially released chord cannot cast"
    );
    game.on_mouse_button(3, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    for button in [1, 3] {
        game.on_mouse_button(button, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    }
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(!game.map_open());
    for button in [1, 3] {
        game.on_mouse_button(button, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    }
    keys.insert(crate::sdl::SC_LCTRL);
    game.on_key_down(crate::sdl::SC_LCTRL, &keys, &mut rt, speech.is_available());
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.spells_open());
    for button in [1, 3] {
        game.on_mouse_button(button, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    }
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(
        game.spells_open() && !game.map_open(),
        "spell menu takes precedence over the chord"
    );
    keys.remove(&crate::sdl::SC_LCTRL);
    game.on_key_up(crate::sdl::SC_LCTRL, &keys, rt.preferences_ref());
    game.on_mouse_button(1, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.spells_open(), "both casting buttons must be released");
    game.on_mouse_button(3, false, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(!game.spells_open());

    let mana = game.last_obs.as_ref().unwrap().player_mana;
    game.on_mouse_button(1, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.handle_pause_key(&mut rt);
    assert_eq!(rt.mode(), "paused");
    // The slot modal consumes this physical release; no gameplay event is delivered.
    game.handle_pause_key(&mut rt);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(
        game.last_obs.as_ref().unwrap().player_mana,
        mana,
        "a pre-pause pulse cannot cast after resume"
    );
    game.on_mouse_button(1, true, 320, 240, &keys, &mut rt, &assets, &mixer);
    game.on_focus_lost();
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(
        game.last_obs.as_ref().unwrap().player_mana,
        mana,
        "focus loss cancels a pending cast"
    );

    keys.insert(crate::sdl::SC_LCTRL);
    game.on_key_down(crate::sdl::SC_LCTRL, &keys, &mut rt, speech.is_available());
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.spells_open());
    game.handle_pause_key(&mut rt);
    game.handle_pause_key(&mut rt);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(
        game.spells_open(),
        "a still-held spell key retains the menu across pause"
    );
    game.handle_pause_key(&mut rt);
    keys.remove(&crate::sdl::SC_LCTRL); // KeyUp is consumed while a modal is open.
    game.handle_pause_key(&mut rt);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(
        !game.spells_open(),
        "resume reconciles a spell-key release during pause"
    );
    keys.insert(crate::sdl::SC_LCTRL);
    game.on_key_down(crate::sdl::SC_LCTRL, &keys, &mut rt, speech.is_available());
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(game.spells_open());
    let spell = game
        .last_obs
        .as_ref()
        .unwrap()
        .player_spells
        .iter()
        .find(|row| row.id.ends_with("possession") && row.acquired)
        .unwrap();
    let x = 8 + i32::from(spell.menu_slot % 13) * 48 + 24;
    let y = 408 + i32::from(spell.menu_slot / 13) * 36 + 18;
    let possession_holder = rt.hud_state().unwrap().right.holder_entity_index;
    game.on_mouse_button(1, true, x, y, &keys, &mut rt, &assets, &mixer);
    keys.remove(&crate::sdl::SC_LCTRL);
    game.on_key_up(crate::sdl::SC_LCTRL, &keys, rt.preferences_ref());
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(
        game.spells_open(),
        "releasing the spell key retains a held drag"
    );
    game.on_mouse_button(1, false, x, y, &keys, &mut rt, &assets, &mixer);
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(
        rt.hud_state().unwrap().left.holder_entity_index,
        possession_holder
    );
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert!(!game.spells_open());
}

#[test]
fn four_installed_levels_play_objectives_and_outdoor_ambience() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-audio-test").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    for _ in 0..3 {
        let current = rt.frontend_media().unwrap().clip_id;
        rt.media_cmd(&json!({"operation":"frame","elapsed_us":20_000,"input":true,"escape":false}))
            .unwrap();
        for _ in 0..30 {
            rt.media_cmd(
                &json!({"operation":"frame","elapsed_us":60_000,"input":false,"escape":false}),
            )
            .unwrap();
            let view = rt.frontend_media().unwrap();
            if (view.active && view.clip_id != current) || (!view.active && !view.clear_input) {
                break;
            }
        }
    }
    rt.enter_campaign_map(true).unwrap();
    let mut ui = FrontendUi::new();
    let mut game = GameplayState::new();
    let levels = [
        "level.magic_carpet_2.night_spire",
        "level.magic_carpet_2.payahandra_ruins",
        "level.magic_carpet_2.revealed_way",
        "level.magic_carpet_2.spider_cave",
    ];
    for (index, level) in levels.into_iter().enumerate() {
        rt.enter_campaign_map(true).unwrap();
        rt.campaign_menu_cmd(&json!({"action":"select_mission","level_id":level}))
            .unwrap();
        let briefing = rt
            .campaign_menu()
            .unwrap()
            .briefing_speech
            .expect("owner briefing segment");
        // Free-play selects another mission but leaves the first unfinished
        // ordinary map frontier on NightSpire; this is not that mission's
        // independently earned briefing.
        assert_eq!(briefing.track, 1);
        mixer.stop_speech();
        ui.reset_campaign_entry(&rt, &assets);
        ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
        assert!(
            mixer.is_speech_playing(),
            "briefing track {} for {level}",
            briefing.track
        );
        rt.start_mission(Some(level), true).unwrap();
        let mission = assets.mission_by_id(level).unwrap();
        game.reset_for_level(
            Some(level),
            Some(mission.source_internal_index),
            Some(&mission.pause_profile),
            &rt,
            &mixer,
        ).unwrap();
        let mut heard_speech = false;
        let mut ducked = false;
        let mut loops = std::collections::BTreeSet::new();
        for _ in 0..90 {
            game.tick(
                34_000,
                &HashSet::new(),
                &mut rt,
                &assets,
                &mixer,
                &mut speech,
            );
            heard_speech |= mixer.is_speech_playing();
            ducked |= mixer.speech_duck_scale_for_test() < 1.0;
            loops.extend(
                game.active_voice_looping
                    .values()
                    .filter_map(|&(id, looping)| looping.then_some(id)),
            );
            mixer.mix_test_peak(1_470);
        }
        assert!(
            game.speech_triggers > 0 && heard_speech,
            "opening objective speech in {level}"
        );
        assert!(ducked, "objective speech must duck audio in {level}");
        match index {
            0 | 2 => assert!(loops.contains(&2), "night loop 2 in {level}: {loops:?}"),
            1 => assert!(loops.contains(&1), "day loop 1 in {level}: {loops:?}"),
            3 => assert!(!loops.contains(&1) && !loops.contains(&2) && !loops.contains(&5)
                && !loops.contains(&31), "no nearby cave ambience emitter at the start: {loops:?}"),
            _ => unreachable!(),
        }
        if index == 0 {
            // The installed NightSpire start is just outside the range of a
            // real BLDGPRM emitter. Use ordinary movement inputs to approach.
            let keys = HashSet::from([crate::sdl::SC_S, crate::sdl::SC_A]);
            for _ in 0..90 {
                game.tick(34_000, &keys, &mut rt, &assets, &mixer, &mut speech);
                loops.extend(game.active_voice_looping.values()
                    .filter_map(|&(id, looping)| looping.then_some(id)));
                mixer.mix_test_peak(1_470);
                if loops.contains(&31) { break; }
            }
            let obs = game.last_obs.as_ref().unwrap();
            eprintln!("NightSpire building approach: ({}, {}) loops {loops:?}", obs.player_x, obs.player_y);
            assert!(loops.contains(&31), "approaching the real building must play loop 31");
        }
        if index == 2 {
            // The real paid Tree -> GroundFire -> source loop 5 producer is
            // exercised by the core tree regression. Separately qualify the
            // installed Level 3 sound 5 PCM and SDL looping mixer here; this
            // does not claim this flight encountered that fire.
            let fire = game.sounds.get(&5).expect("installed Level 3 loop 5").clone();
            mixer.stop_music();
            mixer.stop_all_voices();
            mixer.play_voice(100_005, fire, GameplayState::loop_target_units(5),
                0.5, 1.0, true, false, None);
            assert!(mixer.is_voice_playing(100_005));
            assert!((0..30).map(|_| mixer.mix_test_peak(1_470)).max().unwrap() > 0,
                "installed source loop 5 must reach the SDL mixer");
            mixer.stop_voice(100_005);
        }
        eprintln!(
            "controlled {level}: briefing track {}, speech {}, loops {loops:?}",
            briefing.track, game.speech_triggers
        );
    }
}

/// First stage of the installed briefing proof: retain a real map save for
/// the core-owned, explicitly staged frontier fixture generator.
#[test]
#[ignore = "requires MC_BRIEFING_SEED output path"]
fn write_installed_briefing_seed() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-briefing-seed").unwrap();
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    rt.enter_campaign_map(false).unwrap();
    let path = std::env::var_os("MC_BRIEFING_SEED").expect("MC_BRIEFING_SEED");
    std::fs::write(path, rt.save_replay_json().unwrap()).unwrap();
}

/// Controlled map-boundary receipts are produced by the core's ignored test;
/// no preceding completion or secret discovery is claimed by this proof.
#[test]
#[ignore = "requires core-generated MC_BRIEFING_FIXTURES"]
fn installed_map_frontiers_and_discovered_secrets_use_source_briefing_audio() {
    use sim_core::campaign::objective_speech::ordinary_speech_segment;

    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-briefing-frontiers").unwrap();
    let generated = root.join("private/generated");
    let fixtures = std::path::PathBuf::from(
        std::env::var_os("MC_BRIEFING_FIXTURES").expect("MC_BRIEFING_FIXTURES"),
    );
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let mut ui = FrontendUi::new();
    let mut ordinary = assets.missions.iter().filter(|mission| !mission.is_secret).collect::<Vec<_>>();
    ordinary.sort_by_key(|mission| mission.source_ordinary_index);
    assert_eq!(ordinary.len(), 25);
    for (index, mission) in ordinary.iter().enumerate() {
        let save = std::fs::read(fixtures.join(format!("frontier-{:02}.json", index + 1))).unwrap();
        rt.load_replay_json(&save).unwrap();
        let menu = rt.campaign_menu().unwrap();
        assert_eq!(menu.completed_levels.len(), index);
        assert_eq!(menu.selected_level_id.as_deref(), Some(mission.level_id.as_str()));
        assert_eq!(menu.briefing_level_id.as_deref(), Some(mission.level_id.as_str()));
        assert_eq!(menu.briefing_text_level_id.as_deref(), Some(mission.level_id.as_str()));
        let expected = ordinary_speech_segment(u8::try_from(mission.source_internal_index).unwrap(), 0)
            .expect("source ordinary briefing");
        let actual = menu.briefing_speech.expect("engine-selected briefing");
        assert_eq!((actual.track, actual.segment, actual.start_ms, actual.length_ms),
            (u32::from(expected.track), u32::from(expected.segment), expected.start_ms, expected.length_ms));
        let expected_clip = speech.get_track(actual.track).expect("installed speech track");
        mixer.stop_speech();
        ui.reset_campaign_entry(&rt, &assets);
        ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
        mixer.stop_music();
        assert!(mixer.is_speech_playing() && mixer.speech_uses_clip_for_test(&expected_clip),
            "frontier {} must play its own installed track {}", index + 1, actual.track);
        let peak = (0..90).map(|_| mixer.mix_test_peak(1_470)).max().unwrap();
        assert!(peak > 0, "frontier {} speech must reach the mixer", index + 1);
    }

    for secret in assets.missions.iter().filter(|mission| mission.is_secret) {
        let parent = ordinary.iter().find(|mission| mission.source_ordinary_index == secret.source_ordinary_index)
            .expect("secret has its original ordinary portal");
        let save = std::fs::read(fixtures.join(format!("discovered-{}.json", parent.level_id))).unwrap();
        rt.load_replay_json(&save).unwrap();
        let menu = rt.campaign_menu().unwrap();
        assert_eq!(menu.briefing_level_id.as_deref(), Some(parent.level_id.as_str()));
        assert!(menu.briefing_text_level_id.is_none() && menu.briefing_speech.is_none());
        ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
        assert!(!mixer.is_speech_playing(), "discovered portal in {} suppresses narration", parent.level_id);
    }

    let secret_save = std::fs::read(fixtures.join("secret-discovered.json")).unwrap();
    rt.load_replay_json(&secret_save).unwrap();
    let secrets = assets.missions.iter().filter(|mission| mission.is_secret).collect::<Vec<_>>();
    assert_eq!(secrets.len(), 5);
    for mission in secrets {
        rt.campaign_menu_cmd(&json!({"action":"select_mission", "level_id": mission.level_id})).unwrap();
        let menu = rt.campaign_menu().unwrap();
        assert_eq!(menu.briefing_level_id.as_deref(), Some(mission.level_id.as_str()));
        assert!(menu.briefing_text_level_id.is_none() && menu.briefing_speech.is_none(),
            "secret {} has no ordinary briefing", mission.level_id);
        mixer.stop_speech();
        ui.reset_campaign_entry(&rt, &assets);
        ui.advance(16, &mut rt, &assets, &mixer, &mut speech);
        assert!(!mixer.is_speech_playing(), "secret {} must stay silent", mission.level_id);
    }
}

/// A real saved campaign shortly before an announcement, with its source CD interval.
#[test]
#[ignore = "requires MC_ANNOUNCEMENT_SAVE and MC_ANNOUNCEMENT_INTERVAL (track,start_ms,length_ms)"]
fn restored_mission_plays_its_next_source_announcement() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-campaign-announcement").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let save = std::fs::read(std::env::var_os("MC_ANNOUNCEMENT_SAVE").unwrap()).unwrap();
    let expected = std::env::var("MC_ANNOUNCEMENT_INTERVAL").unwrap();
    let interval: Vec<u32> = expected.split(',').map(|s| s.parse().unwrap()).collect();
    let [track, start_ms, length_ms] = interval.as_slice() else { panic!("invalid CD interval") };
    let clip = speech.get_track(*track).unwrap();

    rt.load_replay_json(&save).unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(crate::gameplay::MissionEntry::Restored, &mut rt, &assets, &mixer, &mut speech).unwrap();
    let mut cursor = rt.read_observation().unwrap().effect_head;
    for _ in 0..240 {
        game.tick(33_333, &HashSet::new(), &mut rt, &assets, &mixer, &mut speech);
        let obs = rt.read_observation().unwrap();
        let events = rt.poll_campaign_effects(&mut cursor, &obs);
        if events.iter().any(|e| e.kind == 0x104 && (e.code >> 8) & 0xff == *track
            && u32::try_from(e.value_0) == Ok(*start_ms) && u32::try_from(e.value_1) == Ok(*length_ms)) {
            assert!(mixer.speech_uses_clip_for_test(&clip));
            mixer.stop_music();
            for voice in game.active_voice_looping.keys() {
                mixer.stop_voice(100_000 + i64::from(*voice));
            }
            // The original completion clip has over a second of silence after the CD seek.
            let frames = (u64::from(*length_ms) * crate::sdl::MIX_SAMPLE_RATE as u64).div_ceil(1_000);
            let peak = mixer.mix_test_peak(usize::try_from(frames).unwrap());
            assert!(peak > 0);
            eprintln!("{} at turn {} played CD {expected}, isolated speech peak {peak}",
                rt.active_level_id().unwrap(), rt.session_counters().unwrap().1);
            return;
        }
    }
    panic!("mission did not produce CD {expected}");
}
