#[test]
fn serialized_pending_stage_preempts_selector_and_completes_with_presentation() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    session.runtime.stage_index = 1;
    session.runtime.stages[0].flags = 3;
    session.runtime.bytes[193] = 3;
    session.runtime.objectives[0] = RuntimeObjective {
        is_level_end: 0,
        text_selector: 0,
        done: 1,
        // The flag has priority even when this stage is not open.
        stage_selectors: [0; 8],
    };
    session.runtime.objective_presentation_phase = 0;
    let saved = serde_json::to_vec(&session.session.state.live.core.runtime).unwrap();
    let restored: RuntimeSnapshot = serde_json::from_slice(&saved).unwrap();
    session.session.state.live.core.runtime = restored;

    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.objectives[0].done, 0);
    assert_eq!(session.runtime.stages[0].flags, 3, "pause defers consumption");
    assert_eq!(session.runtime.bytes()[193], 3);

    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.stages[0].flags, 1, "binding bit is preserved");
    assert_eq!(session.runtime.bytes()[193], 1, "saved byte follows typed state");
    assert_eq!(session.runtime.objectives[0].stage_selectors[0], 2);
    assert_eq!(session.runtime.objectives[0].is_level_end, 1);
    assert_eq!(session.runtime.objective_presentation_phase, 1);
    let saved_again = serde_json::to_vec(&session.session.state.live.core.runtime).unwrap();
    let restored_again: RuntimeSnapshot = serde_json::from_slice(&saved_again).unwrap();
    assert_eq!(restored_again.stages[0].flags, 1);
    assert_eq!(restored_again.bytes()[193], 1);
    assert_eq!(restored_again.objectives[0].is_level_end, 1);
}
