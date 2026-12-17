use super::*;

#[test]
fn flight_and_pause_record_the_wall_clock_even_when_physics_catch_up_is_limited() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-mission-clock").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mixer = AudioMixer::new_headless();
    let mut speech = SpeechBank::open(&generated);
    let mut runtime = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    runtime
        .start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(crate::gameplay::MissionEntry::New, &mut runtime, &assets, &mixer, &mut speech)
        .unwrap();

    let keys = HashSet::new();
    for elapsed in [350_000, 16_667, 16_667] {
        game.tick(elapsed, &keys, &mut runtime, &assets, &mixer, &mut speech);
    }
    runtime.toggle_pause().unwrap();
    game.tick(700_000, &keys, &mut runtime, &assets, &mixer, &mut speech);

    let save: serde_json::Value =
        serde_json::from_slice(&runtime.save_replay_json().unwrap()).unwrap();
    let operations = save["operations"].as_array().unwrap();
    let active: Vec<_> = operations
        .iter()
        .filter(|op| op["operation"] == "step")
        .map(|op| op["command"]["elapsed_centiseconds"].as_u64().unwrap())
        .collect();
    let paused: Vec<_> = operations
        .iter()
        .filter(|op| op["operation"] == "paused_frame")
        .map(|op| op["elapsed_centiseconds"].as_u64().unwrap())
        .collect();
    assert_eq!(active, [28, 3, 3, 4]);
    assert_eq!(paused, [63, 3, 4]);
}
