#[test]
fn source_pool_preserves_reclaim_stack_and_explicit_rebuild_order() {
    let mut pool = Level1SourcePool::from_free_stack(&[3, 2, 1]).unwrap();
    assert_eq!(pool.allocate(SourceOccupant::PlayerFireball(10)), Some(1));
    assert_eq!(pool.allocate(SourceOccupant::Possession(11)), Some(2));
    assert_eq!(pool.occupant(1), Some(SourceOccupant::PlayerFireball(10)));

    assert!(pool.release_occupant(SourceOccupant::PlayerFireball(10)));
    assert_eq!(
        pool.allocate(SourceOccupant::FireballImpact(12)),
        Some(1),
        "ordinary reclamation pushes without rebuilding the stack"
    );

    assert!(pool.release_occupant(SourceOccupant::Possession(11)));
    assert!(pool.release_occupant(SourceOccupant::FireballImpact(12)));
    pool.rebuild_free_stack();
    assert_eq!(
        pool.allocate(SourceOccupant::ManaSphere(13)),
        Some(1),
        "authored activation rebuild restores lowest-free allocation"
    );
    assert_eq!(pool.allocate(SourceOccupant::ManaCarrier(14)), Some(2));
    assert_eq!(pool.occupant(0), Some(SourceOccupant::Reserved));
}

#[test]
fn disabled_slots_remain_occupied_until_ascending_next_turn_reclaim() {
    let mut pool = Level1SourcePool::from_free_stack(&[9, 3]).unwrap();
    assert_eq!(pool.allocate(SourceOccupant::PlayerFireball(10)), Some(3));
    assert_eq!(pool.allocate(SourceOccupant::Possession(11)), Some(9));
    assert!(pool.disable_slot(9));
    assert!(pool.disable_slot(3));
    assert_eq!(pool.occupant(3), Some(SourceOccupant::PlayerFireball(10)));
    assert_eq!(pool.occupant(9), Some(SourceOccupant::Possession(11)));
    assert_eq!(
        pool.allocate(SourceOccupant::FireballImpact(12)),
        None,
        "disabled records are not allocatable during the deletion pass"
    );

    assert_eq!(pool.reclaim_disabled_ascending(), [3, 9]);
    assert_eq!(
        pool.allocate(SourceOccupant::FireballImpact(12)),
        Some(9),
        "ascending reclaim appends slots so the highest reclaimed slot pops first"
    );
}

#[test]
fn reclaiming_a_replaceable_source_slot_preserves_fallback_birth_order() {
    let mut pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    for slot in 1..=4 {
        pool.mark_replaceable(slot);
    }
    pool.rebuild_free_stack();
    assert_eq!(pool.replaceable_stack, [4, 3, 2, 1]);

    for immediate in [false, true] {
        let mut pool = pool.clone();
        if immediate {
            assert!(pool.reclaim_slot_immediately(3));
        } else {
            assert!(pool.disable_slot(3));
            assert_eq!(pool.reclaim_disabled_ascending(), [3]);
        }
        assert_eq!(pool.raw_replaceable_cursor, 2);
        assert_eq!(pool.allocate(SourceOccupant::Possession(1)), Some(3));
        for (id, expected_slot) in [(2, 2), (3, 1), (4, 4)] {
            assert_eq!(
                pool.allocate(SourceOccupant::Possession(id)),
                Some(expected_slot)
            );
        }
        assert_eq!(pool.raw_replaceable_cursor, -1);
        assert_eq!(pool.allocate(SourceOccupant::Possession(5)), None);
    }
}

#[test]
fn source_pool_rejects_duplicate_or_sentinel_free_slots() {
    assert!(Level1SourcePool::from_free_stack(&[2, 2, 1]).is_err());
    assert!(Level1SourcePool::from_free_stack(&[2, 0, 1]).is_err());
}

#[test]
fn complete_reset_projection_preserves_fields_and_uses_replaceable_fallback() {
    let mut slots = (0..ENTITY_POOL_SIZE)
        .map(|index| SourceSlot {
            index: u16::try_from(index).unwrap(),
            active: index != 0,
            class: 7,
            model: 8,
            action: 9,
            phase: 10,
            entity_rng: 11,
            control_flags: 0,
        })
        .collect::<Vec<_>>();
    slots[3].control_flags = SOURCE_REPLACEABLE_FLAG;
    slots[9].control_flags = SOURCE_REPLACEABLE_FLAG;

    let mut pool = Level1SourcePool::from_reset_slots(&slots).unwrap();
    assert_eq!(
        pool.allocate(SourceOccupant::PlayerFireball(10)),
        Some(3),
        "with no free slots NewEvent_4A050 uses the lowest replaceable source slot"
    );
    assert_eq!(
        pool.allocate(SourceOccupant::Possession(11)),
        Some(9),
        "replaceable slots retain the descending-scan/pop allocation order"
    );

    let template = Level1MissionTemplate::decode_with_source_slots(
        &authored_bytes(),
        &FlatWorld,
        19_577,
        123,
        &slots,
    )
    .unwrap();
    let state = template.session(30_000, 5_000);
    assert_eq!(state.arena.slots[3], slots[3]);
    assert_eq!(state.arena.slots[9], slots[9]);
    assert_reset_from_authored_comparator_contract();
}

