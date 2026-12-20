#[test]
fn objective_presentation_gate_and_textbox_clock_match_unpaused_outer_turn_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.objective_presentation_phase = 1;
    mission.objective_presentation_palette_mod = 1;
    mission.objective_textbox_ticks = 0;
    let player = FlightState::default();

    mission.advance_exit_palette_frame();
    mission.begin_source_turn();
    mission.finish_source_turn(&player);
    assert_eq!(
        (
            mission.objective_presentation_palette_mod,
            mission.objective_presentation_phase,
            mission.objective_textbox_ticks,
        ),
        (2, 1, 0),
        "the first post-capture frame keeps presentation armed below paletteMod 3"
    );

    mission.advance_exit_palette_frame();
    mission.begin_source_turn();
    mission.finish_source_turn(&player);
    assert_eq!(
        (
            mission.objective_presentation_palette_mod,
            mission.objective_presentation_phase,
            mission.objective_textbox_ticks,
        ),
        (3, 0, 200),
        "the second post-capture frame crosses the gate and presents objective row zero"
    );
    assert!(
        mission
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::MissionSound { sound_id: 61, .. }))
    );

    mission.advance_exit_palette_frame();
    mission.begin_source_turn();
    mission.finish_source_turn(&player);
    assert_eq!(
        mission.objective_textbox_ticks, 199,
        "one complete outer turn performs exactly one textbox decrement"
    );

    mission.objective_textbox_ticks = 1;
    mission.begin_source_turn();
    assert_eq!(mission.objective_textbox_ticks, 1);
    mission.finish_source_turn(&player);
    assert_eq!(mission.objective_textbox_ticks, 0);

    let waypoint_player = FlightState {
        position: LEVEL1_FIRST_WAYPOINT,
        ..FlightState::default()
    };
    mission.begin_source_turn();
    mission.finish_source_turn(&waypoint_player);
    assert_eq!(
        (
            mission.current_stage,
            mission.current_text_selector,
            mission.objective_presentation_phase,
            mission.objective_textbox_ticks,
            mission.exit_palette_submode,
        ),
        (1, 49, 0, 200, EXIT_PALETTE_NONE),
        "objective evaluation arms presentation; the same outer frame services it without an objective palette flash"
    );
    assert!(matches!(
        mission.events(),
        [
            Level1MissionEvent::ObjectiveAdvanced {
                completed_stage: 0,
                text_selector: 49,
            },
            Level1MissionEvent::MissionSound {
                sound_id: OBJECTIVE_ANNOUNCEMENT_SOUND,
                source_entity_index: 0,
                ..
            }
        ]
    ));
}

#[test]
fn exhausted_authored_group_activation_keeps_rows_dormant_and_slot_zero_reserved() {
    let slots = (0..ENTITY_POOL_SIZE)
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
    let template = Level1MissionTemplate::decode_with_source_slots(
        &authored_bytes(),
        &FlatWorld,
        19_577,
        0,
        &slots,
    )
    .unwrap();
    let mut mission = template.session(10_000, 1_000);

    mission.activate_group(3);

    assert_eq!(
        mission.arena.pool.occupant(0),
        Some(SourceOccupant::Reserved)
    );
    assert!(mission.authored_allocations.iter().all(|allocation| {
        allocation.activation_group != 3
            || (allocation.state == AuthoredAllocationState::Dormant
                && allocation.source_entity_index == 0)
    }));
    assert!(mission.actors.iter().all(|actor| {
        actor.kind != Level1ActorKind::Archer || (!actor.active && actor.source_entity_index == 0)
    }));
}

#[test]
fn exit_switch_uses_strict_wrapped_xy_bounds_and_ignores_altitude() {
    fn triggered_at(offset_x: i16, offset_y: i16, z: i16) -> bool {
        let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
        let mut mission = template.session(10_000, 2_000);
        mission.level_completed = true;
        mission.current_stage = 5;
        mission.current_text_selector = 53;
        let mut player = FlightState {
            entity_index: 152,
            position: Position {
                x: 4_000,
                y: 4_000,
                z: 128,
            },
            ..FlightState::default()
        };
        mission.step_switches(&player);
        let switch = mission
            .actors()
            .iter()
            .find(|actor| actor.kind == Level1ActorKind::ExitSwitch)
            .copied()
            .unwrap();
        assert_eq!(switch.collision_half_width, 512);
        player.position = Position {
            x: switch.position.x.wrapping_add_signed(offset_x),
            y: switch.position.y.wrapping_add_signed(offset_y),
            z,
        };
        mission
            .authored_allocations
            .iter_mut()
            .find(|allocation| allocation.authored_index == LEVEL1_EXIT_SWITCH_FEATURE)
            .unwrap()
            .phase = 0;
        mission.step_switches(&player);
        mission.exit_sequence_active
    }

    assert!(triggered_at(632, -632, i16::MIN));
    assert!(!triggered_at(633, 0, 128));
    assert!(!triggered_at(0, -633, 128));
    assert!(source_entities_overlap_xy(
        Position {
            x: u16::MAX - 100,
            y: 0,
            z: 0,
        },
        PLAYER_COLLISION_HALF_WIDTH,
        PLAYER_COLLISION_HALF_WIDTH,
        Position {
            x: 100,
            y: 0,
            z: i16::MAX,
        },
        512,
        512,
    ));
}

