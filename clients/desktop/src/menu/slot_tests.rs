//! Exercises the real SDL event picker and engine-backed files with isolated profiles.
use super::slot_dialog::{SlotAction, SlotPicker, SlotResponse};
use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::pause::{PauseResult, PauseUi};
use crate::sdl::{Event, SC_ESCAPE, SC_RETURN};
use crate::sim::Runtime;

fn key(scancode: i32) -> Event {
    Event::KeyDown {
        scancode,
        keycode: 0,
        repeat: false,
    }
}
fn click(x: i32, y: i32) -> Event {
    Event::MouseDown { button: 1, x, y }
}
fn send(picker: &mut SlotPicker, event: Event, rt: &mut Runtime) -> SlotResponse {
    // Let the source scroll open before selection, and finish its latched
    // close before examining the player-visible result.
    for _ in 0..16 {
        picker.advance(33_333, rt);
    }
    assert!(picker.handle(&event));
    for _ in 0..16 {
        let result = picker.advance(33_333, rt);
        if let SlotResponse::Load(index) = result {
            let restored = picker.store().load(index).and_then(|slot|
                rt.load_game_state_with_preferences(&slot.payload, slot.preferences.as_ref()));
            if !picker.finish(restored) { return SlotResponse::Consumed; }
        }
        if result != SlotResponse::Consumed {
            return result;
        }
    }
    SlotResponse::Consumed
}

