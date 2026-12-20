use super::*;
use std::fs;

#[test]
fn report_retains_rejected_spell_then_accepted_flight_before_a_presentation_failure() {
    let root = crate::find_repo_root().unwrap();
    let profile = crate::TemporaryProfile::new(&root, "sdl-play-report").unwrap();
    let generated = root.join("private/generated");
    let assets = FrontendAssets::load(&generated).unwrap();
    let mut speech = SpeechBank::open(&generated);
    let mixer = AudioMixer::new_headless();
    let mut runtime = Runtime::bootstrap_with_profile(&root, true, profile.0.clone()).unwrap();
    runtime
        .start_mission(Some("level.magic_carpet_2.night_spire"), false)
        .unwrap();
    let mut game = GameplayState::new();
    game.bind_active_session(
        MissionEntry::New,
        &mut runtime,
        &assets,
        &mixer,
        &mut speech,
    )
    .unwrap();
    game.pending_spell = Some(SpellInput::Assign {
        spell: "spell.volcano".to_owned(),
        tier: 0,
        hand: "left",
    });
    let tick = runtime.session_counters().unwrap().1;
    game.tick(
        33_333,
        &HashSet::new(),
        &mut runtime,
        &assets,
        &mixer,
        &mut speech,
    );
    assert_eq!(runtime.session_counters().unwrap().1, tick + 1);

    let error = runtime
        .render_high_scene(&mut [], &mut [], false)
        .unwrap_err();
    runtime.report_failure("presentation", &error);
    let report = runtime.mark_play_report().unwrap();
    let records: Vec<serde_json::Value> = fs::read_to_string(report.join("journal.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let outcomes: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "outcome")
        .collect();
    let attempts: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "attempt")
        .collect();
    assert_eq!(
        attempts[0]["operation"]["input"]["assign_spell"]["spell_id"],
        "spell.volcano"
    );
    assert!(outcomes[0]["error"].as_str().unwrap().contains("acquired"));
    assert_eq!(attempts[1]["operation"]["action"], "step");
    assert!(
        attempts[1]["operation"]["input"]
            .get("assign_spell")
            .is_none()
    );
    assert!(outcomes[1]["error"].is_null());
    assert_eq!(records.last().unwrap()["phase"], "presentation");
    assert!(report.join("final.mcs").is_file());
    if let Some(output) = std::env::var_os("MC_RECOVERED_REPORT_OUTPUT") {
        // An optional separate CLI invocation can qualify these exact native bytes.
        fs::rename(&report, output).unwrap();
    }
}