#[test]
fn exit_audio_uses_the_matched_player_while_non_audio_switches_stay_silent() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    let template = world.level1_mission();

    for group in 12_i16..=32 {
        let mut mission = template.session(10_000, 2_000);
        let index = mission
            .authored_allocations
            .iter()
            .position(|allocation| {
                allocation.kind == 11
                    && allocation.activation_group == 0
                    && allocation.subtype == 0
                    && allocation.stage_tag == group
            })
            .unwrap();
        let source_slot = mission.authored_allocations[index].source_entity_index;
        mission.authored_allocations[index].phase = 0;
        let player = FlightState {
            entity_index: 152,
            position: mission.authored_allocations[index].position,
            ..FlightState::default()
        };
        mission.step_switch_slot(&player, source_slot);
        assert!(
            mission
                .events()
                .iter()
                .all(|event| !matches!(event, Level1MissionEvent::MissionSound { .. }))
        );
    }

    let mut objective = template.session(10_000, 2_000);
    let objective_index = objective
        .authored_allocations
        .iter()
        .position(|allocation| {
            allocation.kind == 11
                && allocation.activation_group == 0
                && allocation.subtype == 0
                && allocation.stage_tag == 12
        })
        .unwrap();
    let objective_slot = objective.authored_allocations[objective_index].source_entity_index;
    objective.authored_allocations[objective_index].stage_tag = 2;
    objective.arena.slots[usize::from(objective_slot)].model = 32;
    objective.arena.slots[usize::from(objective_slot)].action = 32;
    objective.objective_states[0] = 2;
    objective.step_switch_slot(&FlightState::default(), objective_slot);
    assert!(
        objective
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::MissionSound { .. }))
    );

    for countdown_model in [16_u8, 17] {
        let mut countdown = template.session(10_000, 2_000);
        let index = countdown
            .authored_allocations
            .iter()
            .position(|allocation| {
                allocation.kind == 11
                    && allocation.activation_group == 0
                    && allocation.subtype == 0
                    && allocation.stage_tag == 12
            })
            .unwrap();
        let source_slot = countdown.authored_allocations[index].source_entity_index;
        countdown.authored_allocations[index].stage_tag = 10;
        countdown.authored_allocations[index].state_timer = 1;
        countdown.arena.slots[usize::from(source_slot)].model = countdown_model;
        countdown.arena.slots[usize::from(source_slot)].action = countdown_model;
        let switch_position = countdown.authored_allocations[index].position;
        let rng = countdown.global_rng();
        countdown.step_switch_slot(&FlightState::default(), source_slot);
        assert!(matches!(
            countdown.events(),
            [Level1MissionEvent::MissionSound {
                sound_id: EXIT_SWITCH_SOUND,
                source_entity_index,
                position,
                random_state,
                ..
            }] if *source_entity_index == source_slot
                && *position == switch_position
                && *random_state == rng
        ));
    }

    let mut exit = template.session(10_000, 2_000);
    exit.activate_group(4);
    let exit_index = exit
        .authored_allocations
        .iter()
        .position(|allocation| {
            allocation.kind == 11
                && allocation.subtype == 12
                && allocation.state == AuthoredAllocationState::Active
        })
        .unwrap();
    let exit_slot = exit.authored_allocations[exit_index].source_entity_index;
    exit.authored_allocations[exit_index].phase = 0;
    exit.arena.slots[usize::from(exit_slot)].phase = 0;
    let mut player = FlightState {
        entity_index: 152,
        position: exit.authored_allocations[exit_index].position,
        ..FlightState::default()
    };
    let player_position = player.position;
    let rng_before = exit.global_rng();
    exit.events.clear();
    exit.step_switch_slot(&player, exit_slot);
    let mut context = FlightContext::default();
    let mut camera_fov = 128;
    exit.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(exit.global_rng(), rng_before);
    assert_eq!(
        exit.events()
            .iter()
            .filter_map(|event| match event {
                Level1MissionEvent::MissionSound {
                    sound_id: EXIT_SWITCH_SOUND,
                    source_entity_index,
                    position,
                    random_state,
                    ..
                } => Some((*source_entity_index, *position, *random_state)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [
            (player.entity_index, player_position, rng_before),
            (player.entity_index, player_position, rng_before),
        ],
        "the immediate overlap sound and later action-12 sound are both player-emitted"
    );
}

#[test]
fn exit_palette_requests_follow_the_source_frame_trace() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.exit_palette_submode = EXIT_PALETTE_ENTRY_FLASH_REQUEST;

    let mut entry_trace = Vec::new();
    for _ in 0..6 {
        mission.advance_exit_palette_frame();
        entry_trace.push((
            mission.exit_palette_submode,
            mission.exit_palette_effect,
            mission.exit_palette_weight,
            mission.exit_palette_denominator,
        ));
    }
    assert_eq!(
        entry_trace,
        vec![
            (1, EXIT_PALETTE_EFFECT_ENTRY_FLASH, 4, 4),
            (1, EXIT_PALETTE_EFFECT_ENTRY_FLASH, 4, 4),
            (1, EXIT_PALETTE_EFFECT_ENTRY_FLASH, 3, 4),
            (1, EXIT_PALETTE_EFFECT_ENTRY_FLASH, 2, 4),
            (1, EXIT_PALETTE_EFFECT_ENTRY_FLASH, 1, 4),
            (0, EXIT_PALETTE_EFFECT_NONE, 0, 0),
        ]
    );

    mission.exit_palette_submode = EXIT_PALETTE_BLACK_REQUEST;
    mission.advance_exit_palette_frame();
    assert_eq!(
        (
            mission.exit_palette_submode,
            mission.exit_palette_effect,
            mission.exit_palette_weight,
            mission.exit_palette_denominator,
        ),
        (10, EXIT_PALETTE_EFFECT_NONE, 0, 28)
    );
    mission.advance_exit_palette_frame();
    assert_eq!(
        (
            mission.exit_palette_submode,
            mission.exit_palette_effect,
            mission.exit_palette_weight,
            mission.exit_palette_denominator,
        ),
        (10, EXIT_PALETTE_EFFECT_BLACK, 0, 28)
    );
    for expected in 1..=28 {
        mission.advance_exit_palette_frame();
        assert_eq!(mission.exit_palette_weight, expected);
    }
    assert_eq!(mission.exit_palette_submode, EXIT_PALETTE_NONE);
    assert_eq!(mission.exit_palette_effect, EXIT_PALETTE_EFFECT_BLACK);
}

#[test]
fn level_one_hit_slowing_and_objective_palettes_preserve_rgb6_integer_rules() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    let mut original = [0_u8; 768];
    original[0..6].copy_from_slice(&[63, 1, 2, 1, 2, 3]);

    mission.exit_palette_submode = LEVEL1_PALETTE_HIT_REQUEST;
    mission.advance_exit_palette_frame();
    assert_eq!(
        (
            mission.exit_palette_effect,
            mission.exit_palette_weight,
            mission.exit_palette_denominator,
        ),
        (LEVEL1_PALETTE_EFFECT_HIT, 4, 4)
    );
    assert_eq!(
        &mission.effective_palette_rgb6(&original)[0..6],
        &[0, 0, 0, 41, 2, 3]
    );

    mission.exit_palette_submode = LEVEL1_PALETTE_SLOWING_REQUEST;
    mission.exit_palette_count = 142;
    mission.advance_exit_palette_frame();
    assert_eq!(
        &mission.effective_palette_rgb6(&original)[0..6],
        &[0, 0, 0, 0, 2, 0]
    );

    mission.exit_palette_submode = LEVEL1_PALETTE_OBJECTIVE_REQUEST;
    mission.advance_exit_palette_frame();
    assert_eq!(
        (
            mission.exit_palette_submode,
            mission.exit_palette_effect,
            mission.exit_palette_weight,
            mission.exit_palette_denominator,
        ),
        (
            LEVEL1_PALETTE_OBJECTIVE_FADE,
            LEVEL1_PALETTE_EFFECT_OBJECTIVE,
            16,
            16,
        )
    );
    assert_eq!(
        &mission.effective_palette_rgb6(&original)[0..6],
        &[0, 0, 0, 49, 50, 51]
    );
    mission.advance_exit_palette_frame();
    assert_eq!(mission.exit_palette_weight, 16);
    mission.advance_exit_palette_frame();
    assert_eq!(mission.exit_palette_weight, 15);
}

#[test]
fn exit_action_phase_one_preserves_rejected_movement_deceleration_quirk() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.exit_sequence_active = true;
    mission.exit_sequence_phase = 1;
    mission.exit_target_source_entity_index = 0;
    let mut player = FlightState {
        position: Position {
            x: 4_000,
            y: 4_000,
            z: 128,
        },
        actual_speed: 8,
        ..FlightState::default()
    };
    let mut context = FlightContext::default();
    let mut camera_fov = 128;
    mission.advance_exit_sequence(
        &UniformMaterialWorld {
            material_mask: 0x100,
        },
        &mut player,
        &mut context,
        &mut camera_fov,
    );
    assert_eq!(
        mission.exit_last_movement_resolution,
        EXIT_MOVEMENT_REJECTED
    );
    assert_eq!(player.actual_speed, -4);
    assert_eq!(mission.exit_sequence_phase, 1);

    mission.advance_exit_sequence(
        &UniformMaterialWorld {
            material_mask: 0x100,
        },
        &mut player,
        &mut context,
        &mut camera_fov,
    );
    assert_eq!(player.actual_speed, 0);
    assert_eq!(mission.exit_sequence_phase, 4);
}

#[test]
fn exit_action_fov_target_timeout_and_axis_relaxation_use_exact_boundaries() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.exit_sequence_active = true;
    mission.exit_sequence_phase = 4;
    mission.exit_target_source_entity_index = 42;
    let mut player = FlightState {
        position: Position {
            x: 4_000,
            y: 4_000,
            z: 128,
        },
        roll_accumulator: 15,
        pitch_accumulator: -9,
        ..FlightState::default()
    };
    let mut context = FlightContext::default();
    let mut camera_fov = 128;

    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 5);
    assert_eq!(mission.exit_sequence_timer, 11);
    assert_eq!(camera_fov, 127);
    assert_eq!(player.roll_accumulator, 14);
    assert_eq!(player.pitch_accumulator, -7);
    while mission.exit_sequence_phase == 5 {
        mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    }
    assert_eq!(camera_fov, 121);
    assert_eq!(mission.exit_sequence_phase, 6);

    mission.exit_sequence_phase = 7;
    mission.exit_sequence_timer = 1;
    player.actual_speed = 100;
    let before_xy = (player.position.x, player.position.y);
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 10);
    assert_eq!((player.position.x, player.position.y), before_xy);
    assert_eq!(
        mission.exit_last_movement_resolution,
        EXIT_MOVEMENT_NOT_ATTEMPTED
    );
}

#[test]
fn exit_action_without_a_valid_target_uses_the_straight_flight_branch() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.exit_sequence_active = true;
    mission.exit_sequence_phase = 0;
    mission.exit_target_source_entity_index = u16::MAX;
    mission.exit_target_valid = true;
    let mut player = FlightState {
        position: Position {
            x: 4_000,
            y: 4_000,
            z: 128,
        },
        ..FlightState::default()
    };
    let mut context = FlightContext::default();
    let mut camera_fov = 128;
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_target_source_entity_index, 0);
    assert!(!mission.exit_target_valid);
    assert_eq!(mission.exit_sequence_phase, 1);
    assert_eq!(mission.exit_player_status_flags & 0x20, 0x20);

    mission.exit_sequence_phase = 8;
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 9);
    assert_eq!(mission.exit_sequence_timer, 127);
    assert_eq!(mission.exit_blur_mode, 2);
    assert_eq!(player.actual_speed, 108);
    assert_eq!(
        mission.exit_last_movement_resolution,
        EXIT_MOVEMENT_ACCEPTED
    );
}