#[test]
fn inactive_replaceable_reset_slot_is_allocated_only_once() {
    let mut slots = (0..ENTITY_POOL_SIZE)
        .map(|index| SourceSlot {
            index: u16::try_from(index).unwrap(),
            active: index != 0,
            class: u8::from(index != 0),
            model: 0,
            action: 0,
            phase: 0,
            entity_rng: 0,
            control_flags: 0,
        })
        .collect::<Vec<_>>();
    slots[3].active = false;
    slots[3].class = 0;
    slots[3].control_flags = SOURCE_REPLACEABLE_FLAG;

    let mut pool = Level1SourcePool::from_reset_slots(&slots).unwrap();
    assert_eq!(pool.allocate(SourceOccupant::PlayerFireball(10)), Some(3));
    assert_eq!(
        pool.allocate(SourceOccupant::Possession(11)),
        None,
        "an inactive reset row cannot also remain in the replaceable stack"
    );
}

#[test]
fn replaceable_fallback_retires_the_imported_projection_once() {
    let mut slots = (0..ENTITY_POOL_SIZE)
        .map(|index| SourceSlot {
            index: u16::try_from(index).unwrap(),
            active: index != 0,
            class: u8::from(index != 0),
            model: 0,
            action: 0,
            phase: 0,
            entity_rng: 0,
            control_flags: 0,
        })
        .collect::<Vec<_>>();
    slots[3].control_flags = SOURCE_REPLACEABLE_FLAG;

    let template = Level1MissionTemplate::decode_with_source_slots(
        &authored_bytes(),
        &FlatWorld,
        19_577,
        0,
        &slots,
    )
    .unwrap();
    let mut mission = template.session(10_000, 1_000);
    assert!(mission.imported_source_slot_is_live(3));

    assert_eq!(
        mission
            .arena
            .pool
            .allocate(SourceOccupant::PlayerFireball(10)),
        Some(3)
    );
    assert!(!mission.imported_source_slot_is_live(3));
    assert_eq!(mission.take_reclaimed_imported_source_slots(), vec![3]);
    assert!(
        mission.take_reclaimed_imported_source_slots().is_empty(),
        "the typed imported payload must be retired exactly once"
    );
}

#[test]
fn mutable_imported_rows_are_synchronized_into_the_source_arena() {
    let slots = (0..ENTITY_POOL_SIZE)
        .map(|index| SourceSlot {
            index: u16::try_from(index).unwrap(),
            active: index != 0,
            class: u8::from(index != 0),
            model: 0,
            action: 0,
            phase: 0,
            entity_rng: u16::try_from(index).unwrap(),
            control_flags: 8,
        })
        .collect::<Vec<_>>();
    let template = Level1MissionTemplate::decode_with_source_slots(
        &authored_bytes(),
        &FlatWorld,
        19_577,
        0,
        &slots,
    )
    .unwrap();
    let mut mission = template.session(10_000, 1_000);

    mission.sync_imported_source_slot(50, true, 14, 9, 0x1234, 0x5678);
    assert_eq!(
        (
            mission.arena.slots[50].action,
            mission.arena.slots[50].phase,
            mission.arena.slots[50].entity_rng,
            mission.arena.slots[50].control_flags,
        ),
        (14, 9, 0x1234, 0x5678)
    );

    let player = FlightState {
        entity_index: 152,
        entity_phase: 37,
        position: LEVEL1_INITIAL_ZONE_SWITCH_CENTER,
        ..FlightState::default()
    };
    mission.begin_source_turn();
    mission.dispatch_source_slot(&FlatWorld, &player, 48, false, false, None);
    assert_eq!(mission.arena.slots[48].phase, 50);
    mission.dispatch_source_slot(&FlatWorld, &player, 112, false, false, None);
    assert_eq!(mission.arena.slots[112].phase, 1);
    mission.dispatch_source_slot(&FlatWorld, &player, 151, false, false, None);
    assert_eq!(mission.arena.slots[151].phase, 153);
    mission.dispatch_source_slot(&FlatWorld, &player, 152, false, false, None);
    assert_eq!(mission.arena.slots[152].phase, player.entity_phase);
}

