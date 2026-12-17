use super::*;

#[test]
fn configured_imported_villager_mana_reaches_scheduled_death_and_collection() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let player = session.state.entity_index;
    let slot = 77;
    let handle = session.source_arena().handle(slot).unwrap();
    {
        let live = &mut session.session.state.live;
        let row = live
            .ordinary
            .villagers
            .villagers_mut()
            .iter_mut()
            .find(|row| row.entity_index == slot)
            .unwrap();
        assert_eq!(row.mana, 0);
        // Explicit configured removal-state control of the imported
        // Villager carrier. Its ordinary reset/death path is unchanged.
        row.mana = 731;
        row.owner_entity_index = player;
        row.action = crate::villager::VILLAGER_REMOVAL_ACTION;
        row.publish_source(&mut live.arena.entities[usize::from(slot)]);
    }
    let mut death = None;
    for pass in 0..16 {
        let before = session
            .ordinary()
            .villagers()
            .iter()
            .find(|row| row.entity_index == slot)
            .unwrap()
            .clone();
        let event_start = session.world_objects().events().len();
        session.step_level2_source_pass((pass % 3) as u8);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        if before.phase & 7 == 0 {
            death = Some((before, event_start));
            break;
        }
        assert!(
            session
                .ordinary()
                .villagers()
                .iter()
                .find(|row| row.entity_index == slot)
                .unwrap()
                .active
        );
    }
    let (before, event_start) = death.expect("actual phase-gated imported Villager death");
    let after = session
        .ordinary()
        .villagers()
        .iter()
        .find(|row| row.entity_index == slot)
        .unwrap();
    assert!(!after.active);
    assert_eq!(
        (after.rng, after.owner_entity_index),
        (crate::villager::next_rng(before.rng), 0)
    );
    assert!(session.entities()[usize::from(slot)].drawing_disabled());
    assert_eq!(session.source_arena().handle(slot), Some(handle));
    let events = &session.world_objects().events()[event_start..];
    let (sphere_order, sphere_id) = events
        .iter()
        .enumerate()
        .find_map(|(index, event)| match event {
            EconomyEvent::ManaSphereSpawned {
                sphere_id,
                source_entity_index,
                mana: 731,
            } if *source_entity_index == slot => Some((index, *sphere_id)),
            _ => None,
        })
        .expect("imported Villager death allocates configured full mana");
    let burst_order = events
        .iter()
        .position(|event| {
            matches!(event,
        EconomyEvent::DeathBurstSpawned { parent_entity_index, .. }
            if *parent_entity_index == slot)
        })
        .unwrap();
    assert!(sphere_order < burst_order);
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.id == sphere_id)
        .unwrap();
    assert_eq!(
        (
            sphere.mana,
            sphere.owner_entity_index,
            sphere.player_entity_index
        ),
        (731, player, player)
    );
    assert!(sphere.active && !sphere.pending_delete);
    let (sphere_slot, position) = (sphere.source_entity_index, sphere.position);
    assert!(session.source_arena().handle(sphere_slot).is_some());
    // The collector is a focused supplied control at the real output;
    // absorption and its amount are the production consumer.
    let arena = &mut session.session.state.live.arena;
    let carrier = arena
        .spawn_mana_carrier(position, player, sphere_id)
        .unwrap();
    assert!(arena.absorb_sphere_into_carrier(sphere_slot, carrier));
    assert!(arena.events().iter().any(|event| matches!(event,
        EconomyEvent::ManaSphereCollected { sphere_id: id, carrier_id, mana: 731 }
            if *id == sphere_id && *carrier_id == u32::from(carrier))));
    session.step_level2_source_pass(0);
    assert_ne!(session.source_arena().handle(slot), Some(handle));
}