#[test]
fn group4_exit_switch_runs_source_timers_and_writes_result_10() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.level_completed = true;
    mission.current_stage = 5;
    mission.current_text_selector = 53;
    let mut player = FlightState {
        entity_index: 152,
        position: Position {
            x: 4_000,
            y: 4_000,
            z: 128,
        },
        ..FlightState::default()
    };
    mission.step_switches(&player);
    let target = mission
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::ExitTarget)
        .copied()
        .unwrap();
    let exit_switch = mission
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::ExitSwitch)
        .copied()
        .unwrap();
    assert!(target.active);
    assert!(!target.visible);
    assert!(exit_switch.active);

    player.position = exit_switch.position;
    let allocation = mission
        .authored_allocations
        .iter_mut()
        .find(|allocation| allocation.authored_index == LEVEL1_EXIT_SWITCH_FEATURE)
        .unwrap();
    allocation.phase = 0;
    mission.step_switches(&player);
    assert!(mission.exit_sequence_active);
    assert!(
        mission
            .actors()
            .iter()
            .find(|actor| actor.kind == Level1ActorKind::ExitTarget)
            .unwrap()
            .visible
    );

    let mut context = FlightContext::default();
    let mut camera_fov = 128;
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 1);
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 3);
    while mission.exit_sequence_phase == 3 {
        mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    }
    assert_eq!(mission.exit_sequence_phase, 4);
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 5);
    assert_eq!(mission.exit_sequence_timer, 11);
    while mission.exit_sequence_phase == 5 {
        mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    }
    assert_eq!(mission.exit_sequence_phase, 6);
    assert_eq!(camera_fov, 121);
    mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
    assert_eq!(mission.exit_sequence_phase, 7);
    assert_eq!(mission.exit_sequence_timer, 511);
    for _ in 0..700 {
        mission.advance_exit_palette_frame();
        mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
        if mission.exit_sequence_complete {
            break;
        }
    }
    assert!(mission.level_completed, "tasks remain complete during exit");
    assert!(mission.exit_sequence_complete);
    assert!(!mission.exit_sequence_active);
    assert_eq!(mission.exit_result_code, 10);
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::ExitSequenceCompleted { result_code: 10 }
    )));
}

