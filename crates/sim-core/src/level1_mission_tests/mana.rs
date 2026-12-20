#[cfg(test)]
fn move_toward_position(position: &mut Position, yaw: &mut i16, target: Position, speed: i16) {
    *yaw =
        i16::try_from(heading_for_positions(*position, target)).expect("carrier heading is 11-bit");
    // remc2 AddBallon_60AB0 recomputes yaw toward the linked entity, but moves
    // with the carrier's existing pitch. The carrier constructor leaves that
    // pitch at zero; outdoor altitude is handled separately by sub_580E0.
    // Deriving pitch from the full diagonal here is not source behavior and
    // reverses horizontal motion when that diagonal exceeds i16::MAX.
    move_entity(position, *yaw, 0, speed);
}

#[test]
fn mana_owner_relation_requires_a_live_class_three_source_entity() {
    let mut slots = (0..=152)
        .map(|index| SourceSlot {
            index,
            active: index != 0,
            class: 10,
            model: 45,
            action: 52,
            phase: 0,
            entity_rng: 0,
            control_flags: 0,
        })
        .collect::<Vec<_>>();
    slots[152].class = 3;
    slots[152].model = 0;

    assert_eq!(resolved_mana_owner_entity_index(&slots, -1), 0);
    assert_eq!(resolved_mana_owner_entity_index(&slots, 0), 0);
    assert_eq!(
        resolved_mana_owner_entity_index(&slots, 3),
        0,
        "Level 1 reset slot 3 is class 10/model 45, so remc2 renders its mana as neutral"
    );
    assert_eq!(resolved_mana_owner_entity_index(&slots, 152), 152);
    slots[152].active = false;
    assert_eq!(resolved_mana_owner_entity_index(&slots, 152), 0);
}

#[test]
fn carrier_and_mana_sphere_identity_are_their_source_slots() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 10_000);
    mission.next_effect_id = 700;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 1_000,
        },
        ..FlightState::default()
    };

    assert!(mission.spawn_fireball(&player));
    assert!(mission.spawn_possession(&player));
    mission.install_stable_stage_one_fixture(&FlatWorld, player.position, player.entity_index);

    let Level1Projectile::PlayerFireball(fireball) = mission.projectiles[0] else {
        panic!("first dynamic entity must be the player Fireball");
    };
    let Level1Projectile::Possession(possession) = mission.projectiles[1] else {
        panic!("second dynamic entity must be Possession");
    };
    let carrier = mission
        .mana_carrier
        .expect("castle creates its mana carrier");

    assert_eq!((fireball.id, fireball.source_entity_index), (700, 1));
    assert_eq!((possession.id, possession.source_entity_index), (701, 2));
    assert_eq!(
        (
            mission.castle_presentation_id,
            mission.castle_source_entity_index
        ),
        (702, 3)
    );
    assert_eq!((carrier.id, carrier.source_entity_index), (4, 4));
    assert_eq!(
        mission.arena.pool.occupant(fireball.source_entity_index),
        Some(SourceOccupant::PlayerFireball(fireball.id))
    );
    assert_eq!(
        mission.arena.pool.occupant(possession.source_entity_index),
        Some(SourceOccupant::Possession(possession.id))
    );
    assert_eq!(
        mission
            .arena
            .pool
            .occupant(mission.castle_source_entity_index),
        Some(SourceOccupant::CastleRoot(mission.castle_presentation_id))
    );
    assert_eq!(
        mission.arena.pool.occupant(carrier.source_entity_index),
        Some(SourceOccupant::ManaCarrier(carrier.id))
    );
    assert_eq!(
        mission.next_effect_id, 703,
        "the class-3/model-3 carrier does not consume a synthetic presentation ID"
    );
}

#[test]
fn carrier_motion_advances_across_the_wrapped_half_world_boundary() {
    let mut position = Position {
        x: 42_988,
        y: 42_039,
        z: 799,
    };
    let target = Position {
        x: 10_187,
        y: 9_269,
        z: 874,
    };
    let mut yaw = 0;
    let before_distance = distance_3d_wrapped(position, target);

    for _ in 0..250 {
        move_toward_position(&mut position, &mut yaw, target, MANA_CARRIER_SPEED);
    }

    assert!(
        distance_3d_wrapped(position, target) < before_distance,
        "carrier must close wrapped distance, ended at {position:?} yaw {yaw}"
    );
}