#[test]
fn source_arena_hash_covers_pending_ownership_and_constructor_state() {
    let mission = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld)
        .unwrap()
        .session(10_000, 1_000);
    let baseline = mission.source_arena_hash_v1();

    let mut replaced = mission.clone();
    replaced.arena.pool.replaced_imported_slots.push(50);
    assert_ne!(replaced.source_arena_hash_v1(), baseline);

    let mut pending = mission.clone();
    pending.pending_source_slot_releases.push(48);
    assert_ne!(pending.source_arena_hash_v1(), baseline);

    let mut reclaimed = mission.clone();
    reclaimed.reclaimed_imported_source_slots.push(50);
    assert_ne!(reclaimed.source_arena_hash_v1(), baseline);

    let mut authored = mission.clone();
    authored.authored_allocations[0].state = AuthoredAllocationState::PendingDelete;
    assert_ne!(authored.source_arena_hash_v1(), baseline);

    let mut rng = mission.clone();
    rng.global_rng = rng.global_rng.wrapping_add(1);
    assert_ne!(rng.source_arena_hash_v1(), baseline);

    let mut identity = mission.clone();
    identity.next_effect_id = identity.next_effect_id.wrapping_add(1);
    assert_ne!(identity.source_arena_hash_v1(), baseline);

    let mut weak_building_mailbox = mission.clone();
    weak_building_mailbox
        .building_mailboxes
        .push(Level1BuildingMailbox {
            target_entity_index: 23,
            owner_entity_index: 152,
            payload: 0,
        });
    let mut strong_building_mailbox = weak_building_mailbox.clone();
    strong_building_mailbox.building_mailboxes[0].payload = 1;
    assert_ne!(
        weak_building_mailbox.source_arena_hash_v1(),
        strong_building_mailbox.source_arena_hash_v1(),
        "otherwise-identical action-77 payloads are future-affecting"
    );

    let mut weak_sphere_mailbox = mission.clone();
    weak_sphere_mailbox
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            50,
            Position {
                x: 20_000,
                y: 19_616,
                z: 100,
            },
            0,
            1,
            300,
            0,
        )
        .unwrap();
    weak_sphere_mailbox.mana_spheres[0].incoming_owner_entity_index = 152;
    let mut strong_sphere_mailbox = weak_sphere_mailbox.clone();
    strong_sphere_mailbox.mana_spheres[0].incoming_possession_payload = 1;
    assert_ne!(
        weak_sphere_mailbox.source_arena_hash_v1(),
        strong_sphere_mailbox.source_arena_hash_v1(),
        "otherwise-identical mana-sphere variant payloads are future-affecting"
    );

    let mut phase = mission;
    phase.model_phase_counters[1] = 1;
    assert_ne!(phase.source_arena_hash_v1(), baseline);
}

#[test]
fn ascending_cursor_steps_new_higher_slots_and_defers_new_lower_slots() {
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        yaw: 0,
        effective_pitch: 0,
        ..FlightState::default()
    };
    let make_mission = |free_slot| {
        Level1MissionTemplate::decode_with_runtime_context(
            &authored_bytes(),
            &FlatWorld,
            19_577,
            0,
            &[free_slot],
        )
        .unwrap()
        .session(30_000, 1_000)
    };

    let mut lower = make_mission(100);
    lower.step_with_fireball(&FlatWorld, &player, true);
    let lower_projectile = match lower.projectiles[0] {
        Level1Projectile::PlayerFireball(projectile) => projectile,
        _ => unreachable!(),
    };
    assert_eq!(lower_projectile.source_entity_index, 100);
    assert_eq!(
        lower_projectile.position.z,
        player.position.z.wrapping_add(100),
        "a source slot below the current player cursor waits for the next pass"
    );

    let mut higher = make_mission(200);
    higher.step_with_fireball(&FlatWorld, &player, true);
    let higher_projectile = match higher.projectiles[0] {
        Level1Projectile::PlayerFireball(projectile) => projectile,
        _ => unreachable!(),
    };
    assert_eq!(higher_projectile.source_entity_index, 200);
    assert_ne!(
        higher_projectile.position, lower_projectile.position,
        "a newly allocated higher source slot dispatches later in the same pass"
    );
}

#[test]
fn failed_dynamic_allocation_does_not_burn_presentation_identity() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 10_000);
    mission.next_effect_id = 700;
    mission.arena.pool.free_stack.clear();
    let player = FlightState {
        entity_index: 152,
        ..FlightState::default()
    };
    let mana_before = mission.player_mana;

    assert!(!mission.spawn_fireball(&player));
    assert_eq!(mission.next_effect_id, 700);
    assert_eq!(mission.player_mana, mana_before);
    assert!(mission.projectiles.is_empty());
}

