#[test]
fn dynamically_produced_objective_switch_reads_source_row_zero() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};

    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/settlement-20261105-integration/owner-closed-v6/level1"),
        PathBuf::from,
    );
    let campaign = CampaignSession::open(package, CampaignSelection::LEVEL1)
        .expect("real Level 1 package");
    for permuted_header in [false, true] {
        let mut session = campaign.simulation().clone();
        // Real group 1 constructs selector-32 feature 99. Its completion
        // broadcasts group 2, which contains features 105 and 231.
        session.activate_authored_group_prerequisite_for_test(1).unwrap();
        let source = *session.world_objects().authored_model32().iter()
            .find(|row| row.active && row.authored_index == 99)
            .expect("authored group 1 must construct feature 99");
        assert_eq!((source.stage_tag, source.objective_stage_index), (2, 0));
        session.runtime.objectives[0].stage_selectors[0] = 0;
        session.runtime.objectives[1].stage_selectors[0] = 2;
        if permuted_header {
            session.players[0].active_player_index = -1;
            session.players[0].record[40] = 1;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(!session.world_objects().authored_model32().iter()
            .find(|row| row.authored_index == 99).unwrap().fired,
            "completion of row one must not trigger the switch");
        session.runtime.objectives[0].stage_selectors[0] = 2;
        session.runtime.objectives[1].stage_selectors[0] = 1;
        let mut published = false;
        for _ in 0..8 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            published |= session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 2, authored_indices, .. }
                    if *source_slot == source.source_entity_index
                        && authored_indices.as_ref() == [105, 231]));
            if published { break; }
        }
        assert!(published, "real dynamic switch must consume completed row zero; permuted={permuted_header}");
        assert!(session.world_objects().authored_model32().iter()
            .any(|row| row.authored_index == 105));
        assert_eq!(session.runtime.objectives[1].done, 0);
    }
}