#[test]
fn carrier_collects_only_after_strict_3d_overlap_and_waits_for_castle_scheduler() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 50_048,
            y: 51_584,
            z: 0,
        },
        152,
    );
    mission
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            50,
            Position {
                x: 53_418,
                y: 53_040,
                z: 72,
            },
            0,
            50,
            500,
            152,
        )
        .unwrap();
    let sphere = mission.mana_spheres.last_mut().unwrap();
    sphere.velocity_x = 0;
    sphere.velocity_y = 0;
    sphere.vertical_velocity = 0;
    let carrier = mission.mana_carrier.as_mut().unwrap();
    carrier.position = Position {
        x: 53_399,
        y: 53_033,
        z: 0,
    };
    carrier.target_sphere_id = sphere.id;
    sphere.assigned_carrier_id = carrier.id;

    mission.step_mana_carrier(&FlatWorld);

    let carrier = mission.mana_carrier().unwrap();
    assert!(
        !carrier.returning_to_castle,
        "collection clears the target but does not itself select the Castle"
    );
    assert_eq!(carrier.carried_mana, 500);
    assert!(mission.mana_spheres()[0].pending_delete);

    mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
    mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
    let carrier = mission.mana_carrier().unwrap();
    assert!(carrier.returning_to_castle);
    assert_eq!(
        carrier.target_sphere_id,
        u32::from(mission.castle_source_entity_index)
    );
}

fn carrier_scheduler_fixture(
    template: &Level1MissionTemplate,
) -> (Level1MissionState, Position, u32, u32) {
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let carrier_position = mission.mana_carrier().unwrap().position;
    let high_slot = mission
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            50,
            Position {
                x: carrier_position.x.wrapping_add(10),
                y: carrier_position.y,
                z: 30_000,
            },
            0,
            50,
            100,
            152,
        )
        .unwrap();
    let farther_xy_slot = mission
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            51,
            Position {
                x: carrier_position.x.wrapping_add(1_000),
                y: carrier_position.y,
                z: MANA_CARRIER_GROUND_CLEARANCE,
            },
            0,
            51,
            100,
            152,
        )
        .unwrap();
    (mission, carrier_position, high_slot, farther_xy_slot)
}

fn assert_carrier_wrapped_distance_and_slot_tie(
    mission: &mut Level1MissionState,
    carrier_position: Position,
    high_slot: u32,
    farther_xy_slot: u32,
) {
    mission.schedule_stage_one_mana_carrier();
    assert_eq!(
        mission.mana_carrier().unwrap().target_sphere_id,
        farther_xy_slot,
        "sub_5F810 ranks by wrapped XYZ squared distance, not XY"
    );

    for sphere in &mut mission.mana_spheres {
        sphere.position = Position {
            x: carrier_position.x.wrapping_add(2_000),
            y: carrier_position.y,
            z: MANA_CARRIER_GROUND_CLEARANCE,
        };
    }
    mission.schedule_stage_one_mana_carrier();
    assert_eq!(
        mission.mana_carrier().unwrap().target_sphere_id,
        high_slot.min(farther_xy_slot),
        "strict-less source traversal keeps the lowest source slot on a tie"
    );
}

