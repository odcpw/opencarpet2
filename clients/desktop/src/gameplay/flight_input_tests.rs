use super::*;

#[test]
#[ignore = "needs an isolated SDL host for a virtual flight stick"]
fn sdl_virtual_joystick_drives_campaign_and_menu_inputs() {
    use crate::joystick::{InputContext, JoystickInput};
    use crate::menu::{FrontendSubscreen, FrontendUi};
    use crate::sdl::{Event, SdlHost};
    use sim_core::game_runtime::preferences::InputDevice;
    use std::collections::VecDeque;
    use std::ffi::c_void;

    unsafe extern "C" {
        fn SDL_JoystickAttachVirtual(kind: i32, axes: i32, buttons: i32, hats: i32) -> i32;
        fn SDL_JoystickDetachVirtual(index: i32) -> i32;
        fn SDL_JoystickOpen(index: i32) -> *mut c_void;
        fn SDL_JoystickClose(joystick: *mut c_void);
        fn SDL_JoystickSetVirtualAxis(joystick: *mut c_void, axis: i32, value: i16) -> i32;
        fn SDL_JoystickSetVirtualButton(joystick: *mut c_void, button: i32, value: u8) -> i32;
        fn SDL_JoystickUpdate();
    }

    let sdl = SdlHost::init("Virtual flight stick", 640, 480).unwrap();
    assert!(sdl.joystick_state().is_none(), "this test needs the virtual device to be first");
    let device = unsafe { SDL_JoystickAttachVirtual(4, 3, 6, 0) }; // SDL_JOYSTICK_TYPE_FLIGHT_STICK
    assert!(device >= 0);
    let stick = unsafe { SDL_JoystickOpen(device) };
    assert!(!stick.is_null());
    let mut joystick = JoystickInput::default();
    let mut events = VecDeque::new();
    let context = |steering, in_mission| InputContext {
        spells: false, map: false, console: false, menu_height: 480,
        focused: true,
        steering,
        in_mission,
        pointer: (320, 240),
        elapsed_us: 33_333,
    };

    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-joystick").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
    let mut ui = FrontendUi::new();
    ui.handle_click(186, 233, &mut rt, &assets, &mixer, &mut speech);
    assert!(ui.joystick_setup_open());
    ui.open_desktop_settings(&rt);
    assert!(ui.subscreen == FrontendSubscreen::Settings);
    for x in [180, 462, 462] {
        ui.handle_click(x, 330, &mut rt, &assets, &mixer, &mut speech);
    }
    assert_eq!(rt.preferences_ref().input_device, InputDevice::MouseKeyboard);
    ui.handle_click(300, 392, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(rt.preferences_ref().input_device, InputDevice::Joystick);
    assert_eq!(rt.preferences_ref().joystick_dead_zone, 25);
    rt.start_mission(Some("level.magic_carpet_2.night_spire"), false).unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(MissionEntry::New, &mut rt, &assets, &mixer, &mut speech).unwrap();

    assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, 0, 7_000) }, 0);
    unsafe { SDL_JoystickUpdate() };
    let centered = joystick.update(sdl.joystick_state(), rt.preferences_ref(), context(true, true), &mut events).unwrap();
    assert_eq!(centered.roll, 0, "the persisted 25% dead zone rejects this drift");

    for (axis, value) in [(0, 24_000), (1, 22_000), (2, -32_767)] {
        assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, axis, value) }, 0);
    }
    unsafe { SDL_JoystickUpdate() };
    let flight = joystick.update(sdl.joystick_state(), rt.preferences_ref(), context(true, true), &mut events);
    assert!(flight.is_some_and(|input| input.roll > 0 && input.pitch < 0 && input.throttle == 127));
    game.set_joystick(flight);
    for _ in 0..12 {
        game.tick(33_333, &HashSet::new(), &mut rt, &assets, &mixer, &mut speech);
    }
    let replay: serde_json::Value = serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
    let turn = &replay["operations"].as_array().unwrap().last().unwrap()["command"];
    assert!(turn["roll_axis"].as_i64().unwrap() > 0 && turn["pitch_axis"].as_i64().unwrap() < 0);
    assert_eq!(turn["longitudinal"], "accelerate");
    assert!(rt.session_snapshot_for_test().unwrap()["value"]["player_motion"]["actual_speed"].as_i64().unwrap() > 0);

    assert_eq!(unsafe { SDL_JoystickSetVirtualButton(stick, 0, 1) }, 0);
    unsafe { SDL_JoystickUpdate() };
    assert!(joystick.update(sdl.joystick_state(), rt.preferences_ref(), context(false, false), &mut events).is_none());
    assert!(matches!(events.pop_front(), Some(Event::MouseMotion { x, .. }) if x > 320));
    assert!(matches!(events.pop_front(), Some(Event::MouseDown { button: 1, x, .. }) if x > 320));
    unsafe { SDL_JoystickClose(stick) };
    assert_eq!(unsafe { SDL_JoystickDetachVirtual(device) }, 0);
    assert!(joystick.update(sdl.joystick_state(), rt.preferences_ref(), context(false, false), &mut events).is_none());
    assert!(matches!(events.pop_front(), Some(Event::MouseUp { button: 1, .. })));
}