#[test]
fn complete_level1_route_reaches_every_objective_and_exit_result_10() {
    fn route_fixture_carrier_completion_guard(
        mission: &Level1MissionState,
        player_entity_index: u16,
    ) -> usize {
        const SOURCE_REBUILD_CADENCE_TURNS: usize = 2;
        const OBJECTIVE_OBSERVATION_SLACK_TURNS: usize = 2;

        let carrier = mission
            .mana_carrier()
            .copied()
            .expect("route fixture has an active stage-one carrier");
        let speed = u32::from(carrier.speed.cast_unsigned());
        let travel_turns = |distance: u32| usize::try_from(distance.div_ceil(speed)).unwrap();
        let carrier_to_castle = travel_turns(wrapping_xy_distance(
            carrier.position,
            mission.castle_position,
        ));
        let owned_spheres = mission
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active && sphere.owner_entity_index == player_entity_index)
            .collect::<Vec<_>>();
        // Returning to the castle between every remaining sphere is a
        // conservative fixture-specific upper bound: by triangle
        // inequality it also bounds the native nearest-live-member route.
        let owned_sphere_round_trips = owned_spheres
            .iter()
            .map(|sphere| {
                2 * travel_turns(wrapping_xy_distance(
                    mission.castle_position,
                    sphere.position,
                ))
            })
            .sum::<usize>();
        let altitude_floor = FlatWorld
            .ground_height(carrier.position)
            .wrapping_add(MANA_CARRIER_GROUND_CLEARANCE);
        let altitude_settling = if carrier.position.z > altitude_floor {
            usize::try_from(
                u32::from(carrier.position.z.abs_diff(altitude_floor))
                    .div_ceil(u32::from(MANA_CARRIER_DESCENT.unsigned_abs())),
            )
            .unwrap()
        } else {
            0
        };
        let source_rebuild_slack = SOURCE_REBUILD_CADENCE_TURNS * (owned_spheres.len() + 1);

        carrier_to_castle
            + owned_sphere_round_trips
            + altitude_settling
            + source_rebuild_slack
            + OBJECTIVE_OBSERVATION_SLACK_TURNS
    }

    fn record_selector(mission: &Level1MissionState, selectors: &mut Vec<u8>) {
        if selectors.last().copied() != Some(mission.current_text_selector) {
            selectors.push(mission.current_text_selector);
        }
    }

    fn remove_live_family(
        mission: &mut Level1MissionState,
        player: &FlightState,
        kind: Level1ActorKind,
    ) {
        for actor in mission
            .actors
            .iter_mut()
            .filter(|actor| actor.kind == kind && actor.active)
        {
            actor.pending_damage = actor.max_life.saturating_add(1);
            actor.pending_attacker = player.entity_index;
        }
        for _ in 0..24 {
            mission.step(&FlatWorld, player);
            if mission.count_alive(kind) == 0 {
                return;
            }
        }
        panic!("Level 1 family {kind:?} did not complete its source death path");
    }

    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.castle_stage_one_footprint = Some(CastleBuildFootprint::synthetic_stage_one());
    let mut mission = template.session(10_000, 50_000);
    let mut selectors = vec![mission.current_text_selector];
    let mut player = FlightState {
        entity_index: 152,
        position: LEVEL1_FIRST_WAYPOINT,
        ..FlightState::default()
    };

    mission.step(&FlatWorld, &player);
    record_selector(&mission, &mut selectors);
    assert_eq!(mission.current_stage, 1);

    player.position = Position {
        x: 36_000,
        y: LEVEL1_FIRST_WAYPOINT.y,
        z: LEVEL1_INITIAL_ZONE_SWITCH_CENTER.z,
    };
    for _ in 0..16 {
        mission.step(&FlatWorld, &player);
        if mission.allocation_slot(105).is_some_and(|slot| slot != 0) {
            break;
        }
    }
    player.position = Position {
        z: LEVEL1_INITIAL_ZONE_SWITCH_CENTER.z,
        ..LEVEL1_SECOND_WAYPOINT
    };
    for _ in 0..16 {
        mission.step(&FlatWorld, &player);
        if mission.current_stage == 2 {
            break;
        }
    }
    record_selector(&mission, &mut selectors);
    assert_eq!(mission.current_stage, 2);
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.count_alive(Level1ActorKind::Archer) == 4 {
            break;
        }
    }
    assert_eq!(mission.count_alive(Level1ActorKind::Archer), 4);

    let castle_jar_position = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .expect("Level 1 Castle jar")
        .position;
    player.position = castle_jar_position;
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.has_castle_spell {
            break;
        }
    }
    assert!(mission.has_castle_spell);

    remove_live_family(&mut mission, &player, Level1ActorKind::Archer);
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.current_stage == 3 {
            break;
        }
    }
    record_selector(&mission, &mut selectors);
    assert_eq!(mission.current_stage, 3);
    assert_eq!(
        mission
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active)
            .map(|sphere| sphere.mana)
            .sum::<i32>(),
        2_000
    );

    for _ in 0..80 {
        let holder = mission
            .actors
            .iter()
            .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
            .expect("collected Castle holder");
        if holder.state_timer == 0 {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    player.position = Position {
        x: 50_123,
        y: 50_321,
        z: 2_000,
    };
    mission.step_with_spells(&FlatWorld, &player, false, false, Some(0));
    for _ in 0..40 {
        if mission.castle_exists {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    assert!(mission.castle_exists);
    assert_eq!(mission.castle_level, CASTLE_STAGE_ONE_LEVEL);
    for _ in 0..24 {
        if mission.castle_action == 4 && mission.mana_carrier().is_some() {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    assert_eq!(mission.castle_action, 4);
    assert!(mission.mana_carrier().is_some());

    for source in 60_u16..64 {
        mission
            .spawn_mana_sphere_from_death(
                &FlatWorld,
                source,
                Position {
                    x: mission.castle_position.x.wrapping_add(512 * (source - 59)),
                    y: mission.castle_position.y,
                    z: mission.castle_position.z,
                },
                0,
                source,
                300,
                0,
            )
            .expect("synthetic Goat death routes through the real sphere constructor");
    }
    for sphere in &mut mission.mana_spheres {
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }
    let claimable_spheres = mission
        .mana_spheres
        .iter()
        .filter(|sphere| sphere.active && sphere.owner_entity_index != player.entity_index)
        .map(|sphere| sphere.id)
        .collect::<Vec<_>>();
    // The authored enemy Archers retain their faction owner; the four
    // synthetic Goat deaths are neutral. Possession claims both through
    // the same source ownership transition.
    assert_eq!(claimable_spheres.len(), 8);
    for sphere_id in claimable_spheres {
        let sphere_position = mission
            .mana_spheres
            .iter()
            .find(|sphere| sphere.id == sphere_id)
            .expect("neutral sphere")
            .position;
        player.position = Position {
            x: sphere_position.x,
            y: sphere_position.y.wrapping_add(384),
            z: sphere_position.z,
        };
        assert!(mission.spawn_possession(&player));
        for _ in 0..8 {
            mission.step_projectiles(&FlatWorld, &player);
            let impact_slots = mission
                .impacts
                .iter()
                .filter(|impact| impact.active && impact.model == POSSESSION_IMPACT_MODEL)
                .map(|impact| impact.source_entity_index)
                .collect::<Vec<_>>();
            for impact_slot in impact_slots {
                mission.step_impact_slot(&FlatWorld, &player, impact_slot);
            }
            mission.step_mana_spheres(&FlatWorld, player.entity_index);
            if mission
                .mana_spheres
                .iter()
                .find(|sphere| sphere.id == sphere_id)
                .is_some_and(|sphere| sphere.owner_entity_index == player.entity_index)
            {
                break;
            }
        }
        assert_eq!(
            mission
                .mana_spheres
                .iter()
                .find(|sphere| sphere.id == sphere_id)
                .expect("claimed sphere")
                .owner_entity_index,
            player.entity_index
        );
    }

    let route_fixture_carrier_guard =
        route_fixture_carrier_completion_guard(&mission, player.entity_index);
    let mut completion_turn = None;
    for turn in 1..=route_fixture_carrier_guard {
        mission.step(&FlatWorld, &player);
        if mission.current_stage >= 4 && mission.count_alive(Level1ActorKind::Firefly) == 5 {
            completion_turn = Some(turn);
            break;
        }
    }
    let completion_turn = completion_turn.unwrap_or_else(|| {
        let remaining_owned_spheres = mission
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active && sphere.owner_entity_index == player.entity_index)
            .map(|sphere| {
                (
                    sphere.id,
                    sphere.source_entity_index,
                    sphere.mana,
                    sphere.assigned_carrier_id,
                    sphere.position,
                    mission.arena.slots[usize::from(sphere.source_entity_index)],
                    mission.arena.pool.occupant(sphere.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        panic!(
            "route fixture carrier guard exhausted: guard={route_fixture_carrier_guard} \
             first_mismatch_state=(stage={}, castle_mana={}, percent={}, \
             remaining_owned_spheres={remaining_owned_spheres:?}, auxiliary={:?}, \
             player_dead={}, source_turn_active={}, carrier={:?})",
            mission.current_stage,
            mission.castle_mana,
            mission.secured_mana_percent(),
            mission
                .arena
                .targeting
                .class_10_auxiliary()
                .collect::<Vec<_>>(),
            mission.player_dead(),
            mission.source_turn_active,
            mission.mana_carrier
        );
    });
    assert!(
        completion_turn <= route_fixture_carrier_guard,
        "exact route completion turn {completion_turn} exceeds fixture-derived guard \
         {route_fixture_carrier_guard}"
    );
    record_selector(&mission, &mut selectors);
    assert_eq!(
        mission.current_stage,
        4,
        "castle_mana={} percent={} spheres={:?} carrier={:?}",
        mission.castle_mana,
        mission.secured_mana_percent(),
        mission.mana_spheres,
        mission.mana_carrier
    );
    assert!(mission.secured_mana_percent() >= i32::from(LEVEL1_CASTLE_MANA_PERCENT));
    assert_eq!(mission.count_alive(Level1ActorKind::Firefly), 5);

    for _ in 0..24 {
        if mission
            .actors
            .iter()
            .any(|actor| actor.kind == Level1ActorKind::SpeedSpellJar && actor.active)
        {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    let speed_jar_position = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar")
        .position;
    player.position = speed_jar_position;
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.has_speed_spell {
            break;
        }
    }
    assert!(mission.has_speed_spell);

    remove_live_family(&mut mission, &player, Level1ActorKind::Firefly);
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.level_completed {
            break;
        }
    }
    record_selector(&mission, &mut selectors);
    assert_eq!(selectors, [48, 49, 50, 51, 52, 53]);
    assert!(mission.level_completed);
    assert!(!mission.exit_sequence_complete);
    assert_eq!(mission.exit_result_code, 0);

    mission.step(&FlatWorld, &player);
    let exit_switch_position = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::ExitSwitch && actor.active)
        .expect("group 4 must activate the authored exit switch")
        .position;
    player.position = exit_switch_position;
    for _ in 0..8 {
        mission.step(&FlatWorld, &player);
        if mission.exit_sequence_active {
            break;
        }
    }
    assert!(mission.exit_sequence_active);
    assert!(!mission.exit_sequence_complete);

    let mut context = FlightContext::default();
    let mut camera_fov = 128;
    for _ in 0..800 {
        mission.advance_exit_palette_frame();
        mission.advance_exit_sequence(&FlatWorld, &mut player, &mut context, &mut camera_fov);
        if mission.exit_sequence_complete {
            break;
        }
    }
    assert!(mission.exit_sequence_complete);
    assert_eq!(mission.exit_result_code, 10);
    assert_eq!(
        mission
            .events()
            .iter()
            .filter(|event| matches!(
                event,
                Level1MissionEvent::ExitSequenceCompleted { result_code: 10 }
            ))
            .count(),
        1
    );
}

#[test]
fn switch_305_uses_strict_wrapped_xy_cadence_and_releases_group_33_without_sound() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut accepted = template.session(10_000, 1_000);
    accepted.activate_group(4);
    let switch_slot = accepted.allocation_slot(305).unwrap();
    let center = accepted
        .authored_allocations
        .iter()
        .find(|allocation| allocation.authored_index == 305)
        .unwrap()
        .position;
    let player = FlightState {
        position: Position {
            x: center.x.wrapping_add(2_168),
            y: center.y,
            z: i16::MAX,
        },
        ..FlightState::default()
    };
    accepted.step_switch_slot(&player, switch_slot);
    assert!(
        accepted
            .actors()
            .iter()
            .find(|actor| actor.authored_index == 306)
            .is_some_and(|firefly| firefly.active)
    );
    assert!(
        accepted
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::MissionSound { .. }))
    );

    let mut rejected = template.session(10_000, 1_000);
    rejected.activate_group(4);
    let switch_slot = rejected.allocation_slot(305).unwrap();
    let player = FlightState {
        position: Position {
            x: center.x.wrapping_add(2_169),
            y: center.y,
            z: i16::MIN,
        },
        ..FlightState::default()
    };
    rejected.step_switch_slot(&player, switch_slot);
    assert!(
        rejected
            .actors()
            .iter()
            .find(|actor| actor.authored_index == 306)
            .is_some_and(|firefly| !firefly.active)
    );
    rejected
        .authored_allocations
        .iter_mut()
        .find(|allocation| allocation.authored_index == 305)
        .unwrap()
        .phase = 1;
    let player = FlightState {
        position: center,
        ..FlightState::default()
    };
    rejected.step_switch_slot(&player, switch_slot);
    assert!(
        rejected
            .actors()
            .iter()
            .find(|actor| actor.authored_index == 306)
            .is_some_and(|firefly| !firefly.active),
        "non-cadence phases must not sample overlap"
    );
}

#[test]
fn switch_308_waits_for_dying_body_then_counts_seventeen_eligible_dispatches() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(4);
    let gate_slot = mission.allocation_slot(308).unwrap();
    let player = FlightState::default();

    mission.step_switch_slot(&player, gate_slot);
    assert_eq!(
        mission
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 308)
            .unwrap()
            .state_timer,
        0,
        "the live head blocks timer arming"
    );

    let head_index = mission
        .actors
        .iter()
        .position(|actor| actor.authored_index == 307)
        .unwrap();
    mission.actors[head_index].active = false;
    mission.actors[head_index].life = -1;
    for segment in &mut mission.multipart_segments {
        segment.action = MULTIPART_KILL_ACTION;
    }
    mission.step_switch_slot(&player, gate_slot);
    assert_eq!(
        mission
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 308)
            .unwrap()
            .state_timer,
        0,
        "live action-29 body nodes remain on the model-3 family list"
    );

    let segment_slots = mission
        .multipart_segments
        .iter()
        .map(|segment| segment.source_entity_index)
        .collect::<Vec<_>>();
    for slot in segment_slots {
        mission.arena.pool.disable_slot(slot);
        mission.arena.slots[usize::from(slot)].control_flags |= SOURCE_DISABLED_FLAG;
    }
    mission.multipart_segments.clear();
    mission.mark_allocation_pending_delete(307);
    mission.cleanup_pending_allocations();

    mission.step_switch_slot(&player, gate_slot);
    assert_eq!(
        mission
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 308)
            .unwrap()
            .state_timer,
        16
    );
    for _ in 0..15 {
        mission.step_switch_slot(&player, gate_slot);
    }
    assert_eq!(
        mission
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 308)
            .unwrap()
            .state_timer,
        1
    );
    assert_eq!(mission.count_alive(Level1ActorKind::MultipartHead), 0);

    mission.step_switch_slot(&player, gate_slot);
    assert_eq!(mission.count_alive(Level1ActorKind::MultipartHead), 3);
    assert_eq!(mission.multipart_segments().len(), 48);
    assert_eq!(
        mission
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Level1MissionEvent::MissionSound {
                        sound_id: EXIT_SWITCH_SOUND,
                        ..
                    }
                )
            })
            .count(),
        1
    );
}