fn assert_carrier_frozen_auxiliary_list(
    mission: &mut Level1MissionState,
    carrier_position: Position,
) {
    mission.begin_source_turn();
    mission.rebuild_targeting_source_lists();
    let same_turn_slot = mission
        .spawn_mana_sphere_from_death(&FlatWorld, 52, carrier_position, 0, 52, 100, 152)
        .unwrap();
    mission.schedule_stage_one_mana_carrier();
    assert_ne!(
        mission.mana_carrier().unwrap().target_sphere_id,
        same_turn_slot,
        "a sphere inserted after list rebuild is invisible until the next source turn"
    );
    mission.begin_source_turn();
    mission.schedule_stage_one_mana_carrier();
    assert_eq!(
        mission.mana_carrier().unwrap().target_sphere_id,
        same_turn_slot,
        "the next rebuild appends the newly live sphere in arena order"
    );
    mission
        .mana_spheres
        .iter_mut()
        .find(|sphere| u32::from(sphere.source_entity_index) == same_turn_slot)
        .unwrap()
        .active = false;
    mission.schedule_stage_one_mana_carrier();
    assert_ne!(
        mission.mana_carrier().unwrap().target_sphere_id,
        same_turn_slot,
        "live eligibility removes a dead list member without reordering survivors"
    );
    let retained_slot = u16::try_from(mission.mana_carrier().unwrap().target_sphere_id)
        .expect("carrier target remains a source-pool index");
    mission.arena.slots[usize::from(retained_slot)].control_flags |= SOURCE_FADING_FLAG;
    mission.schedule_stage_one_mana_carrier();
    assert_ne!(
        mission.mana_carrier().unwrap().target_sphere_id,
        u32::from(retained_slot),
        "byte-one control flag 0x20 excludes a fading mana row"
    );
    mission.arena.slots[usize::from(retained_slot)].control_flags &= !SOURCE_FADING_FLAG;
}

fn assert_carrier_exact_return_gates(mission: &mut Level1MissionState) {
    mission.mana_carrier.as_mut().unwrap().carried_mana = MANA_CARRIER_MAX_MANA.saturating_sub(1);
    mission.schedule_stage_one_mana_carrier();
    assert!(!mission.mana_carrier().unwrap().returning_to_castle);
    mission.mana_carrier.as_mut().unwrap().carried_mana = MANA_CARRIER_MAX_MANA;
    mission.schedule_stage_one_mana_carrier();
    assert!(mission.mana_carrier().unwrap().returning_to_castle);
    mission.mana_carrier.as_mut().unwrap().carried_mana = 0;
    mission.secured_mana_component = mission.castle_mana_capacity;
    mission.schedule_stage_one_mana_carrier();
    assert!(mission.mana_carrier().unwrap().returning_to_castle);
}

fn assert_carrier_liveness_reschedules_remaining_sphere(template: &Level1MissionTemplate) {
    let mut liveness = template.session(10_000, 1_000);
    liveness.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let liveness_player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        ..FlightState::default()
    };
    let castle_position = liveness.castle_position;
    let first_liveness_sphere = liveness
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            60,
            Position {
                x: castle_position.x.wrapping_add(512),
                y: castle_position.y,
                z: MANA_CARRIER_GROUND_CLEARANCE,
            },
            0,
            60,
            500,
            152,
        )
        .unwrap();
    let remaining_liveness_sphere = liveness
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            61,
            Position {
                x: castle_position.x.wrapping_add(1_024),
                y: castle_position.y,
                z: MANA_CARRIER_GROUND_CLEARANCE,
            },
            0,
            61,
            500,
            152,
        )
        .unwrap();
    {
        let carrier = liveness.mana_carrier.as_mut().unwrap();
        carrier.position = liveness
            .mana_spheres
            .iter()
            .find(|sphere| u32::from(sphere.source_entity_index) == first_liveness_sphere)
            .unwrap()
            .position;
        carrier.target_sphere_id = first_liveness_sphere;
        carrier.returning_to_castle = false;
    }
    liveness.step_mana_carrier(&FlatWorld);
    assert_eq!(liveness.mana_carrier().unwrap().carried_mana, 500);
    {
        let carrier = liveness.mana_carrier.as_mut().unwrap();
        carrier.position = castle_position;
        carrier.target_sphere_id = u32::from(liveness.castle_source_entity_index);
        carrier.returning_to_castle = true;
    }
    liveness.step_mana_carrier(&FlatWorld);
    assert_eq!(liveness.mana_carrier().unwrap().carried_mana, 0);
    assert!(liveness.mana_carrier().unwrap().returning_to_castle);
    liveness.begin_source_turn_at(liveness_player.position);
    liveness.arena.slots[usize::from(liveness.castle_source_entity_index)].phase = 2;
    liveness.dispatch_source_slot(
        &FlatWorld,
        &liveness_player,
        liveness.castle_source_entity_index,
        false,
        false,
        None,
    );
    let carrier = liveness.mana_carrier().unwrap();
    assert!(!carrier.returning_to_castle);
    assert_eq!(
        carrier.target_sphere_id, remaining_liveness_sphere,
        "the next frozen auxiliary-list rebuild must schedule the remaining eligible sphere"
    );
    assert_eq!(
        liveness
            .mana_spheres()
            .iter()
            .filter(|sphere| sphere.active && sphere.owner_entity_index == 152)
            .map(|sphere| sphere.mana)
            .sum::<i32>(),
        500,
        "the remaining owned sphere stays live and scheduled rather than stranded"
    );
}