#[test]
fn named_slots_route_save_and_cold_load_map_and_flight() {
    let root = crate::find_repo_root().unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let scratch = crate::TemporaryProfile::new(&root, "sdl-slot-ui").unwrap();
    let profile = scratch.0.join("profile");
    let store = scratch.0.join("saves");
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let mut ui = FrontendUi::new();
    ui.slots = SlotPicker::at(store.clone());
    let mut prefs = rt.preferences();
    prefs.player_name = "SLOT TEST".into();
    prefs.music_volume = 33;
    rt.apply_preferences(&prefs).unwrap();
    rt.enter_campaign_map(false).unwrap();
    let saved_map = rt.campaign_menu().unwrap();
    let saved_secret = rt.secret_campaign().unwrap_or_default();
    assert_eq!(
        saved_map.available_levels.len(),
        1,
        "new campaign starts at its earned frontier"
    );
    let save = assets
        .campaign_controls
        .iter()
        .find(|b| b.source_action == 2488320)
        .unwrap();
    ui.handle_click(
        save.x + 1,
        save.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    assert!(ui.slots.is_open(), "map save control opens slots");
    send(&mut ui.slots, click(50, 93), &mut rt);
    send(&mut ui.slots, Event::TextInput("MAP ONE".into()), &mut rt);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Saved
    );

    let first_slot = store.join("slot-1.json");
    let prior_save = std::fs::read(&first_slot).unwrap();
    ui.handle_click(
        save.x + 1,
        save.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    send(&mut ui.slots, click(50, 93), &mut rt);
    send(&mut ui.slots, Event::TextInput("MAP REVISED".into()), &mut rt);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Consumed
    );
    assert!(ui.slots.is_open());
    assert_eq!(
        send(&mut ui.slots, click(93, 234), &mut rt),
        SlotResponse::Consumed
    );
    assert!(ui.slots.is_open(), "decline returns to the slot editor");
    assert_eq!(std::fs::read(&first_slot).unwrap(), prior_save);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Consumed
    );
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Saved
    );
    assert_eq!(ui.slots.store().load(0).unwrap().name, "MAP REVISED");

    rt.start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    for _ in 0..3 {
        rt.step_session(&json!({"longitudinal":"accelerate","lateral":"neutral","roll_axis":0,"pitch_axis":0,"cast_selected":false,"cast_left":false,"cast_right":false,"show_objective":false,"recover_player":false})).unwrap();
    }
    rt.toggle_pause().unwrap();
    let saved_tick = rt.session_counters().unwrap().1;
    let hud = rt.hud_state().expect("flight HUD");
    let mut pause = PauseUi::new();
    let profile_id = &assets
        .mission_by_id("level.magic_carpet_2.night_spire")
        .unwrap()
        .pause_profile;
    let profile_assets = &assets.pause.profiles[profile_id];
    let width = profile_assets
        .bitmaps
        .get(&178)
        .map(|b| b.width as i32)
        .unwrap_or(102)
        + 2;
    let height = profile_assets
        .bitmaps
        .get(&178)
        .map(|b| b.height as i32)
        .unwrap_or(32);
    let px = ((640 - width) / 2) & !1;
    let py = (((400 - 4 * height) / 2) - 60) & !1;
    match pause.handle_click(1, px + 1, py + 1, profile_id, &mut rt, &assets, &mixer) {
        PauseResult::Slots(action @ SlotAction::Save) => ui.slots.open(action, rt.mode()),
        _ => panic!("pause save button did not open slots"),
    }
    send(&mut ui.slots, click(284, 165), &mut rt); // pause origin + row 2
    send(&mut ui.slots, Event::TextInput("FLIGHT".into()), &mut rt);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Saved
    );
    drop(rt);

    // A new engine owner loads through the actual title button and picker.
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let title_load = assets
        .startup_buttons
        .iter()
        .find(|b| b.source_action == 2461936)
        .unwrap();
    ui.handle_click(
        title_load.x + 1,
        title_load.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    assert!(ui.slots.is_open());
    let unchanged = rt.handle;
    send(&mut ui.slots, key(SC_ESCAPE), &mut rt);
    assert!(!ui.slots.is_open());
    assert_eq!(rt.handle, unchanged);
    ui.handle_click(
        title_load.x + 1,
        title_load.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    send(&mut ui.slots, click(469, 193), &mut rt);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Load(0)
    );
    assert_eq!(rt.mode(), "campaign");
    assert_eq!(
        rt.campaign_menu().unwrap().completed_levels,
        saved_map.completed_levels
    );
    assert_eq!(
        rt.campaign_menu().unwrap().selected_level_id,
        saved_map.selected_level_id
    );
    assert_eq!(
        rt.campaign_menu().unwrap().available_levels,
        saved_map.available_levels,
        "cold map restore preserves the earned mission frontier"
    );
    let restored_secret = rt.secret_campaign().unwrap_or_default();
    assert_eq!(
        restored_secret.discovered_levels,
        saved_secret.discovered_levels
    );
    assert_eq!(
        restored_secret.completed_levels,
        saved_secret.completed_levels
    );
    assert_eq!(rt.preferences().player_name, "SLOT TEST");
    assert_eq!(rt.preferences().music_volume, 33);
    rt.campaign_menu_cmd(&json!({"action": "unlock_all_missions"}))
        .unwrap();
    assert_eq!(
        rt.campaign_menu().unwrap().available_levels.len(),
        30,
        "explicit free-play command still unlocks all ordinary and secret missions"
    );

    // A second cold owner also restores the mid-flight world from Title.
    drop(rt);
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    ui.handle_click(
        title_load.x + 1,
        title_load.y + 1,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    );
    send(&mut ui.slots, click(469, 209), &mut rt);
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Load(1)
    );
    assert_eq!(rt.mode(), "paused");
    assert_eq!(
        rt.active_level_id().as_deref(),
        Some("level.magic_carpet_2.night_spire")
    );
    assert_eq!(rt.session_counters().unwrap().1, saved_tick);
    assert_eq!(
        rt.hud_state().expect("cold flight HUD").local_player_life,
        hud.local_player_life
    );

    // Load the paused flight over a different live mission. Corruption must
    // leave the old owner intact and allow a retry in the same open dialog.
    rt.start_mission(Some("level.magic_carpet_2.payahandra_ruins"), true)
        .unwrap();
    rt.toggle_pause().unwrap();
    pause.has_saves = true;
    let profile_id = &assets
        .mission_by_id("level.magic_carpet_2.payahandra_ruins")
        .unwrap()
        .pause_profile;
    let profile_assets = &assets.pause.profiles[profile_id];
    let width = profile_assets
        .bitmaps
        .get(&178)
        .map(|b| b.width as i32)
        .unwrap_or(102)
        + 2;
    let height = profile_assets
        .bitmaps
        .get(&178)
        .map(|b| b.height as i32)
        .unwrap_or(32);
    let px = ((640 - width) / 2) & !1;
    let py = (((400 - 4 * height) / 2) - 60) & !1;
    match pause.handle_click(
        1,
        px + 1,
        py + height + 1,
        profile_id,
        &mut rt,
        &assets,
        &mixer,
    ) {
        PauseResult::Slots(action @ SlotAction::Load) => ui.slots.open(action, rt.mode()),
        _ => panic!("pause load button did not open slots"),
    }
    send(&mut ui.slots, click(284, 165), &mut rt);
    let path = store.join("slot-2.json");
    let good = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"corrupt").unwrap();
    let old_handle = rt.handle;
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Consumed
    );
    assert!(ui.slots.is_open());
    assert_eq!(rt.handle, old_handle);
    assert_eq!(
        rt.active_level_id().as_deref(),
        Some("level.magic_carpet_2.payahandra_ruins")
    );
    std::fs::write(&path, good).unwrap();
    assert_eq!(
        send(&mut ui.slots, key(SC_RETURN), &mut rt),
        SlotResponse::Load(1)
    );
    assert_eq!(rt.mode(), "paused");
    assert_eq!(
        rt.active_level_id().as_deref(),
        Some("level.magic_carpet_2.night_spire")
    );
    assert_eq!(rt.session_counters().unwrap().1, saved_tick);
    let restored_hud = rt.hud_state().expect("restored flight HUD");
    assert_eq!(restored_hud.local_player_life, hud.local_player_life);
    assert_eq!(restored_hud.local_player_mana, hud.local_player_mana);
}