#[test]
fn dragon_mission_mouse_position_drives_persistent_climb_and_recenter() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-flight-mouse").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    let mut preferences = rt.preferences();
    preferences.flight_assistance = true;
    rt.apply_preferences(&preferences).unwrap();
    rt.start_mission(Some("level.magic_carpet_2.revealed_way"), true).unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(MissionEntry::New, &mut rt, &assets, &mixer, &mut speech).unwrap();
    let keys = HashSet::from([crate::sdl::SC_UP]);
    for _ in 0..20 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    }
    let before = rt.session_snapshot_for_test().unwrap();
    assert!(before["value"]["player_motion"]["actual_speed"].as_i64().unwrap() > 0);
    let before_z = before["value"]["player_pose"]["z"].as_i64().unwrap();

    // SDL can deliver motion on a frame too short for physics, followed by a
    // frame that must catch up several turns. The same displaced source pointer
    // remains held until further motion or an admitted recenter.
    game.on_mouse_motion(320, 250, 0, 50, &mut rt, &mixer);
    game.tick(10_000, &keys, &mut rt, &assets, &mixer, &mut speech);
    game.tick(100_000, &keys, &mut rt, &assets, &mixer, &mut speech);
    for _ in 0..12 {
        game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    }
    let save: serde_json::Value = serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
    let operations = save["operations"].as_array().unwrap();
    let recent: Vec<_> = operations.iter().rev()
        .filter(|op| op["operation"] == "step")
        .take(15)
        .map(|op| op["command"]["pitch_axis"].as_i64().unwrap())
        .collect();
    let low = rt.source_display_state().resolution_mode == 1;
    assert_eq!(recent, vec![if low { -32 } else { -26 }; 15]);
    let climbed = rt.session_snapshot_for_test().unwrap();
    let pose = &climbed["value"]["player_pose"];
    assert!(pose["display_pitch"].as_i64().unwrap() > 1024, "mouse-down yields source negative pitch");
    assert!(pose["z"].as_i64().unwrap() > before_z, "forward flight with negative pitch climbs");

    game.on_key_down(crate::sdl::SC_BACKSPACE, &keys, &mut rt, speech.is_available());
    game.tick(33_333, &keys, &mut rt, &assets, &mixer, &mut speech);
    assert_eq!(game.flight_mouse.axes(false, low), (0, 0), "admitted source full stop recenters");

    game.on_mouse_motion(320, 220, 0, 20, &mut rt, &mixer);
    let sequence = rt.flight_assistance_sequence();
    let no_keys = HashSet::new();
    for _ in 0..52 {
        game.tick(33_333, &no_keys, &mut rt, &assets, &mixer, &mut speech);
    }
    assert!(rt.flight_assistance_sequence() > sequence);
    assert_eq!(game.flight_mouse.axes(false, low), (0, 0), "source assistance recenters the actual carrier");

    // Exercise both the opening event gap and a visible grid. Only assisted
    // entry should replace the position that is restored on release.
    for assist in [false, true] {
        if rt.preferences_ref().flight_assistance != assist {
            rt.source_flight_assistance_toggle().unwrap();
        }
        game.flight_mouse.reset();
        game.on_mouse_motion(320, 290, 0, 50, &mut rt, &mixer);
        let aim = game.flight_mouse.axes(false, low);
        let sequence = rt.flight_assistance_sequence();
        let ctrl = crate::sdl::SC_LCTRL;
        game.on_key_down(ctrl, &no_keys, &mut rt, speech.is_available());
        game.on_mouse_motion(350, 240, 30, -50, &mut rt, &mixer);
        assert_eq!(game.flight_mouse.axes(false, low), aim);
        game.tick(33_333, &HashSet::from([ctrl]), &mut rt, &assets, &mixer, &mut speech);
        assert!(game.spells_open());
        game.on_mouse_motion(280, 320, -70, 80, &mut rt, &mixer);
        game.on_key_up(ctrl, &no_keys, rt.preferences_ref());
        game.tick(33_333, &no_keys, &mut rt, &assets, &mixer, &mut speech);
        assert!(!game.spells_open());
        assert_eq!(game.flight_mouse.axes(false, low), if assist { (0, 0) } else { aim });
        assert_eq!(rt.flight_assistance_sequence(), sequence + u64::from(assist));
    }
}

#[test]
fn rebound_forward_key_reaches_one_real_flight_command_after_restart() {
    use crate::menu::{FrontendSubscreen, FrontendUi};
    use crate::sdl::SC_F;
    use sim_core::game_runtime::preferences::InputKey;

    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-rebound-forward").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut ui = FrontendUi::new();
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
    ui.handle_click(435, 253, &mut rt, &assets, &mixer, &mut speech);
    assert!(ui.subscreen == FrontendSubscreen::Keyboard);
    ui.handle_click(200, 52, &mut rt, &assets, &mixer, &mut speech);
    ui.keyboard_key(SC_F, &mut rt);
    assert_eq!(rt.preferences_ref().keys[0], InputKey::F);
    drop(rt);

    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.0.clone()).unwrap();
    assert_eq!(rt.preferences_ref().keys[0], InputKey::F);
    let id = "level.magic_carpet_2.night_spire";
    rt.start_mission(Some(id), false).unwrap();
    let mission = assets.mission_by_id(id).unwrap();
    let mut game = GameplayState::new();
    game.reset_for_level(Some(id), Some(mission.source_internal_index), Some(&mission.pause_profile),
        &rt, &mixer).unwrap();
    let before = rt.session_snapshot_for_test().unwrap()["value"]["player_motion"]["target_speed"]
        .as_i64().unwrap();
    game.tick(34_000, &HashSet::from([SC_F]), &mut rt, &assets, &mixer, &mut speech);
    let after = rt.session_snapshot_for_test().unwrap()["value"]["player_motion"]["target_speed"]
        .as_i64().unwrap();
    let replay: serde_json::Value = serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
    let command = &replay["operations"].as_array().unwrap().last().unwrap()["command"];
    assert_eq!(command["longitudinal"], "accelerate");
    assert!(after > before, "rebound Forward must raise the source target speed: {before} -> {after}");
    eprintln!("cold-rebound Forward produced Accelerate and target speed {before} -> {after}");
}