fn assert_carrier_projection_is_built_once_per_turn(template: &Level1MissionTemplate) {
    let mut timing_probe = template.session(10_000, 1_000);
    timing_probe.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let timing_player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        ..FlightState::default()
    };
    for _ in 0..50 {
        timing_probe.step(&FlatWorld, &timing_player);
        let (snapshot_builds, row_refreshes) = timing_probe.targeting_dispatch_diagnostics();
        assert_eq!(
            snapshot_builds, 1,
            "one complete turn-start projection must serve all 999 source dispatches"
        );
        assert!(
            usize::from(row_refreshes) <= ENTITY_POOL_SIZE * 3,
            "post-bind work must stay bounded to player/current-row refreshes: {row_refreshes}"
        );
    }
    assert!(timing_probe.castle_exists);
    assert!(
        timing_probe
            .mana_carrier()
            .is_some_and(|carrier| carrier.active)
    );
}

#[test]
fn carrier_scheduler_uses_wrapped_3d_distance_source_slot_ties_and_exact_return_gates() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let (mut mission, carrier_position, high_slot, farther_xy_slot) =
        carrier_scheduler_fixture(&template);
    assert_carrier_wrapped_distance_and_slot_tie(
        &mut mission,
        carrier_position,
        high_slot,
        farther_xy_slot,
    );
    assert_carrier_frozen_auxiliary_list(&mut mission, carrier_position);
    assert_carrier_exact_return_gates(&mut mission);
    assert_carrier_liveness_reschedules_remaining_sphere(&template);
    assert_carrier_projection_is_built_once_per_turn(&template);
}

#[test]
fn carrier_without_a_valid_target_does_not_move_or_relax_to_terrain() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let carrier = mission.mana_carrier.as_mut().unwrap();
    carrier.position.z = 0;
    carrier.target_sphere_id = 0;
    carrier.returning_to_castle = false;
    let before = carrier.position;
    mission.step_mana_carrier(&FlatWorld);
    assert_eq!(mission.mana_carrier().unwrap().position, before);
}

#[test]
fn dead_carrier_converts_cargo_once_then_reclaims_and_recreates_its_source_slot() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let carrier_slot = mission.mana_carrier().unwrap().source_entity_index;
    let carrier = mission.mana_carrier.as_mut().unwrap();
    carrier.carried_mana = 700;
    carrier.life = -1;
    mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
    mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
    assert!(mission.mana_carrier().is_none());
    assert_eq!(
        mission
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active && sphere.mana == 700)
            .count(),
        1
    );

    mission.begin_source_turn();
    assert!(mission.mana_carrier.is_none());
    mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
    mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
    assert_eq!(
        mission.mana_carrier().unwrap().source_entity_index,
        carrier_slot,
        "ascending reclaim pushes the released carrier slot back for the next allocation"
    );
}