#[test]
fn failed_slot_publish_keeps_prior_save_and_draft_then_retries() {
    let root = crate::find_repo_root().unwrap();
    let generated = root.join("private/generated");
    let scratch = crate::TemporaryProfile::new(&root, "sdl-slot-write-fault").unwrap();
    let directory = scratch.0.join("saves");
    let mut rt = Runtime::bootstrap_with_profile(&root, false, scratch.0.join("profile")).unwrap();
    rt.enter_campaign_map(false).unwrap();

    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut ui = FrontendUi::new();
    ui.slots = SlotPicker::at(directory.clone());
    let button = assets.campaign_controls.iter()
        .find(|button| button.action == Some(MenuAction::SaveGame)).unwrap();
    ui.handle_click(button.x + 1, button.y + 1, &mut rt, &assets, &mixer, &mut speech);
    let saved_map = rt.campaign_menu().unwrap();
    send(&mut ui.slots, click(50, 93), &mut rt);
    send(&mut ui.slots, Event::TextInput("EARLIER".into()), &mut rt);
    assert_eq!(send(&mut ui.slots, key(SC_RETURN), &mut rt), SlotResponse::Saved);
    let previous = std::fs::read(directory.join("slot-1.json")).unwrap();

    ui.handle_click(button.x + 1, button.y + 1, &mut rt, &assets, &mixer, &mut speech);
    send(&mut ui.slots, click(50, 109), &mut rt);
    send(&mut ui.slots, Event::TextInput("RETRY THIS".into()), &mut rt);
    // A directory at the final path forces the OS to reject the atomic
    // publish after the temporary file has already been written and synced.
    let obstruction = directory.join("slot-2.json");
    std::fs::create_dir(&obstruction).unwrap();
    let handle = rt.handle;
    assert_eq!(send(&mut ui.slots, key(SC_RETURN), &mut rt), SlotResponse::Consumed);
    assert!(ui.slots.is_open(), "the same editor reopens after failed publication");
    assert_eq!(rt.handle, handle);
    assert_eq!(rt.campaign_menu().unwrap().selected_level_id, saved_map.selected_level_id);
    assert_eq!(std::fs::read(directory.join("slot-1.json")).unwrap(), previous);
    assert!(std::fs::read_dir(&directory).unwrap().all(|entry| {
        !entry.unwrap().file_name().to_string_lossy().ends_with(".tmp")
    }));

    std::fs::remove_dir(obstruction).unwrap();
    assert_eq!(send(&mut ui.slots, key(SC_RETURN), &mut rt), SlotResponse::Saved);
    assert_eq!(ui.slots.store().load(1).unwrap().name, "RETRY THIS");
    assert_eq!(std::fs::read(directory.join("slot-1.json")).unwrap(), previous);
}