fn switch_plan11_source_contract() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    let template = world.level1_mission();
    let switches = template
        .authored_allocations
        .iter()
        .filter(|allocation| allocation.kind == 11)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(switches.len(), 34);
    assert_eq!(
        switches
            .iter()
            .filter(|switch| switch.activation_group == 0)
            .count(),
        23
    );
    let mut initial_model_zero_groups = switches
        .iter()
        .filter(|switch| switch.activation_group == 0 && switch.subtype == 0)
        .map(|switch| switch.stage_tag)
        .collect::<Vec<_>>();
    initial_model_zero_groups.sort_unstable();
    assert_eq!(initial_model_zero_groups, (12_i16..=32).collect::<Vec<_>>());
    assert!((12_i16..=32).all(|group| {
        template
            .authored_allocations
            .iter()
            .any(|allocation| allocation.activation_group == group)
    }));
    assert!(
        switches
            .iter()
            .all(|switch| switch.source_entity_index != 0 || switch.activation_group > 0),
        "every group-0 switch is bound to the production reset arena"
    );
    assert_eq!(template.initial_class_5_census, 33);

    let switch = |mission: &Level1MissionState, authored_index| {
        mission
            .authored_allocations
            .iter()
            .position(|allocation| allocation.authored_index == authored_index)
            .expect("authored switch exists")
    };

    // `CompareAxisWithShift_106F0` is strict and wrapping. At the exact
    // summed extent model 0 rejects while model 1 accepts.
    let model_zero_threshold = (22_i16 << 8) + PLAYER_COLLISION_HALF_WIDTH;
    let mut model_zero_accept = template.session(10_000, 2_000);
    let index = switch(&model_zero_accept, 252);
    model_zero_accept.authored_allocations[index].phase = 0;
    let center = model_zero_accept.authored_allocations[index].position;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: center
                .x
                .wrapping_add_signed(model_zero_threshold.wrapping_sub(1)),
            y: center.y,
            z: i16::MAX,
        },
        ..FlightState::default()
    };
    let rebuilds_before = model_zero_accept.source_pool_rebuild_count;
    model_zero_accept.step_switch_slot(&player, 151);
    assert_eq!(model_zero_accept.stage_group_broadcasts, [12]);
    assert_eq!(
        model_zero_accept.source_pool_rebuild_count,
        rebuilds_before + 1
    );
    let target = model_zero_accept
        .authored_allocations
        .iter()
        .find(|allocation| allocation.authored_index == 253)
        .unwrap();
    assert!(target.consumed && target.state == AuthoredAllocationState::Active);
    assert_ne!(target.source_entity_index, 151);
    assert_eq!(
        model_zero_accept.arena.pool.occupant(151),
        Some(SourceOccupant::ImportedLive),
        "the triggering switch remains in the live arena through nested activation"
    );
    assert!(
        model_zero_accept
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::MissionSound { .. })),
        "model 0 is below the shared helper's model>3 sound threshold"
    );

    let mut model_zero_boundary = template.session(10_000, 2_000);
    let index = switch(&model_zero_boundary, 252);
    model_zero_boundary.authored_allocations[index].phase = 0;
    let player = FlightState {
        position: Position {
            x: center.x.wrapping_add_signed(model_zero_threshold),
            y: center.y,
            z: i16::MIN,
        },
        ..FlightState::default()
    };
    model_zero_boundary.step_switch_slot(&player, 151);
    assert!(model_zero_boundary.stage_group_broadcasts.is_empty());

    let model_one_threshold = (64_i16 << 8) + PLAYER_COLLISION_HALF_WIDTH;
    let mut model_one_overlap = template.session(10_000, 2_000);
    let index = switch(&model_one_overlap, 2);
    model_one_overlap.authored_allocations[index].phase = 0;
    let model_one_center = model_one_overlap.authored_allocations[index].position;
    let player = FlightState {
        position: Position {
            x: model_one_center
                .x
                .wrapping_add_signed(model_one_threshold.wrapping_sub(1)),
            y: model_one_center.y,
            z: i16::MIN,
        },
        ..FlightState::default()
    };
    model_one_overlap.step_switch_slot(&player, 48);
    assert!(model_one_overlap.stage_group_broadcasts.is_empty());

    let mut model_one_boundary = template.session(10_000, 2_000);
    let index = switch(&model_one_boundary, 2);
    model_one_boundary.authored_allocations[index].phase = 0;
    let player = FlightState {
        position: Position {
            x: model_one_center.x.wrapping_add_signed(model_one_threshold),
            y: model_one_center.y,
            z: i16::MAX,
        },
        ..FlightState::default()
    };
    model_one_boundary.step_switch_slot(&player, 48);
    assert_eq!(model_one_boundary.stage_group_broadcasts, [1]);
    assert!(
        model_one_boundary
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::MissionSound { .. }))
    );
    assert!(source_entities_overlap_xy(
        Position {
            x: u16::MAX - 4,
            y: 7,
            z: i16::MAX,
        },
        5,
        5,
        Position {
            x: 3,
            y: 7,
            z: i16::MIN,
        },
        4,
        4,
    ));
    assert!(!source_entities_overlap_xy(
        Position::default(),
        5,
        5,
        Position { x: 9, y: 0, z: 0 },
        4,
        4,
    ));

    // Consumption zero preserves the authored rows after live-list
    // removal; consumption one permanently zeros their source identity.
    let mut reusable = template.session(10_000, 2_000);
    reusable.activate_group_with_consume(13, false);
    let mut group_13_shapes = reusable
        .authored_allocations
        .iter()
        .filter(|allocation| allocation.activation_group == 13)
        .map(|allocation| {
            let record = reusable.arena.slots[usize::from(allocation.source_entity_index)];
            (record.class, record.model, record.action)
        })
        .collect::<Vec<_>>();
    group_13_shapes.sort_unstable();
    assert_eq!(
        group_13_shapes,
        [(10, 1, 1); 12]
            .into_iter()
            .chain([(10, 5, 5); 9])
            .chain([(10, 45, 51); 12])
            .collect::<Vec<_>>()
    );
    let group_13 = reusable
        .authored_allocations
        .iter()
        .filter(|allocation| allocation.activation_group == 13)
        .map(|allocation| (allocation.authored_index, allocation.source_entity_index))
        .collect::<Vec<_>>();
    assert_eq!(group_13.len(), 33);
    for (authored_index, _) in &group_13 {
        reusable.mark_allocation_pending_delete(*authored_index);
    }
    let census_before_empty = reusable.class_5_census;
    reusable.activate_group_with_consume(10, true);
    assert_eq!(reusable.stage_group_broadcasts, [13, 10]);
    assert_eq!(reusable.class_5_census, census_before_empty);
    for (authored_index, old_slot) in &group_13 {
        let allocation = &reusable.authored_allocations[switch(&reusable, *authored_index)];
        assert!(!allocation.consumed);
        assert_eq!(allocation.state, AuthoredAllocationState::Dormant);
        assert_eq!(reusable.arena.pool.occupant(*old_slot), None);
    }
    reusable.activate_group_with_consume(13, false);
    assert!(group_13.iter().all(|(authored_index, _)| {
        reusable
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == *authored_index)
            .is_some_and(|allocation| {
                allocation.state == AuthoredAllocationState::Active && !allocation.consumed
            })
    }));

    let mut consumed = template.session(10_000, 2_000);
    consumed.activate_group_with_consume(34, true);
    assert_eq!(consumed.class_5_census, 36);
    let group_34 = consumed
        .authored_allocations
        .iter()
        .filter(|allocation| allocation.activation_group == 34)
        .map(|allocation| (allocation.authored_index, allocation.source_entity_index))
        .collect::<Vec<_>>();
    assert_eq!(group_34.len(), 3);
    for (authored_index, _) in &group_34 {
        consumed.mark_allocation_pending_delete(*authored_index);
    }
    consumed.activate_group_with_consume(10, true);
    for (authored_index, old_slot) in &group_34 {
        let allocation = &consumed.authored_allocations[switch(&consumed, *authored_index)];
        assert!(allocation.consumed);
        assert_eq!(allocation.state, AuthoredAllocationState::Released);
        assert_eq!(consumed.arena.pool.occupant(*old_slot), None);
    }
    consumed.activate_group_with_consume(34, true);
    assert_eq!(consumed.class_5_census, 36);
    assert!(group_34.iter().all(|(authored_index, _)| {
        consumed
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == *authored_index)
            .is_some_and(|allocation| allocation.source_entity_index == 0)
    }));

    // Authored identity is metadata, not dispatch. Renumbering the live
    // row proves there is no selected-index switch shortcut left.
    let mut renumbered = template.session(10_000, 2_000);
    let index = switch(&renumbered, 252);
    renumbered.authored_allocations[index].authored_index = 1_199;
    renumbered.authored_allocations[index].phase = 0;
    let player = FlightState {
        position: center,
        ..FlightState::default()
    };
    renumbered.step_switch_slot(&player, 151);
    assert_eq!(renumbered.stage_group_broadcasts, [12]);

    // Model 17 emits sound before its group activation and disables only
    // after the nested constructor scan.
    let mut sound_order = template.session(10_000, 2_000);
    sound_order.activate_group(3);
    let index = switch(&sound_order, 109);
    let source_slot = sound_order.authored_allocations[index].source_entity_index;
    sound_order.authored_allocations[index].state_timer = 1;
    sound_order.events.clear();
    sound_order.step_switch_slot(&FlightState::default(), source_slot);
    assert!(matches!(
        sound_order.events().first(),
        Some(Level1MissionEvent::MissionSound {
            sound_id: EXIT_SWITCH_SOUND,
            ..
        })
    ));
    assert_eq!(sound_order.stage_group_broadcasts.last(), Some(&11));
    assert!(
        sound_order
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 100)
            .is_some_and(|allocation| allocation.state == AuthoredAllocationState::Active)
    );
    assert_eq!(
        sound_order.authored_allocations[index].state,
        AuthoredAllocationState::PendingDelete
    );

    let mut first = template.session(10_000, 2_000);
    let mut second = template.session(10_000, 2_000);
    for mission in [&mut first, &mut second] {
        let index = switch(mission, 252);
        mission.authored_allocations[index].phase = 0;
        mission.step_switch_slot(&player, 151);
        mission.activate_group_with_consume(10, true);
    }
    assert_eq!(first.source_arena_hash_v1(), second.source_arena_hash_v1());
}