#[test]
fn carrier_damage_excludes_its_owner_and_consumes_hostile_mail_after_motion() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let carrier_position = mission.mana_carrier().unwrap().position;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 40_000,
            y: 40_000,
            z: 4_000,
        },
        ..FlightState::default()
    };
    for (id, owner) in [(900_u32, 152_u16), (901, 77)] {
        let source_slot = mission
            .arena
            .pool
            .allocate(SourceOccupant::FireballImpact(id))
            .unwrap();
        bind_dynamic_source_record(
            &mut mission.arena.slots,
            source_slot,
            SourceOccupant::FireballImpact(id),
            mission.global_rng,
        );
        mission.impacts.push(FireballImpact {
            id,
            source_entity_index: source_slot,
            source_projectile_id: id,
            owner_entity_index: owner,
            external_target_entity_index: 0,
            model: FIREBALL_IMPACT_MODEL,
            position: carrier_position,
            payload: 250,
            life_ticks: 2,
            entity_rng: mission.arena.slots[usize::from(source_slot)].entity_rng,
            vertical_velocity: 0,
            phase: 0,
            animation_frame: 0,
            damage_submitted: false,
            active: true,
        });
        mission.step_impact_slot(&FlatWorld, &player, source_slot);
    }
    let carrier = mission.mana_carrier().unwrap();
    assert_eq!(carrier.pending_damage, 250);
    assert_eq!(carrier.pending_attacker_entity_index, 77);
    mission.step_mana_carrier(&FlatWorld);
    let carrier = mission.mana_carrier().unwrap();
    assert_eq!(carrier.life, MANA_CARRIER_MAX_LIFE - 250);
    assert_eq!(carrier.pending_attacker_entity_index, 0);
    assert_eq!(
        carrier.pending_damage, 250,
        "sub_60EA0 clears only the surviving hit's attacker relation"
    );
}

#[test]
fn stage_one_carrier_selects_only_owned_spheres_and_deposits_without_loss() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 10_000,
            y: 10_000,
            z: 0,
        },
        152,
    );
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 10_000,
            y: 10_000,
            z: 2_000,
        },
        ..FlightState::default()
    };
    let castle = mission.castle_position;
    for (source, delta_x, mana, owner) in [
        (50, 2_400_u16, 500, 152),
        (89, 3_200_u16, 300, 152),
        (90, 400_u16, 300, 0),
    ] {
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                source,
                Position {
                    x: castle.x.wrapping_add(delta_x),
                    y: castle.y,
                    z: MANA_CARRIER_GROUND_CLEARANCE,
                },
                0,
                source,
                mana,
                owner,
            )
            .unwrap();
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }
    for _ in 0..400 {
        mission.step(&FlatWorld, &player);
        if mission.castle_mana == 800 {
            break;
        }
    }
    assert_eq!(mission.castle_mana, 800);
    assert_eq!(
        mission
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.owner_entity_index == 0)
            .map(|sphere| sphere.mana)
            .sum::<i32>(),
        300
    );
    let carrier = mission.mana_carrier().unwrap();
    assert_eq!(carrier.carried_mana, 0);
    assert!(carrier.returning_to_castle);
    assert_eq!(
        carrier.target_sphere_id,
        u32::from(mission.castle_source_entity_index)
    );
}

#[test]
fn castle_gate_uses_only_secured_mana_and_exact_integer_percentage() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 50_000);
    mission.current_stage = 3;
    mission.objective_states = [2, 2, 2, 1, 1];
    mission.current_text_selector = 51;
    mission.castle_exists = true;
    mission.castle_level = 1;
    mission.castle_mana = 2_936;
    mission.step(&FlatWorld, &FlightState::default());
    assert_eq!(mission.current_stage, 3);
    assert_eq!(mission.player_mana, 50_000);
    mission.castle_mana = 2_937;
    mission.step(&FlatWorld, &FlightState::default());
    assert_eq!(mission.current_stage, 4);
}

