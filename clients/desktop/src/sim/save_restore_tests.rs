use super::*;

#[test]
fn fresh_and_previously_played_title_use_their_correct_source_context() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-warm-title").unwrap();
    let profile = scratch.0.clone();
    let mut original = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    let baseline_preferences = original.preferences();
    original.apply_preferences(&baseline_preferences).unwrap();
    original
        .start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    original
        .step_session(
            &json!({"assign_spell": {"spell_id": "spell.fireball", "tier": 0, "hand": "left"}}),
        )
        .unwrap();
    let saved = original.save_replay_json().unwrap();
    let before_profile = std::fs::read(profile.join("player-preferences.json")).unwrap();
    let before_handle = original.handle;
    let before_identity = original.identity.clone();
    let mut mismatched = original.preferences();
    mismatched.music_volume = 33;
    assert!(
        original
            .load_game_state_with_preferences(&saved, Some(&mismatched))
            .is_err(),
        "a named slot cannot pair preferences with a playing replay"
    );
    assert_eq!(original.handle, before_handle);
    assert_eq!(original.identity, before_identity);
    assert_eq!(
        std::fs::read(profile.join("player-preferences.json")).unwrap(),
        before_profile
    );
    original.toggle_pause().unwrap();
    let paused_save = original.save_replay_json().unwrap();
    let paused_identity = original.identity.clone();
    let mut invalid_preferences = original.preferences();
    invalid_preferences.music_volume = 200;
    assert!(
        original
            .load_game_state_with_preferences(&paused_save, Some(&invalid_preferences))
            .is_err(),
        "invalid preferences cannot alter a live paused owner or its profile"
    );
    assert_eq!(original.handle, before_handle);
    assert_eq!(original.identity, paused_identity);
    assert_eq!(
        std::fs::read(profile.join("player-preferences.json")).unwrap(),
        before_profile
    );
    original.toggle_pause().unwrap();
    let flash = |rt: &Runtime| {
        rt.session_snapshot_for_test().unwrap()["value"]["player_hand_selection_flash_ticks"]
            .clone()
    };
    assert_eq!(flash(&original), json!([8, 0]));
    original
        .step_session(
            &json!({"assign_spell": {"spell_id": "spell.fireball", "tier": 0, "hand": "right"}}),
        )
        .unwrap();
    assert_eq!(flash(&original), json!([7, 8]));
    original.return_to_title().unwrap();
    assert_eq!(original.mode(), "title");

    let mut cold = Runtime::bootstrap_with_profile(&root, false, profile.clone()).unwrap();
    assert_eq!(cold.mode(), "title");
    cold.load_replay_json(&saved).unwrap();
    assert_eq!(
        flash(&cold),
        json!([8, 0]),
        "fresh title retains the saved globals"
    );
    original.load_replay_json(&saved).unwrap();
    assert_eq!(
        flash(&original),
        json!([7, 8]),
        "played title preserves its process globals"
    );
}
