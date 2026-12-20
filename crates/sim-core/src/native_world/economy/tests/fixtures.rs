use crate::native_world::tests::level_two_fixture_path;
use crate::native_world::*;

pub(super) fn level_two_possession_lifecycle_session() -> Mc2Simulation {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component")
        .level2_reset_session()
        .expect("Level 2 possession lifecycle session")
}

pub(super) fn wait_for_real_castle_defender(
    campaign: &mut crate::campaign::CampaignSession,
    root: u16,
) -> (u16, u32) {
    for _ in 0..16 {
        let sim = campaign.simulation();
        let slot = sim
            .world_objects()
            .castle_at(root)
            .map_or(0, |castle| castle.defender_slots[0]);
        if slot != 0
            && sim.world_objects().castle_children().iter().any(|child| {
                child.source_entity_index == slot
                    && child.active
                    && (child.source_class, child.model, child.action) == (3, 3, 9)
                    && child.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            })
        {
            assert!(
                sim.campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .any(|row| row.entity_index == slot),
                "the naturally scheduled Castle collector must reach world presentation"
            );
            return (slot, sim.world_objects().slot_generation(slot));
        }
        campaign.step(PlayerCommand::default(), 0);
    }
    panic!("the live authored Castle did not schedule its ordinary collector");
}

pub(super) fn castle_owner_package(relative: &str) -> PathBuf {
    std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"))
        .join("generated")
        .join(relative)
}

pub(super) fn assert_final_castle_defender_hidden(
    campaign: &crate::campaign::CampaignSession,
    root: u16,
    defender: (u16, u32),
) {
    let sim = campaign.simulation();
    assert_eq!(
        sim.world_objects()
            .castle_entry(root)
            .expect("same-pass Castle root")
            .defender_slots,
        [0; 3],
        "the final source tail clears the owner's collector relations"
    );
    if sim.world_objects().slot_generation(defender.0) == defender.1 {
        assert!(
            sim.world_objects()
                .castle_children()
                .iter()
                .any(|child| child.source_entity_index == defender.0
                    && child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0),
            "the current source collector must be hidden for reclaim"
        );
        assert!(
            sim.campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != defender.0),
            "the removed collector must leave the live world presentation"
        );
    }
}