#[test]
fn mana_sphere_constructor_uses_source_identity_and_exact_rng_schedule() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[17]).unwrap();
    mission.global_rng = 0x1234_5678;
    let source_rng_after_death = next_rng16(0x1111);
    assert_eq!(source_rng_after_death, 0x4490);
    let next_effect_id = mission.next_effect_id;

    let sphere_id = mission
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            50,
            Position {
                x: 10_000,
                y: 20_000,
                z: 768,
            },
            0x07f0,
            source_rng_after_death,
            500,
            0,
        )
        .unwrap();

    assert_eq!(sphere_id, 17);
    assert_eq!(mission.next_effect_id, next_effect_id);
    let sphere = mission.mana_spheres[0];
    assert_eq!(sphere.source_entity_index, 17);
    assert_eq!(sphere.entity_rng, 0x3ee7);
    assert_eq!(sphere.yaw, 2_046);
    assert_eq!(sphere.vertical_velocity, 32);
    assert_eq!(mission.arena.slots[17].entity_rng, 0x3ee7);
    assert_eq!(mission.arena.slots[50].entity_rng, 0x4490);
    let mut expected_velocity = Position::default();
    move_entity(&mut expected_velocity, 2_046, 0, 39);
    assert_eq!(sphere.velocity_x, expected_velocity.x.cast_signed());
    assert_eq!(sphere.velocity_y, expected_velocity.y.cast_signed());
}

#[test]
fn failed_mana_sphere_allocation_preserves_death_rng_and_does_not_burn_id() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    let next_effect_id = mission.next_effect_id;
    assert_eq!(
        mission.spawn_mana_sphere_from_death(
            &FlatWorld,
            50,
            Position::default(),
            0,
            0x4490,
            300,
            0,
        ),
        None
    );
    assert_eq!(mission.arena.slots[50].entity_rng, 0x4490);
    assert_eq!(mission.next_effect_id, next_effect_id);
    assert!(mission.mana_spheres.is_empty());
}

#[test]
fn death_burst_allocates_after_sphere_and_preserves_free_stack_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[19, 18, 17]).unwrap();
    let position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };

    assert_eq!(
        mission.spawn_mana_sphere_from_death(&FlatWorld, 50, position, 0, 0x4490, 300, 0,),
        Some(17)
    );
    assert_eq!(mission.spawn_death_burst_from_death(50, position), Some(18));
    let (_, later_slot) = mission
        .allocate_effect_source(SourceOccupant::Possession)
        .unwrap();
    assert_eq!(later_slot, 19);
    assert_eq!(
        mission.arena.pool.occupant(17),
        Some(SourceOccupant::ManaSphere(17))
    );
    assert_eq!(
        mission.arena.pool.occupant(18),
        Some(SourceOccupant::DeathBurst(18))
    );
}

#[test]
fn mana_sphere_ground_bounce_and_slope_impulse_match_source_integer_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[17]).unwrap();
    mission
        .spawn_mana_sphere_from_death(&FlatWorld, 50, Position::default(), 0, 0x4490, 300, 0)
        .unwrap();
    mission.mana_spheres[0].velocity_x = 0;
    mission.mana_spheres[0].velocity_y = 0;
    mission.mana_spheres[0].vertical_velocity = -128;
    mission.step_mana_sphere_slot(&FlatWorld, 152, 17);
    assert_eq!(mission.mana_spheres[0].vertical_velocity, 32);

    let mut slope = template.session(10_000, 1_000);
    slope.arena.pool = Level1SourcePool::from_free_stack(&[17]).unwrap();
    let world = OneCornerSlopeWorld {
        tile_x: 0x20,
        tile_y: 0x30,
        raw_height: 4,
    };
    slope
        .spawn_mana_sphere_from_death(
            &world,
            50,
            Position {
                x: 0x2000,
                y: 0x3000,
                z: 128,
            },
            0,
            0x4490,
            300,
            0,
        )
        .unwrap();
    slope.mana_spheres[0].velocity_x = 0;
    slope.mana_spheres[0].velocity_y = 0;
    slope.mana_spheres[0].vertical_velocity = 0;
    slope.step_mana_sphere_slot(&world, 152, 17);
    assert_eq!(slope.mana_spheres[0].velocity_x, 3);
    assert_eq!(slope.mana_spheres[0].velocity_y, 3);
}