#[test]
fn authored_allocation_only_records_preserve_source_slot_order_and_reuse() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);

    mission.activate_group(1);
    assert_eq!(mission.allocation_slot(31), Some(1));
    assert_eq!(mission.allocation_slot(99), Some(2));
    assert_eq!(mission.allocation_slot(175), Some(21));

    // The triggering switch remains live while its target group allocates.
    mission.activate_group(2);
    assert_eq!(mission.allocation_slot(105), Some(22));
    assert_eq!(mission.allocation_slot(231), Some(23));

    // Disable happens only after nested activation. The following source
    // cleanup makes slot 2 the lowest free slot for group 3.
    mission.mark_allocation_pending_delete(99);
    mission.activate_group(3);
    assert_eq!(mission.allocation_slot(99), Some(0));
    assert_eq!(mission.allocation_slot(101), Some(2));
    assert_eq!(mission.allocation_slot(102), Some(24));
    assert_eq!(mission.allocation_slot(103), Some(25));
    assert_eq!(mission.allocation_slot(106), Some(26));
    assert_eq!(mission.allocation_slot(109), Some(27));
    assert_eq!(mission.allocation_slot(153), Some(28));
    assert_eq!(
        mission
            .actors()
            .iter()
            .find(|actor| actor.authored_index == 101)
            .unwrap()
            .source_entity_index,
        2
    );
}

#[test]
fn hostile_damage_mailbox_obeys_player_source_slot_order() {
    fn mission_with_impact(slot: u16) -> (Level1MissionState, FlightState) {
        let template = Level1MissionTemplate::decode_with_runtime_context(
            &authored_bytes(),
            &FlatWorld,
            19_577,
            0,
            &[slot],
        )
        .unwrap();
        let mut mission = template.session(10_000, 1_000);
        let impact_id = 80;
        let impact_slot = mission
            .arena
            .pool
            .allocate(SourceOccupant::FireballImpact(impact_id))
            .expect("reserved test impact source slot");
        assert_eq!(impact_slot, slot);
        let player = FlightState {
            entity_index: 152,
            position: Position {
                x: 20_000,
                y: 20_000,
                z: 1_000,
            },
            ..FlightState::default()
        };
        mission.set_external_collision_targets([CollisionTarget {
            entity_index: 10,
            position: Position {
                x: 19_000,
                ..player.position
            },
            collision_half_width: 85,
            collision_vertical_offset: 100,
            collision_half_height: 51,
            active: true,
        }]);
        mission.impacts.push(FireballImpact {
            id: impact_id,
            source_entity_index: impact_slot,
            source_projectile_id: 79,
            owner_entity_index: 10,
            external_target_entity_index: 0,
            model: FIREBALL_IMPACT_MODEL,
            position: player.position,
            payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
            life_ticks: 8,
            entity_rng: 123,
            vertical_velocity: 0,
            phase: 0,
            animation_frame: 0,
            damage_submitted: false,
            active: true,
        });
        (mission, player)
    }

    let (mut lower, player) = mission_with_impact(100);
    lower.begin_source_turn();
    for source_slot in 1..=player.entity_index {
        lower.dispatch_source_slot(&FlatWorld, &player, source_slot, false, false, None);
    }
    assert_eq!(
        lower.player_pending_damage, 500,
        "5EFA0 clears only the owner word"
    );
    assert_eq!(lower.player_pending_attacker, 0);
    assert_eq!(lower.player_life, 9_500);
    assert_eq!(lower.player_life_regen_cooldown, 15);

    let (mut higher, player) = mission_with_impact(200);
    higher.begin_source_turn();
    for source_slot in 1..ENTITY_POOL_SIZE {
        higher.dispatch_source_slot(
            &FlatWorld,
            &player,
            u16::try_from(source_slot).unwrap(),
            false,
            false,
            None,
        );
    }
    higher.finish_source_turn(&player);
    assert_eq!(higher.player_life, 10_000);
    assert_eq!(
        higher.player_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(higher.player_pending_attacker, 10);

    higher.begin_source_turn();
    for source_slot in 1..=player.entity_index {
        higher.dispatch_source_slot(&FlatWorld, &player, source_slot, false, false, None);
    }
    assert_eq!(
        higher.player_pending_damage, 500,
        "5EFA0 retains the source payload residue"
    );
    assert_eq!(higher.player_pending_attacker, 0);
    assert_eq!(higher.player_life, 9_500);
    assert_eq!(higher.player_life_regen_cooldown, 15);
}
