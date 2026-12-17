use super::*;
use crate::audio::{AudioMixer, SpeechBank};
use crate::joystick::{InputContext, JoystickInput};
use crate::sdl::{SC_ESCAPE, SC_RETURN, SdlHost};
use std::collections::VecDeque;
use std::ffi::c_void;

fn key(scancode: i32) -> Event {
    Event::KeyDown {
        scancode,
        keycode: 0,
        repeat: false,
    }
}

#[test]
#[ignore = "requires an isolated SDL host and its virtual joystick"]
fn virtual_joystick_calibrates_selects_digital_and_cancels_missing_device() {
    unsafe extern "C" {
        fn SDL_JoystickAttachVirtual(kind: i32, axes: i32, buttons: i32, hats: i32) -> i32;
        fn SDL_JoystickDetachVirtual(index: i32) -> i32;
        fn SDL_JoystickOpen(index: i32) -> *mut c_void;
        fn SDL_JoystickClose(joystick: *mut c_void);
        fn SDL_JoystickSetVirtualAxis(joystick: *mut c_void, axis: i32, value: i16) -> i32;
        fn SDL_JoystickSetVirtualButton(joystick: *mut c_void, button: i32, value: u8) -> i32;
        fn SDL_JoystickUpdate();
    }
    let sdl = SdlHost::init("Virtual joystick calibration", 640, 480).unwrap();
    assert!(sdl.joystick_state().is_none());
    let device = unsafe { SDL_JoystickAttachVirtual(4, 3, 6, 0) };
    assert!(device >= 0);
    let stick = unsafe { SDL_JoystickOpen(device) };
    assert!(!stick.is_null());
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-joystick-setup").unwrap();
    let profile = scratch.0.join("profile");
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut rt = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let mut ui = FrontendUi::new();
    ui.open_source_joystick(&rt);
    ui.observe_joystick_setup(sdl.joystick_state());
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    ui.advance_confirmation(400_000, &mut rt, &assets);
    ui.advance_confirmation(400_000, &mut rt, &assets);
    for value in [-24_000, 24_000] {
        assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, 0, value) }, 0);
        assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, 1, value) }, 0);
        unsafe { SDL_JoystickUpdate() };
        ui.observe_joystick_setup(sdl.joystick_state());
    }
    for axis in 0..2 {
        assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, axis, 0) }, 0);
    }
    unsafe { SDL_JoystickUpdate() };
    ui.observe_joystick_setup(sdl.joystick_state());
    assert_eq!(unsafe { SDL_JoystickSetVirtualButton(stick, 0, 1) }, 0);
    unsafe { SDL_JoystickUpdate() };
    ui.observe_joystick_setup(sdl.joystick_state());
    assert_eq!(unsafe { SDL_JoystickSetVirtualButton(stick, 0, 0) }, 0);
    unsafe { SDL_JoystickUpdate() };
    ui.observe_joystick_setup(sdl.joystick_state());
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert_eq!(rt.preferences_ref().input_device, InputDevice::Joystick);
    assert_eq!(
        rt.preferences_ref().joystick_calibration,
        Some(JoystickCalibration {
            minimum: [-24_000; 2],
            center: [0; 2],
            maximum: [24_000; 2]
        })
    );
    ui.open_source_joystick(&rt);
    ui.observe_joystick_setup(sdl.joystick_state());
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_DOWN), &assets));
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert_eq!(
        rt.preferences_ref().joystick_response,
        JoystickResponse::Digital
    );
    let mut producer = JoystickInput::default();
    let mut events = VecDeque::new();
    let context = || InputContext {
        spells: false, map: false, console: false, menu_height: 480,
        focused: true,
        steering: true,
        in_mission: true,
        pointer: (320, 240),
        elapsed_us: 33_333,
    };
    assert_eq!(unsafe { SDL_JoystickSetVirtualAxis(stick, 0, 13_000) }, 0);
    unsafe { SDL_JoystickUpdate() };
    let flight = producer
        .update(
            sdl.joystick_state(),
            rt.preferences_ref(),
            context(),
            &mut events,
        )
        .unwrap();
    assert_eq!(flight.roll, 127);
    ui.open_source_joystick(&rt);
    ui.observe_joystick_setup(sdl.joystick_state());
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_UP), &assets));
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    ui.advance_confirmation(400_000, &mut rt, &assets);
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.joystick_calibration_active());
    unsafe { SDL_JoystickClose(stick) };
    assert_eq!(unsafe { SDL_JoystickDetachVirtual(device) }, 0);
    assert!(
        sdl.joystick_state().is_none(),
        "SDL reports the detached device"
    );
    ui.observe_joystick_setup(sdl.joystick_state());
    assert!(
        !ui.joystick_calibration_active(),
        "disconnect returns to the chooser"
    );
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_RETURN), &assets));
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.confirmation_open());
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert!(ui.handle_confirmation(&key(SC_ESCAPE), &assets));
    ui.advance_confirmation(400_000, &mut rt, &assets);
    assert_eq!(
        rt.preferences_ref().joystick_response,
        JoystickResponse::Digital
    );
    rt.start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    let mut game = crate::gameplay::GameplayState::new();
    game.bind_active_session(
        crate::gameplay::MissionEntry::New,
        &mut rt,
        &assets,
        &mixer,
        &mut speech,
    )
    .unwrap();
    game.set_joystick(Some(flight));
    for _ in 0..3 {
        game.tick(
            33_333,
            &std::collections::HashSet::new(),
            &mut rt,
            &assets,
            &mixer,
            &mut speech,
        );
    }
    let replay: serde_json::Value =
        serde_json::from_slice(&rt.save_replay_json().unwrap()).unwrap();
    assert_eq!(
        replay["operations"].as_array().unwrap().last().unwrap()["command"]["roll_axis"],
        127
    );
    drop(rt);
    let cold = Runtime::bootstrap_with_profile(&root, false, profile).unwrap();
    assert_eq!(
        cold.preferences_ref().joystick_response,
        JoystickResponse::Digital
    );
    assert_eq!(
        cold.preferences_ref().joystick_calibration.unwrap().maximum,
        [24_000; 2]
    );
}