#[test]
fn grounded_merge_keeps_dispatched_slot_and_immediately_reuses_absorbed_slot() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[18, 17]).unwrap();
    for (source, mana, owner) in [(50, 500, 0), (51, 300, 152)] {
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                source,
                Position {
                    x: 10_000,
                    y: 10_000,
                    z: 0,
                },
                0,
                next_rng16(source),
                mana,
                owner,
            )
            .unwrap();
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }

    mission.step_mana_sphere_slot(&FlatWorld, 152, 17);

    assert_eq!(mission.mana_spheres.len(), 1);
    assert_eq!(mission.mana_spheres[0].source_entity_index, 17);
    assert_eq!(mission.mana_spheres[0].id, 17);
    assert_eq!(mission.mana_spheres[0].mana, 800);
    assert_eq!(mission.mana_spheres[0].owner_entity_index, 152);
    assert_eq!(mission.arena.pool.occupant(18), None);
    assert!(!mission.arena.slots[18].active);
    assert_eq!(
        mission.allocate_mana_sphere_source(),
        Some(18),
        "sub_57F20 makes the absorbed slot immediately allocatable"
    );
}

#[test]
fn mana_sphere_merge_uses_strict_source_collision_boundary() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[18, 17]).unwrap();
    for (source, x) in [(50, 10_000), (51, 10_056)] {
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                source,
                Position { x, y: 10_000, z: 0 },
                0,
                next_rng16(source),
                500,
                0,
            )
            .unwrap();
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }
    assert_eq!(mana_sphere_collision_dimension(500), 28);
    mission.step_mana_sphere_slot(&FlatWorld, 152, 17);
    assert_eq!(
        mission.mana_spheres.len(),
        2,
        "sub_10630 uses strict less-than at the summed extent"
    );
}

#[test]
fn mana_sphere_merge_uses_search_dat_center_first_order_and_rounded_tile() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[19, 18, 17]).unwrap();
    for (source, position) in [
        (
            50,
            Position {
                x: 240,
                y: 240,
                z: 0,
            },
        ),
        (
            51,
            Position {
                x: 256,
                y: 256,
                z: 0,
            },
        ),
        (
            52,
            Position {
                x: 241,
                y: 241,
                z: 0,
            },
        ),
    ] {
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                source,
                position,
                0,
                next_rng16(source),
                300,
                0,
            )
            .unwrap();
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }

    mission.step_mana_sphere_slot(&FlatWorld, 152, 17);

    assert_eq!(
        mission
            .mana_spheres
            .iter()
            .map(|sphere| sphere.source_entity_index)
            .collect::<Vec<_>>(),
        vec![17, 19],
        "rounded SEARCH.DAT class-0 tile 0x0101 is visited before class-1 tile 0x0000"
    );
    assert_eq!(mission.mana_spheres[0].mana, 600);
    assert_eq!(mission.arena.pool.occupant(18), None);
    assert_eq!(
        mission.arena.pool.occupant(19),
        Some(SourceOccupant::ManaSphere(19))
    );
}

#[test]
fn mana_sphere_reset_and_parallel_sessions_are_isolated_and_deterministic() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut first = template.session(10_000, 1_000);
    let mut second = template.session(10_000, 1_000);
    for mission in [&mut first, &mut second] {
        mission.arena.pool = Level1SourcePool::from_free_stack(&[17]).unwrap();
        mission.global_rng = 0x1234_5678;
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                50,
                Position {
                    x: 10_000,
                    y: 20_000,
                    z: 768,
                },
                0x07f0,
                0x4490,
                500,
                0,
            )
            .unwrap();
    }
    assert_eq!(first.mana_spheres, second.mana_spheres);
    assert_eq!(first.source_arena_hash_v1(), second.source_arena_hash_v1());
    first.mana_spheres[0].mana += 1;
    assert_ne!(first.mana_spheres, second.mana_spheres);

    let reset = template.session(10_000, 1_000);
    assert!(reset.mana_spheres.is_empty());
    assert!(reset.death_bursts.is_empty());
    assert_eq!(reset.next_effect_id, 1);
}

