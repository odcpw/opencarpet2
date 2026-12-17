use super::*;

#[test]
fn alliance_promotes_legacy_skeleton_without_reallocating_its_source_address() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let feature = session.session.state.live.mission.authored_features().iter()
        .find(|feature| feature.kind == 5 && feature.subtype == 9).copied().unwrap();
    let position = feature.world_position(session.canonical_terrain().ground_height(feature.world_position(0)));
    let particles = session.session.definition.presentation.particles.clone();
    let parameters = session.session.definition.presentation.entity_parameters.clone();
    let live = &mut session.session.state.live;
    let owner = live.core.state.entity_index;
    let source = live.arena.objects.allocate_authored_skeleton(feature.index, position, 1234, &live.terrain).unwrap();
    assert_eq!((source.max_life, source.life, source.mana),
        (1234, 1234, crate::level_definition::SKELETON_CLASS_PROPERTIES.max_life >> 1));
    let slot = source.source_entity_index;
    let handle = live.arena.handle(slot).unwrap();
    // The typed carrier cannot run a partial movement callback: promotion is
    // required before any phase or position changes.
    assert!(!live.arena.objects.step_authored_class5_slot(slot, &live.terrain));
    assert_eq!(live.arena.authored_class5().iter().find(|row| row.source_entity_index == slot), Some(&source));
    let free = live.arena.objects.slots.free_slots.clone();
    let phase_counter = live.arena.objects.class5_model9_constructor_phase;
    let links = (live.arena.map_chains.old_map_entity(slot), live.arena.map_chains.next_entity(slot));
    assert!(live.arena.promote_authored_skeleton(slot, &particles, &parameters[80]).unwrap());
    assert_eq!(live.arena.handle(slot), Some(handle));
    assert_eq!(live.arena.objects.slots.free_slots, free);
    assert_eq!(live.arena.objects.class5_model9_constructor_phase, phase_counter);
    assert_eq!((live.arena.map_chains.old_map_entity(slot), live.arena.map_chains.next_entity(slot)), links);
    assert!(!live.arena.authored_class5().iter().any(|row| row.source_entity_index == slot));
    let row = &live.arena.entities[usize::from(slot)];
    assert_eq!((row.life, row.mana, row.entity_rng, row.position), (source.life, source.mana, source.entity_rng, source.position));
    let effect = crate::native_world::alliance_spell::construct_impact(&mut live.arena, &mut live.terrain).unwrap();
    let row = &mut live.arena.entities[usize::from(effect)];
    row.source_id = owner;
    row.record[74] = 32;
    row.subspell_index = 40;
    row.record[154..156].copy_from_slice(&slot.to_le_bytes());
    let impact = crate::native_world::alliance_spell::step_impact(&mut live.arena, effect, &[slot]).unwrap();
    assert_eq!(impact.affected_entities, [slot]);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let row = &session.session.state.live.arena.entities[usize::from(slot)];
    assert_eq!(session.session.state.live.arena.handle(slot), Some(handle));
    assert_eq!(row.record[77], 14);
    assert!(session.cf10_production_schedule_receipts().iter().any(|receipt| matches!(
        receipt, crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot: visited, .. } if *visited == slot
    )));
    assert!(!session.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::Error { source_slot, .. } if *source_slot == slot)));
}

#[derive(Clone, Copy, Default)]
struct MovementWorld {
    material: u32,
    ceiling: Option<i16>,
    blocked_tile: Option<(u8, u8)>,
    steep_corner: Option<(u8, u8, i16)>,
}

impl FlightWorld for MovementWorld {
    fn ground_height(&self, position: Position) -> i16 {
        self.steep_corner
            .filter(|&(x, y, _)| (position.x >> 8, position.y >> 8) == (u16::from(x), u16::from(y)))
            .map_or(0, |(_, _, height)| height)
    }
    fn ceiling_height(&self, _: Position) -> Option<i16> { self.ceiling }
    fn material_mask(&self, _: Position) -> u32 { self.material }
    fn angle_flags(&self, _: crate::Tile) -> u8 { 0 }
    fn cave_collision_blocked(&self, position: Position) -> bool {
        self.blocked_tile == Some(((position.x >> 8) as u8, (position.y >> 8) as u8))
    }
}

#[test]
fn promoted_skeleton_uses_authoritative_collision_and_retry_rules() {
    use campaign_shared_families::{construct_skeleton_source, step_model9_source_movement, ParticlePose};

    let origin = Position { x: 0x00f0, y: 0x01f0, z: 0 };
    let pose = ParticlePose { animation_limit: 1, array_yaw: 128, array_pitch: 128,
                              array_roll: 128, array_fov: 128 };
    let mut original = construct_skeleton_source(10, 0x1234, origin, 0, 30, pose);
    original.set_source_action(73);
    original.set_actual_speed(512);
    original.set_yaw(0);
    original.set_source_roll(1024);
    let mut first = origin;
    crate::move_entity(&mut first, 0, 0, 512);
    let first_tile = ((first.x >> 8) as u8, (first.y >> 8) as u8);

    let mut retry = original.clone();
    let outcome = step_model9_source_movement(&mut retry, &MovementWorld {
        blocked_tile: Some(first_tile), ..MovementWorld::default()
    }).unwrap();
    assert_eq!(outcome, (true, 2, false));
    let mut expected = origin;
    crate::move_entity(&mut expected, 341, 0, 512);
    assert_eq!(retry.position, expected);
    assert_eq!(retry.yaw, 363);

    // Descriptor 80's slope threshold is 20, in source height units.
    for (height, should_move_first) in [(608, true), (640, false)] {
        let mut row = original.clone();
        let world = MovementWorld {
            steep_corner: Some((first_tile.0.wrapping_add(1), first_tile.1, height)),
            ..MovementWorld::default()
        };
        let (_, attempts, _) = step_model9_source_movement(&mut row, &world).unwrap();
        assert_eq!(attempts == 1, should_move_first, "corner height {height}");
    }

    // Unpermitted material and insufficient cave clearance block all retries.
    for world in [MovementWorld { material: 1, ..MovementWorld::default() },
                  MovementWorld { ceiling: Some(127), ..MovementWorld::default() }] {
        let mut row = original.clone();
        assert_eq!(step_model9_source_movement(&mut row, &world).unwrap(), (false, 4, true));
        assert_eq!((row.position, row.life), (origin, -1));
    }
}
