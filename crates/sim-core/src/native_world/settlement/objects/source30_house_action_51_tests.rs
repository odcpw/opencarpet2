use super::*;
use crate::{
    PlayerCommand,
    campaign::{CampaignSession, spec::CampaignSelection},
    house::{HOUSE_TERRAIN_TO_LIVE_ACTION, HouseState, HouseStepEvent},
    native_world::Mc2DispatchEvent,
};
use std::{collections::BTreeMap, path::PathBuf};

#[test]
fn actual_source30_open_keeps_action51_house_state_and_runs_its_build_consumer() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-paj2-source30-campaign-package");
    let mut session = CampaignSession::open(
        &package,
        CampaignSelection::secret_destination(30).expect("source30 selection"),
    )
    .expect("actual source30 campaign reset opens");

    let source = session
        .inspection()
        .entities()
        .get(4)
        .expect("source30 house entity 4");
    assert!(source.active);
    assert_eq!((source.class, source.model), (10, 45));
    assert_eq!(source.action, HOUSE_TERRAIN_TO_LIVE_ACTION);
    assert_eq!(source.record_bytes()[73], HOUSE_TERRAIN_TO_LIVE_ACTION);

    let house = session
        .simulation()
        .ordinary()
        .houses()
        .iter()
        .find(|house| house.entity_index == 4)
        .copied()
        .expect("source30 action51 row materialized into HouseFamily");
    assert_eq!(house.action, HOUSE_TERRAIN_TO_LIVE_ACTION);
    assert_eq!(house.source_id, source.source_id);
    assert_eq!(house.control_flags, source.control_flags);
    assert_eq!((house.life, house.max_life), (source.life, source.max_life));
    assert_eq!(house.phase, source.phase);
    assert_eq!(house.position, source.position);
    assert_eq!(house.build_tail, source.record_bytes()[59]);
    assert_eq!(house.building_index, source.record_bytes()[74]);
    assert_eq!(
        session
            .simulation()
            .ordinary()
            .house_parameters
            .get(&house.building_index),
        Some(&house.parameter)
    );
    assert!(
        session
            .simulation()
            .ordinary()
            .house_build_footprints
            .contains_key(&house.building_index)
    );

    let parameters = BTreeMap::from([(house.building_index, house.parameter)]);
    let mut unsupported = (*source).clone();
    unsupported.action = u8::MAX;
    assert!(HouseState::from_campaign_snapshot(&unsupported, &parameters).is_err());

    session.step(PlayerCommand::default(), 0);
    let first_dispatch = session.simulation().dispatch_events();
    assert!(first_dispatch.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::House { source_slot: 4, events, .. }
            if events.iter().any(|event| matches!(
                event,
                HouseStepEvent::ConstructionPass { .. }
                    | HouseStepEvent::ConstructionCompleted { .. }
            ))
    )));
    assert!(
        !first_dispatch
            .iter()
            .any(|event| matches!(event, Mc2DispatchEvent::Error { source_slot: 4, .. }))
    );

    session.step(PlayerCommand::default(), 0);
    let next_source = &session.simulation().entities()[4];
    let next_house = session
        .simulation()
        .ordinary()
        .houses()
        .iter()
        .find(|house| house.entity_index == 4)
        .expect("source30 house remains joined through the next dispatch pass");
    assert_eq!(next_source.action, next_house.action);
    assert_eq!(
        (next_source.life, next_source.max_life),
        (next_house.life, next_house.max_life)
    );
    assert_eq!(next_source.phase, next_house.phase);
    assert!(
        !session
            .simulation()
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, Mc2DispatchEvent::Error { source_slot: 4, .. }))
    );
}