#[test]
fn opening_reward_sphere_uses_live_lifetime_through_fade_and_reclaim() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    let position = Position { x: 12_000, y: 14_000, z: 0 };
    let player = FlightState { entity_index: 152, position: Position { x: 20_000, y: 20_000, z: 1000 }, ..FlightState::default() };
    mission.install_stable_stage_one_fixture(&FlatWorld, position, player.entity_index);
    let mut rng = 0x1234;
    assert!(mission.try_spawn_spell_jar_reward_sphere(&FlatWorld, 600, position, &mut rng));
    let born = *mission.mana_spheres.last().unwrap();
    let slot = born.source_entity_index;
    assert_eq!((born.max_life, born.life, born.roll), (140, 140, born.yaw));
    assert_eq!(born.control_flags & (SOURCE_FADING_FLAG | 12), SOURCE_FADING_FLAG | 12);
    assert_eq!(mission.arena.slots[usize::from(slot)].control_flags & SOURCE_FADING_FLAG, SOURCE_FADING_FLAG);
    let view = mission.source_entity_views(&player, &[]).into_iter()
        .find(|view| view.source_entity_index == slot).unwrap();
    assert_eq!((view.max_life, view.life), (140, 140));
    // Even a player-owned reward sphere is excluded from the carrier's
    // ordinary target scan while the source suppression bit is present.
    mission.mana_spheres.last_mut().unwrap().owner_entity_index = player.entity_index;
    mission.schedule_stage_one_mana_carrier();
    assert!(mission.mana_carrier.as_ref().unwrap().returning_to_castle);

    let mut changed = mission.clone();
    changed.mana_spheres.iter_mut().find(|sphere| sphere.source_entity_index == slot).unwrap().life -= 1;
    assert_ne!(mission.source_arena_hash_v1(), changed.source_arena_hash_v1());
    let before_skip = mission.mana_spheres.last().unwrap().life;
    mission.arena.slots[usize::from(slot)].control_flags |= 0x800;
    mission.step_mana_sphere_slot(&FlatWorld, player.entity_index, slot);
    assert_eq!(mission.mana_spheres.last().unwrap().life, before_skip);

    let carrier_slot = mission.mana_carrier.as_ref().unwrap().source_entity_index;
    {
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.life = 13;
        sphere.assigned_carrier_id = u32::from(carrier_slot);
    }
    mission.step_mana_sphere_slot(&FlatWorld, player.entity_index, slot);
    let sphere = mission.mana_spheres.last().unwrap();
    assert_eq!(sphere.life, 12, "carrier attraction still reaches the common lifetime tail");
    assert_ne!(sphere.control_flags & 0x0100_0000, 0);
    assert_ne!(mission.arena.slots[usize::from(slot)].control_flags & 0x0100_0000, 0);

    {
        let sphere = mission.mana_spheres.last_mut().unwrap();
        sphere.assigned_carrier_id = 0;
        sphere.life = 7;
    }
    mission.step_mana_sphere_slot(&FlatWorld, player.entity_index, slot);
    let sphere = mission.mana_spheres.last().unwrap();
    assert_eq!(sphere.life, 6);
    assert_eq!(sphere.control_flags & 0x0100_0000, 0);
    assert_ne!(sphere.control_flags & 0x0080_0000, 0);
    assert_ne!(mission.arena.slots[usize::from(slot)].control_flags & 0x0080_0000, 0);

    mission.mana_spheres.last_mut().unwrap().life = 1;
    mission.step_mana_sphere_slot(&FlatWorld, player.entity_index, slot);
    let sphere = mission.mana_spheres.last().unwrap();
    assert_eq!(sphere.life, 0);
    assert!(sphere.pending_delete);
    assert_ne!(sphere.control_flags & SOURCE_DISABLED_FLAG, 0);
    assert_ne!(mission.arena.slots[usize::from(slot)].control_flags & SOURCE_DISABLED_FLAG, 0);
    let tile = ((sphere.position.x >> 8) as u8, (sphere.position.y >> 8) as u8);
    assert!(mission.mana_sphere_map_chains.entity_chain(tile.0, tile.1).contains(&slot),
        "disabled source remains linked through the current pass");
    mission.begin_source_turn_at(player.position);
    assert!(!mission.mana_spheres.iter().any(|sphere| sphere.source_entity_index == slot));
    assert!(!mission.mana_sphere_map_chains.entity_chain(tile.0, tile.1).contains(&slot));
}