#[test]
fn owner_campaign_portal_corners_and_travel_gate_start_the_selected_mission() {
    let root = crate::find_repo_root().unwrap();
    let generated = root.join("private/generated");
    let scratch = crate::TemporaryProfile::new(&root, "sdl-map-portal-travel").unwrap();
    let mut rt = Runtime::bootstrap_with_profile(&root, false, scratch.0.join("profile")).unwrap();
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut ui = FrontendUi::new();
    rt.enter_campaign_map(false).unwrap();

    let first = assets.mission_by_id("level.magic_carpet_2.night_spire").unwrap();
    let second = assets.mission_by_id("level.magic_carpet_2.payahandra_ruins").unwrap();
    let corner = |mission: &MissionEntry| (
        mission.portal_x + mission.portal_width - 1, mission.portal_y + mission.portal_height - 1
    );
    let [sx, sy] = [second.viewport_x, second.viewport_y];
    ui.set_map_viewport([sx, sy]);
    let (x, y) = corner(second);
    ui.handle_click(x - ui.map_viewport[0], y - ui.map_viewport[1], &mut rt, &assets, &mixer, &mut speech);
    assert!(!ui.campaign_motion_active(), "a locked mission does not start a trip");

    rt.campaign_menu_cmd(&json!({"action":"unlock_all_missions"})).unwrap();
    ui.map_last_played = Some(first.level_id.clone());
    assert!(available_portal_at(&assets.missions, &[second.level_id.clone()], x + 1, y).is_none());
    ui.handle_click(x - ui.map_viewport[0], y - ui.map_viewport[1], &mut rt, &assets, &mixer, &mut speech);
    assert!(ui.campaign_motion_active(), "the last source rectangle pixel admits the trip");
    assert_eq!(rt.selected_level_id().as_deref(), Some(second.level_id.as_str()));
    assert_eq!(rt.mode(), "campaign");
    assert!(ui.advance_campaign_motion(33_334, &rt).is_none());
    let sprites = assets.campaign_indexed.get(&37).unwrap();
    let (center_x, center_y) = ((sprites.width / 2) as i32, (sprites.height / 2) as i32);
    let start = [first.portal_x + center_x, first.portal_y + center_y];
    let target = [second.portal_x + center_x, second.portal_y + center_y];
    let steps = start.iter().zip(target).map(|(from, to)| from.abs_diff(to)).max().unwrap().div_ceil(2);
    let presentations = (steps + 1).div_ceil(3);
    for _ in 1..presentations - 1 {
        assert!(ui.advance_campaign_motion(33_334, &rt).is_none());
    }
    let level = ui.advance_campaign_motion(33_334, &rt).unwrap();
    assert_eq!(level, second.level_id);
    rt.start_mission(Some(&level), false).unwrap();
    assert_eq!(rt.active_level_id().as_deref(), Some(level.as_str()));
}