fn authored_groups_plan12_source_contract() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    let template = world.level1_mission();
    let owner_authored =
        std::fs::read(private_root.join("generated/level1-export-m/authored-level.bin"))
            .expect("owner authored Level 1 rows");
    let features = parse_authored_features(&owner_authored).expect("authored Level 1 rows");

    let dense_houses = vec![5, 6, 8, 9, 10, 11, 12, 13, 14, 64, 66, 107];
    let dense_fires = (261_u16..=272).collect::<Vec<_>>();
    let dense_effects = (295_u16..=303).collect::<Vec<_>>();
    let sparse_houses = [
        110, 136, 143, 145, 147, 149, 151, 187, 191, 195, 197, 199, 201, 203, 205, 207, 209, 211,
    ];
    let sparse_fires = [
        260, 259, 251, 250, 249, 248, 247, 246, 230, 229, 228, 227, 226, 225, 224, 223, 222, 221,
    ];
    let sparse_effects = [
        294, 293, 292, 291, 290, 289, 288, 287, 286, 285, 284, 283, 282, 281, 280, 279, 278, 277,
    ];
    let mut expected = vec![(13_i16, dense_houses, dense_fires, dense_effects)];
    expected.extend((0..18).map(|ordinal| {
        (
            14 + ordinal as i16,
            vec![sparse_houses[ordinal]],
            vec![sparse_fires[ordinal]],
            vec![sparse_effects[ordinal]],
        )
    }));
    expected.push((
        32,
        (213_u16..=216).collect(),
        (217_u16..=220).collect(),
        (273_u16..=276).collect(),
    ));

    let mut total_houses = 0;
    let mut total_fires = 0;
    let mut total_effects = 0;
    for (group, houses, fires, effects) in &expected {
        let family_rows = |model| {
            template
                .authored_allocations
                .iter()
                .filter(|allocation| {
                    allocation.activation_group == *group
                        && allocation.kind == 10
                        && allocation.subtype == model
                })
                .map(|allocation| allocation.authored_index)
                .collect::<Vec<_>>()
        };
        assert_eq!(family_rows(45), *houses, "group {group} house census");
        assert_eq!(family_rows(1), *fires, "group {group} fire census");
        assert_eq!(family_rows(5), *effects, "group {group} effect census");
        let mut source_order = houses
            .iter()
            .chain(fires)
            .chain(effects)
            .copied()
            .collect::<Vec<_>>();
        source_order.sort_unstable();
        assert_eq!(
            template
                .authored_allocations
                .iter()
                .filter(|allocation| {
                    allocation.activation_group == *group
                        && allocation.kind == 10
                        && matches!(allocation.subtype, 1 | 5 | 45)
                })
                .map(|allocation| allocation.authored_index)
                .collect::<Vec<_>>(),
            source_order,
            "group {group} constructor order"
        );
        for authored_index in source_order {
            let allocation = template
                .authored_allocations
                .iter()
                .find(|allocation| allocation.authored_index == authored_index)
                .unwrap();
            let feature = features[usize::from(authored_index)];
            assert_eq!(
                allocation.position,
                Position {
                    x: (u16::from(feature.tile_x) << 8).wrapping_add(128),
                    y: (u16::from(feature.tile_y) << 8).wrapping_add(128),
                    z: world.ground_height(Position {
                        x: (u16::from(feature.tile_x) << 8).wrapping_add(128),
                        y: (u16::from(feature.tile_y) << 8).wrapping_add(128),
                        z: 0,
                    }),
                }
            );
            assert_eq!(
                (
                    allocation.word_10,
                    allocation.parameter_2,
                    allocation.parameter_3
                ),
                (0, 0, 0)
            );
            assert_eq!(
                allocation.parameter_1,
                match allocation.subtype {
                    45 => 37,
                    5 => 1,
                    1 => 0,
                    _ => unreachable!(),
                }
            );
        }
        total_houses += houses.len();
        total_fires += fires.len();
        total_effects += effects.len();
    }
    assert_eq!((total_houses, total_fires, total_effects), (34, 34, 31));
    assert!(
        template
            .authored_allocations
            .iter()
            .all(|allocation| allocation.activation_group != 10),
        "authored group 10 is the reachable empty-group no-op"
    );

    // Every group is entered through its live class-11/model-0 proximity
    // row. With the owner reset arena, all constructors allocate in the
    // exact ascending free-slot sequence and a second overlap is inert.
    let initial_free = template
        .initial_source_slots
        .iter()
        .filter(|slot| slot.index != 0 && !slot.active)
        .map(|slot| slot.index)
        .collect::<Vec<_>>();
    for (group, houses, fires, effects) in &expected {
        let mut mission = template.session(10_000, 2_000);
        let switch_index = mission
            .authored_allocations
            .iter()
            .position(|allocation| {
                allocation.kind == 11
                    && allocation.activation_group == 0
                    && allocation.stage_tag == *group
            })
            .expect("group proximity switch");
        let switch_slot = mission.authored_allocations[switch_index].source_entity_index;
        mission.authored_allocations[switch_index].phase = 0;
        mission.arena.slots[usize::from(switch_slot)].phase = 0;
        let player = FlightState {
            position: mission.authored_allocations[switch_index].position,
            ..FlightState::default()
        };
        mission.begin_source_turn();
        mission.dispatch_source_slot(&world, &player, switch_slot, false, false, None);

        let mut rows = houses
            .iter()
            .chain(fires)
            .chain(effects)
            .copied()
            .collect::<Vec<_>>();
        rows.sort_unstable();
        assert_eq!(mission.stage_group_broadcasts.last(), Some(group));
        assert_eq!(
            rows.iter()
                .map(|authored_index| mission.allocation_slot(*authored_index).unwrap())
                .collect::<Vec<_>>(),
            initial_free[..rows.len()]
        );
        assert!(rows.iter().all(|authored_index| {
            mission
                .authored_allocations
                .iter()
                .find(|allocation| allocation.authored_index == *authored_index)
                .is_some_and(|allocation| {
                    allocation.consumed && allocation.state == AuthoredAllocationState::Active
                })
        }));
        for authored_index in &rows {
            let slot = mission.allocation_slot(*authored_index).unwrap();
            let allocation = mission
                .authored_allocations
                .iter()
                .find(|allocation| allocation.authored_index == *authored_index)
                .unwrap();
            let position = match allocation.subtype {
                45 => mission.authored_houses[usize::from(slot)].unwrap().position,
                1 => {
                    mission.ambient_entities[usize::from(slot)]
                        .unwrap()
                        .position
                }
                5 => {
                    mission
                        .impacts
                        .iter()
                        .find(|impact| impact.source_entity_index == slot)
                        .unwrap()
                        .position
                }
                _ => unreachable!(),
            };
            assert!(
                mission
                    .arena
                    .map_chains
                    .entity_chain(position.x.to_be_bytes()[0], position.y.to_be_bytes()[0])
                    .contains(&slot)
            );
        }
        let allocated = rows
            .iter()
            .map(|index| mission.allocation_slot(*index).unwrap())
            .collect::<Vec<_>>();
        mission.step_switch_slot_in_world(&world, &player, switch_slot);
        assert_eq!(
            rows.iter()
                .map(|index| mission.allocation_slot(*index).unwrap())
                .collect::<Vec<_>>(),
            allocated,
            "consumed group {group} must not duplicate"
        );
    }

    let group = 14_i16;
    let group_rows = [110_u16, 260, 294];
    let mut lifecycle = template.session(10_000, 2_000);
    let switch_index = lifecycle
        .authored_allocations
        .iter()
        .position(|allocation| {
            allocation.kind == 11
                && allocation.activation_group == 0
                && allocation.stage_tag == group
        })
        .unwrap();
    let switch_slot = lifecycle.authored_allocations[switch_index].source_entity_index;
    lifecycle.authored_allocations[switch_index].phase = 0;
    lifecycle.arena.slots[usize::from(switch_slot)].phase = 0;
    let player = FlightState {
        position: lifecycle.authored_allocations[switch_index].position,
        ..FlightState::default()
    };
    let minimap_before = lifecycle.minimap_marks(&player);
    lifecycle.begin_source_turn();
    let global_after_turn_start = lifecycle.global_rng;
    lifecycle.dispatch_source_slot(&world, &player, switch_slot, false, false, None);
    let house_slot = lifecycle.allocation_slot(group_rows[0]).unwrap();
    let fire_slot = lifecycle.allocation_slot(group_rows[1]).unwrap();
    let effect_slot = lifecycle.allocation_slot(group_rows[2]).unwrap();
    let house = lifecycle.authored_houses[usize::from(house_slot)].unwrap();
    assert_eq!(
        (
            house.entity_index,
            house.source_id,
            house.max_life,
            house.life,
            house.occupants,
            house.action,
            house.phase,
            house.xtype,
            house.building_index,
            house.capacity,
            house.control_flags,
            house.parameter,
        ),
        (
            house_slot,
            house_slot,
            30,
            30,
            2,
            HOUSE_TERRAIN_TO_LIVE_ACTION,
            house_slot as u8,
            0,
            37,
            1,
            0x0000_000d,
            HouseParameter {
                life_mana_scalar: 20,
                flags: 8,
                destruction_successor: 37,
            },
        )
    );
    assert_eq!(
        (
            house.collision_half_width,
            house.collision_half_depth,
            house.collision_half_height,
        ),
        (1_280, 1_280, 256)
    );
    let fire = lifecycle.ambient_entities[usize::from(fire_slot)].unwrap();
    assert_eq!(
        (
            fire.source_entity_index,
            fire.parent_entity_index,
            fire.source_id,
            fire.max_life,
            fire.life,
            fire.class,
            fire.model,
        ),
        (fire_slot, 0, fire_slot, 1, 1, 10, 1)
    );
    assert_eq!(
        (
            fire.action,
            fire.phase,
            fire.control_flags,
            fire.entity_rng,
            fire.render_parameter_index,
            fire.animation_limit,
            fire.actual_speed,
        ),
        (
            1,
            fire_slot as u8,
            0x0002_0004,
            fire_slot.wrapping_add(global_after_turn_start as u16),
            41,
            1,
            16,
        )
    );
    let effect = *lifecycle
        .impacts
        .iter()
        .find(|impact| impact.source_entity_index == effect_slot)
        .unwrap();
    assert_eq!(
        (
            effect.source_projectile_id,
            effect.owner_entity_index,
            effect.external_target_entity_index,
            effect.model,
            effect.payload,
            effect.life_ticks,
            effect.entity_rng,
            effect.animation_frame,
            effect.damage_submitted,
        ),
        (
            0,
            0,
            0,
            WATER_SPLASH_MODEL,
            0,
            8,
            effect_slot.wrapping_add(global_after_turn_start as u16),
            0,
            false,
        )
    );
    assert!(lifecycle.possessed_buildings().iter().any(|building| {
        building.entity_index == house_slot
            && building.active
            && building.render_parameter_index == POSSESSED_BUILDING_RENDER_INDEX
    }));
    assert!(fire.visible());
    assert!(effect.active);

    // All owner-reset free slots are above the group-14 switch, so these
    // allocations execute later in the same ascending source turn.
    for slot in switch_slot.saturating_add(1)..ENTITY_POOL_SIZE as u16 {
        lifecycle.dispatch_source_slot(&world, &player, slot, false, false, None);
    }
    assert_eq!(
        (
            lifecycle.authored_houses[usize::from(house_slot)]
                .unwrap()
                .life,
            lifecycle.ambient_entities[usize::from(fire_slot)]
                .unwrap()
                .life,
        ),
        (29, 0)
    );
    let effect = lifecycle
        .impacts
        .iter()
        .find(|impact| impact.source_entity_index == effect_slot)
        .unwrap();
    assert_eq!((effect.life_ticks, effect.animation_frame), (7, 1));
    assert!(lifecycle.events().iter().any(|event| {
        matches!(
            event,
            Level1MissionEvent::WaterSplashed {
                splash_id,
                sound_id: WATER_SPLASH_SOUND,
                ..
            } if *splash_id == effect.id
        )
    }));
    assert!(lifecycle.events().iter().any(|event| {
        matches!(
            event,
            Level1MissionEvent::MissionSound {
                sound_id: 3,
                source_entity_index,
                ..
            } if *source_entity_index == fire_slot
        )
    }));
    let fire_audio_order = lifecycle
        .events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Level1MissionEvent::MissionSound {
                    sound_id: 3,
                    source_entity_index,
                    ..
                } if *source_entity_index == fire_slot
            )
        })
        .unwrap();
    let effect_audio_order = lifecycle
        .events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Level1MissionEvent::WaterSplashed {
                    splash_id,
                    sound_id: WATER_SPLASH_SOUND,
                    ..
                } if *splash_id == effect.id
            )
        })
        .unwrap();
    assert!(fire_audio_order < effect_audio_order);
    assert_eq!(lifecycle.minimap_marks(&player), minimap_before);
    lifecycle.finish_source_turn(&player);

    lifecycle.begin_source_turn();
    lifecycle.dispatch_source_slot(&world, &player, fire_slot, false, false, None);
    assert!(lifecycle.events().iter().all(|event| !matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: 3,
            source_entity_index,
            ..
        } if *source_entity_index == fire_slot
    )));
    lifecycle.finish_source_turn(&player);

    for _ in 1..30 {
        lifecycle.begin_source_turn();
        lifecycle.dispatch_source_slot(&world, &player, house_slot, false, false, None);
        lifecycle.finish_source_turn(&player);
    }
    let live_house = lifecycle.authored_houses[usize::from(house_slot)].unwrap();
    assert_eq!(
        (
            live_house.action,
            live_house.life,
            live_house.control_flags & 1,
        ),
        (crate::house::HOUSE_LIVE_ACTION, 20_000, 1)
    );
    {
        let house = lifecycle.authored_houses[usize::from(house_slot)]
            .as_mut()
            .unwrap();
        house.pending_damage = 123;
        house.pending_attacker = fire_slot.cast_signed();
    }
    lifecycle.begin_source_turn();
    lifecycle.dispatch_source_slot(&world, &player, house_slot, false, false, None);
    lifecycle.finish_source_turn(&player);
    let damaged_house = lifecycle.authored_houses[usize::from(house_slot)].unwrap();
    assert_eq!(
        (
            damaged_house.action,
            damaged_house.life,
            damaged_house.pending_damage,
            damaged_house.pending_attacker,
        ),
        (crate::house::HOUSE_LIVE_ACTION, 19_877, 0, 0)
    );

    // Fire action 1 has two remaining bodies, while action 5 has eight;
    // the following dispatch disables and immediately reclaims each slot.
    for _ in 0..2 {
        lifecycle.begin_source_turn();
        lifecycle.dispatch_source_slot(&world, &player, fire_slot, false, false, None);
        lifecycle.finish_source_turn(&player);
    }
    assert_eq!(lifecycle.arena.pool.occupant(fire_slot), None);
    assert!(
        lifecycle
            .ambient_entities()
            .all(|entity| entity.source_entity_index != fire_slot)
    );
    for _ in 0..8 {
        lifecycle.begin_source_turn();
        lifecycle.dispatch_source_slot(&world, &player, effect_slot, false, false, None);
        lifecycle.finish_source_turn(&player);
    }
    let last_live = lifecycle
        .impacts()
        .iter()
        .find(|impact| impact.source_entity_index == effect_slot)
        .copied()
        .unwrap();
    assert_eq!(
        (
            last_live.life_ticks,
            last_live.animation_frame,
            last_live.active
        ),
        (-1, 9, true)
    );
    lifecycle.begin_source_turn();
    lifecycle.dispatch_source_slot(&world, &player, effect_slot, false, false, None);
    lifecycle.finish_source_turn(&player);
    assert_eq!(lifecycle.arena.pool.occupant(effect_slot), None);
    assert!(
        lifecycle
            .impacts()
            .iter()
            .all(|impact| impact.source_entity_index != effect_slot)
    );
    assert!(group_rows.iter().all(|authored_index| {
        lifecycle
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == *authored_index)
            .is_some_and(|allocation| {
                allocation.consumed
                    && (allocation.state == AuthoredAllocationState::Active
                        || allocation.state == AuthoredAllocationState::Released)
            })
    }));

    // Under arena exhaustion `sub_4A1E0` keeps the successful prefix,
    // consumes the failed suffix, and never rolls back earlier rows.
    let mut pressure = template.session(10_000, 2_000);
    let pressure_switch = pressure
        .authored_allocations
        .iter()
        .position(|allocation| {
            allocation.kind == 11 && allocation.activation_group == 0 && allocation.stage_tag == 14
        })
        .unwrap();
    let pressure_switch_slot = pressure.authored_allocations[pressure_switch].source_entity_index;
    pressure.authored_allocations[pressure_switch].phase = 0;
    pressure.arena.slots[usize::from(pressure_switch_slot)].phase = 0;
    for slot in 1..ENTITY_POOL_SIZE {
        if matches!(
            pressure.arena.pool.occupants[slot],
            None | Some(SourceOccupant::ImportedLive)
        ) {
            pressure.arena.pool.occupants[slot] = Some(SourceOccupant::ImportedLive);
            pressure.arena.slots[slot].active = true;
            pressure.arena.slots[slot].class = 1;
        }
        pressure.arena.pool.replaceable[slot] = false;
    }
    for slot in [900_usize, 901] {
        pressure.arena.pool.occupants[slot] = None;
        clear_source_record(&mut pressure.arena.slots[slot]);
    }
    let pressure_player = FlightState {
        position: pressure.authored_allocations[pressure_switch].position,
        ..FlightState::default()
    };
    pressure.begin_source_turn();
    pressure.dispatch_source_slot(
        &world,
        &pressure_player,
        pressure_switch_slot,
        false,
        false,
        None,
    );
    assert_eq!(
        group_rows
            .iter()
            .map(|index| pressure.allocation_slot(*index).unwrap())
            .collect::<Vec<_>>(),
        [900, 901, 0]
    );
    assert_eq!(
        group_rows
            .iter()
            .map(|index| {
                let allocation = pressure
                    .authored_allocations
                    .iter()
                    .find(|allocation| allocation.authored_index == *index)
                    .unwrap();
                (allocation.consumed, allocation.state)
            })
            .collect::<Vec<_>>(),
        [
            (true, AuthoredAllocationState::Active),
            (true, AuthoredAllocationState::Active),
            (true, AuthoredAllocationState::Dormant),
        ]
    );

    // A source slot below the triggering switch cannot run until the next
    // turn even though its constructor completed during this dispatch.
    let mut lower = template.session(10_000, 2_000);
    let lower_switch = lower
        .authored_allocations
        .iter()
        .position(|allocation| {
            allocation.kind == 11 && allocation.activation_group == 0 && allocation.stage_tag == 14
        })
        .unwrap();
    let lower_switch_slot = lower.authored_allocations[lower_switch].source_entity_index;
    lower.authored_allocations[lower_switch].phase = 0;
    lower.arena.slots[usize::from(lower_switch_slot)].phase = 0;
    for slot in 1..ENTITY_POOL_SIZE {
        if matches!(
            lower.arena.pool.occupants[slot],
            None | Some(SourceOccupant::ImportedLive)
        ) {
            lower.arena.pool.occupants[slot] = Some(SourceOccupant::ImportedLive);
            lower.arena.slots[slot].active = true;
            lower.arena.slots[slot].class = 1;
        }
        lower.arena.pool.replaceable[slot] = false;
    }
    lower.arena.pool.occupants[1] = None;
    clear_source_record(&mut lower.arena.slots[1]);
    let lower_player = FlightState {
        position: lower.authored_allocations[lower_switch].position,
        ..FlightState::default()
    };
    lower.begin_source_turn();
    lower.dispatch_source_slot(&world, &lower_player, lower_switch_slot, false, false, None);
    assert_eq!(lower.allocation_slot(110), Some(1));
    assert_eq!(lower.authored_houses[1].unwrap().life, 30);
    for slot in lower_switch_slot.saturating_add(1)..ENTITY_POOL_SIZE as u16 {
        lower.dispatch_source_slot(&world, &lower_player, slot, false, false, None);
    }
    assert_eq!(lower.authored_houses[1].unwrap().life, 30);
    lower.finish_source_turn(&lower_player);
    lower.begin_source_turn();
    lower.dispatch_source_slot(&world, &lower_player, 1, false, false, None);
    assert_eq!(lower.authored_houses[1].unwrap().life, 29);
    lower.finish_source_turn(&lower_player);

    let mut empty = template.session(10_000, 2_000);
    let before = empty.source_arena_hash_v1();
    empty.activate_group_with_consume(10, true);
    assert_eq!(empty.stage_group_broadcasts, [10]);
    assert_eq!(
        empty
            .authored_allocations
            .iter()
            .filter(|allocation| allocation.activation_group == 10)
            .count(),
        0
    );
    assert_ne!(empty.source_arena_hash_v1(), before);

    let mut first = template.session(10_000, 2_000);
    let mut second = template.session(10_000, 2_000);
    for mission in [&mut first, &mut second] {
        let switch = mission
            .authored_allocations
            .iter()
            .position(|allocation| {
                allocation.kind == 11
                    && allocation.activation_group == 0
                    && allocation.stage_tag == 32
            })
            .unwrap();
        let source_slot = mission.authored_allocations[switch].source_entity_index;
        mission.authored_allocations[switch].phase = 0;
        mission.arena.slots[usize::from(source_slot)].phase = 0;
        let player = FlightState {
            position: mission.authored_allocations[switch].position,
            ..FlightState::default()
        };
        mission.begin_source_turn();
        mission.dispatch_source_slot(&world, &player, source_slot, false, false, None);
        for slot in source_slot.saturating_add(1)..ENTITY_POOL_SIZE as u16 {
            mission.dispatch_source_slot(&world, &player, slot, false, false, None);
        }
        mission.finish_source_turn(&player);
    }
    assert_eq!(first.source_arena_hash_v1(), second.source_arena_hash_v1());
    assert_eq!(
        first.authored_houses().copied().collect::<Vec<_>>(),
        second.authored_houses().copied().collect::<Vec<_>>()
    );
    assert_eq!(first.impacts(), second.impacts());
}
