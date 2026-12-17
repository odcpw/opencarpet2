#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the accepted PLAN-20 inventory strengthens this existing route test in place"
)]
fn spatial_and_objective_switch_chain_activates_jar_then_archers() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let mut player = FlightState {
        entity_index: 152,
        position: LEVEL1_FIRST_WAYPOINT,
        ..FlightState::default()
    };
    mission.step(&FlatWorld, &player);
    assert_eq!(mission.current_stage, 1);
    assert!(
        !mission
            .actors()
            .iter()
            .any(|actor| actor.kind == Level1ActorKind::CastleSpellJar && actor.active)
    );

    // O0 itself does not spawn G1. Leaving the large group-0 switch
    // volume does; idx99 then observes completed O0 and chains G2.
    player.position = Position {
        x: 36_000,
        y: LEVEL1_FIRST_WAYPOINT.y,
        z: LEVEL1_INITIAL_ZONE_SWITCH_CENTER.z,
    };
    for _ in 0..10 {
        mission.step(&FlatWorld, &player);
        if mission.allocation_slot(105).is_some_and(|slot| slot != 0) {
            break;
        }
    }
    assert_eq!(mission.current_stage, 1);

    player.position = Position {
        z: LEVEL1_INITIAL_ZONE_SWITCH_CENTER.z,
        ..LEVEL1_SECOND_WAYPOINT
    };
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission
            .actors()
            .iter()
            .any(|actor| actor.kind == Level1ActorKind::Archer && actor.active)
        {
            break;
        }
    }
    assert_eq!(mission.current_stage, 2);
    assert!(
        mission
            .actors()
            .iter()
            .any(|actor| actor.kind == Level1ActorKind::CastleSpellJar && actor.active)
    );
    assert_eq!(
        mission
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Archer && actor.active)
            .count(),
        4
    );

    // FlatWorld puts the jar at z=0; descend into its source pickup
    // volume after the switch-chain assertions.
    player.position.z = 0;
    for _ in 0..4 {
        mission.step(&FlatWorld, &player);
        if mission.has_castle_spell {
            break;
        }
    }
    assert!(mission.has_castle_spell);
    let castle_holder = mission
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    assert!(castle_holder.active);
    assert!(castle_holder.collected);
    assert_eq!(castle_holder.action, 6);
    assert_eq!(castle_holder.state_timer, 64);

    let pickup_position = Position {
        x: 12_000,
        y: 14_000,
        z: 0,
    };
    let pickup_player = FlightState {
        entity_index: 152,
        position: pickup_position,
        ..FlightState::default()
    };
    let mut ordered = template.session(10_000, 1_000);
    ordered.has_fireball = false;
    ordered.has_possession = false;
    ordered.has_castle_spell = false;
    ordered.has_speed_spell = false;
    ordered.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut ordered, pickup_player.entity_index);
    for (family, source_slot) in [(0, 603), (1, 601), (2, 602), (3, 600)] {
        install_spell_pickup(
            &mut ordered,
            family,
            SPELL_WORLD_PICKUP_ACTIONS[usize::from(family)],
            source_slot,
            pickup_position,
        );
    }
    ordered.begin_source_turn_at(pickup_position);
    for source_slot in 600..=603 {
        ordered.dispatch_source_slot(&FlatWorld, &pickup_player, source_slot, false, false, None);
    }
    assert_eq!(ordered.spell_acquisition_order, [600, 601, 602, 603]);
    assert_eq!(
        ordered
            .events
            .iter()
            .filter_map(|event| match event {
                Level1MissionEvent::SpellCollected { family, .. } => Some(*family),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [3, 1, 2, 0],
        "overlapping world pickups follow source dispatch, not authored actor order"
    );
    assert!(ordered.has_fireball);
    assert!(ordered.has_possession);
    assert!(ordered.has_castle_spell);
    assert!(ordered.has_speed_spell);
    let ordered_hash = ordered.source_arena_hash_v1();
    let mut reordered = ordered.clone();
    reordered.spell_acquisition_order.swap(0, 1);
    assert_ne!(
        reordered.source_arena_hash_v1(),
        ordered_hash,
        "source-arena digest covers future hand-selection order"
    );
    for (family, holder_action) in SPELL_HOLDER_ACTIONS.iter().copied().enumerate() {
        let actor = ordered
            .actors
            .iter()
            .find(|actor| {
                actor.class == SPELL_PICKUP_CLASS
                    && usize::from(actor.model) == family
                    && actor.collected
            })
            .expect("world pickup became a holder");
        assert_eq!(actor.action, holder_action);
        assert_eq!(actor.state_timer, 64);
        assert!(!actor.visible);
    }
    let mut fire = crate::SpellFireContext {
        left_holder_index: 10,
        right_holder_index: 11,
        holders: vec![
            SpellActivationHolder {
                entity_index: 10,
                model: FIREBALL_SPELL_FAMILY,
                ..SpellActivationHolder::default()
            },
            SpellActivationHolder {
                entity_index: 11,
                model: POSSESSION_SPELL_FAMILY,
                ..SpellActivationHolder::default()
            },
        ],
        ..crate::SpellFireContext::default()
    };
    let mut context = FlightContext {
        spell_fire: Some(fire.clone()),
        ..FlightContext::default()
    };
    ordered.sync_collected_spell_holders(&mut context);
    fire = context.spell_fire.expect("spell registry");
    assert_eq!(
        fire.holders
            .iter()
            .map(|holder| holder.entity_index)
            .collect::<Vec<_>>(),
        [10, 11, 600, 601, 602, 603]
    );
    assert_eq!(
        (
            fire.left_holder_index,
            fire.selected_holder_index,
            fire.selected_spell_ui_index,
        ),
        (603, 603, FIREBALL_SPELL_FAMILY),
        "the last source-dispatched acquisition owns the replacement hand"
    );

    let far_player = FlightState {
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 0,
        },
        ..pickup_player
    };
    let mut player_scan = template.session(10_000, 1_000);
    player_scan.has_fireball = false;
    player_scan.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    for source_slot in 148..=152 {
        install_test_player_source(&mut player_scan, source_slot);
    }
    install_spell_pickup(
        &mut player_scan,
        FIREBALL_SPELL_FAMILY,
        SPELL_WORLD_PICKUP_ACTIONS[usize::from(FIREBALL_SPELL_FAMILY)],
        650,
        pickup_position,
    );
    let base_player_view = player_scan
        .source_entity_views(&far_player, &[])
        .into_iter()
        .find(|view| view.source_entity_index == far_player.entity_index)
        .expect("local player source view");
    let mut wrong_color = base_player_view;
    wrong_color.source_entity_index = 148;
    wrong_color.source_id = 148;
    wrong_color.authority = SourceEntityAuthority::ImportedRecord;
    wrong_color.position = pickup_position;
    let mut dead = base_player_view;
    dead.source_entity_index = 149;
    dead.position = pickup_position;
    dead.life = -1;
    let mut wrong_model = base_player_view;
    wrong_model.source_entity_index = 150;
    wrong_model.position = pickup_position;
    wrong_model.model = 1;
    let mut first_eligible = base_player_view;
    first_eligible.source_entity_index = 151;
    first_eligible.position = pickup_position;
    let player_views = [wrong_color, dead, wrong_model, first_eligible];
    player_scan.begin_source_turn_at(far_player.position);
    player_scan.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &far_player,
        &player_views,
        650,
        false,
        false,
        None,
        0,
        0,
    );
    let scanned_holder = player_scan
        .actors
        .iter()
        .find(|actor| actor.source_entity_index == 650)
        .expect("source-list pickup holder");
    assert_eq!(
        (scanned_holder.collected, scanned_holder.owner_id),
        (true, 151),
        "dead, wrong-model, and wrong-color rows are skipped before the first eligible local row"
    );
    assert!(player_scan.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: SPEED_PICKUP_SOUND,
            source_entity_index: 151,
            position,
            ..
        } if *position == pickup_position
    )));

    let mut phase_rejected = template.session(10_000, 1_000);
    phase_rejected.has_fireball = false;
    phase_rejected.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut phase_rejected, pickup_player.entity_index);
    install_spell_pickup(
        &mut phase_rejected,
        FIREBALL_SPELL_FAMILY,
        SPELL_WORLD_PICKUP_ACTIONS[usize::from(FIREBALL_SPELL_FAMILY)],
        650,
        pickup_position,
    );
    phase_rejected
        .actors
        .iter_mut()
        .find(|actor| actor.source_entity_index == 650)
        .expect("phase discriminator pickup")
        .phase = 1;
    phase_rejected.arena.slots[650].phase = 1;
    phase_rejected.begin_source_turn_at(pickup_position);
    phase_rejected.dispatch_source_slot(&FlatWorld, &pickup_player, 650, false, false, None);
    assert!(
        !phase_rejected.has_fireball,
        "non-fourth phase cannot collect an otherwise eligible pickup"
    );

    let mut grounded = template.session(10_000, 1_000);
    grounded.has_fireball = false;
    grounded.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut grounded, pickup_player.entity_index);
    install_spell_pickup(
        &mut grounded,
        FIREBALL_SPELL_FAMILY,
        SPELL_WORLD_PICKUP_ACTIONS[usize::from(FIREBALL_SPELL_FAMILY)],
        650,
        Position {
            z: 500,
            ..pickup_position
        },
    );
    grounded
        .actors
        .iter_mut()
        .find(|actor| actor.source_entity_index == 650)
        .expect("grounding discriminator pickup")
        .phase = 1;
    grounded.arena.slots[650].phase = 1;
    grounded.begin_source_turn_at(far_player.position);
    grounded.dispatch_source_slot(
        &RaisedMaterialWorld {
            ground_height: 100,
            material_mask: 0,
        },
        &far_player,
        650,
        false,
        false,
        None,
    );
    assert_eq!(
        grounded
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == 650)
            .expect("grounded pickup")
            .position
            .z,
        372,
        "class-15 terrain relaxation precedes cadence and player scanning"
    );

    let mut already_enabled = template.session(10_000, 1_000);
    already_enabled.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut already_enabled, pickup_player.entity_index);
    install_spell_pickup(
        &mut already_enabled,
        FIREBALL_SPELL_FAMILY,
        SPELL_WORLD_PICKUP_ACTIONS[usize::from(FIREBALL_SPELL_FAMILY)],
        650,
        pickup_position,
    );
    already_enabled.begin_source_turn_at(pickup_position);
    already_enabled.dispatch_source_slot(&FlatWorld, &pickup_player, 650, false, false, None);
    assert!(
        already_enabled.spell_acquisition_order.is_empty(),
        "an already enabled family is not acquired again"
    );

    let mut hand_mission = template.session(10_000, 1_000);
    hand_mission.has_fireball = false;
    hand_mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut hand_mission, pickup_player.entity_index);
    install_spell_pickup(
        &mut hand_mission,
        FIREBALL_SPELL_FAMILY,
        SPELL_WORLD_PICKUP_ACTIONS[usize::from(FIREBALL_SPELL_FAMILY)],
        600,
        pickup_position,
    );
    hand_mission.begin_source_turn_at(pickup_position);
    hand_mission.dispatch_source_slot(&FlatWorld, &pickup_player, 600, false, false, None);
    for (left, right, expected_left, expected_right) in [
        (0, 0, 600, 0),
        (10, 0, 10, 600),
        (0, 11, 600, 11),
        (10, 11, 600, 11),
    ] {
        let holders = [left, right]
            .into_iter()
            .filter(|holder| *holder != 0)
            .map(|entity_index| SpellActivationHolder {
                entity_index,
                ..SpellActivationHolder::default()
            })
            .collect();
        let mut hand_context = FlightContext {
            spell_fire: Some(crate::SpellFireContext {
                left_holder_index: left,
                right_holder_index: right,
                holders,
                ..crate::SpellFireContext::default()
            }),
            ..FlightContext::default()
        };
        hand_mission.sync_collected_spell_holders(&mut hand_context);
        let hand = hand_context.spell_fire.expect("hand projection");
        assert_eq!(
            (
                hand.left_holder_index,
                hand.right_holder_index,
                hand.selected_holder_index,
                hand.selected_spell_ui_index,
            ),
            (expected_left, expected_right, 600, FIREBALL_SPELL_FAMILY,),
            "source hand rule mismatch for initial ({left}, {right})"
        );
    }

    let mut override_mission = template.session(10_000, 1_000);
    override_mission.has_fireball = false;
    override_mission.has_possession = false;
    override_mission.has_castle_spell = false;
    override_mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_test_player_source(&mut override_mission, pickup_player.entity_index);
    for (family, source_slot) in [
        (FIREBALL_SPELL_FAMILY, 600),
        (POSSESSION_SPELL_FAMILY, 601),
        (CASTLE_SPELL_FAMILY, 602),
    ] {
        install_spell_pickup(
            &mut override_mission,
            family,
            SPELL_WORLD_PICKUP_ACTIONS[usize::from(family)],
            source_slot,
            pickup_position,
        );
    }
    override_mission.set_spell_pickup_hand_override(600, 2);
    override_mission.set_spell_pickup_hand_override(601, 1);
    override_mission.begin_source_turn_at(pickup_position);
    let mut override_context = FlightContext {
        spell_fire: Some(crate::SpellFireContext {
            left_holder_index: 10,
            right_holder_index: 11,
            holders: vec![
                SpellActivationHolder {
                    entity_index: 10,
                    ..SpellActivationHolder::default()
                },
                SpellActivationHolder {
                    entity_index: 11,
                    ..SpellActivationHolder::default()
                },
            ],
            ..crate::SpellFireContext::default()
        }),
        ..FlightContext::default()
    };
    override_mission.dispatch_source_slot(&FlatWorld, &pickup_player, 600, false, false, None);
    assert!(
        !override_mission
            .spell_pickup_hand_overrides
            .contains_key(&600)
    );
    assert_eq!(
        override_mission.spell_acquisition_hand_overrides.get(&600),
        Some(&2)
    );
    override_mission.sync_collected_spell_holders(&mut override_context);
    assert_eq!(
        (
            override_context
                .spell_fire
                .as_ref()
                .expect("force-left projection")
                .left_holder_index,
            override_context
                .spell_fire
                .as_ref()
                .expect("force-left projection")
                .right_holder_index,
        ),
        (600, 11),
        "word_0x4A == 2 forces the left hand"
    );
    override_mission.dispatch_source_slot(&FlatWorld, &pickup_player, 601, false, false, None);
    assert!(
        !override_mission
            .spell_pickup_hand_overrides
            .contains_key(&601)
    );
    override_mission.sync_collected_spell_holders(&mut override_context);
    assert_eq!(
        (
            override_context
                .spell_fire
                .as_ref()
                .expect("force-right projection")
                .left_holder_index,
            override_context
                .spell_fire
                .as_ref()
                .expect("force-right projection")
                .right_holder_index,
        ),
        (600, 601),
        "nonzero word_0x4A other than two forces the right hand"
    );
    override_mission.dispatch_source_slot(&FlatWorld, &pickup_player, 602, false, false, None);
    assert!(
        !override_mission
            .spell_acquisition_hand_overrides
            .contains_key(&602)
    );
    override_mission.sync_collected_spell_holders(&mut override_context);
    assert_eq!(
        (
            override_context
                .spell_fire
                .as_ref()
                .expect("reset hand projection")
                .left_holder_index,
            override_context
                .spell_fire
                .as_ref()
                .expect("reset hand projection")
                .right_holder_index,
        ),
        (602, 601),
        "consumed overrides do not leak into the next zero-override pickup"
    );

    for alias_family in [FIREBALL_SPELL_FAMILY, POSSESSION_SPELL_FAMILY] {
        let mut alias = template.session(10_000, 1_000);
        alias.has_castle_spell = true;
        alias.arena.pool = Level1SourcePool::from_free_stack(&[700]).unwrap();
        install_spell_pickup(
            &mut alias,
            alias_family,
            SPELL_HOLDER_ACTIONS[usize::from(alias_family)],
            650,
            pickup_position,
        );
        let alias_actor = alias
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == 650)
            .expect("non-castle class-15 alias");
        alias_actor.collected = true;
        alias_actor.state_value = 123;
        assert_eq!(alias.castle_holder_active_value(), 0);
        alias.set_castle_holder_active_value(77);
        assert_eq!(
            alias
                .actors
                .iter()
                .find(|actor| actor.source_entity_index == 650)
                .expect("non-castle alias after setter")
                .state_value,
            123,
            "Castle active-value selector rejects family {alias_family}"
        );
        alias
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == 650)
            .expect("non-castle alias before cast")
            .state_value = 0;
        let alias_mana = alias.player_mana;
        assert!(
            !alias.cast_initial_castle(&FlatWorld, &pickup_player, 0),
            "Castle cast selector rejects collected family {alias_family}"
        );
        assert!(alias.projectiles.is_empty());
        assert_eq!(alias.player_mana, alias_mana);
    }

    for family in 0..SPELL_FAMILY_COUNT {
        let family = u8::try_from(family).unwrap();
        let mut respawning = template.session(10_000, 1_000);
        respawning.has_fireball = false;
        respawning.has_possession = false;
        respawning.has_castle_spell = false;
        respawning.has_speed_spell = false;
        respawning.arena.pool = Level1SourcePool::from_free_stack(&[700]).unwrap();
        install_test_player_source(&mut respawning, pickup_player.entity_index);
        install_spell_pickup(
            &mut respawning,
            family,
            SPELL_RESPAWNING_PICKUP_ACTIONS[usize::from(family)],
            650,
            pickup_position,
        );
        {
            let stale = respawning
                .actors
                .iter_mut()
                .find(|actor| actor.source_entity_index == 650)
                .expect("respawning pickup to poison");
            stale.max_life = 987;
            stale.life = 654;
            stale.pending_damage = 321;
            stale.pending_attacker = 222;
            stale.entity_rng = 0xdead;
            stale.yaw = 444;
            stale.desired_heading = 555;
            stale.min_speed = 66;
            stale.actual_speed = 77;
            stale.max_speed = 88;
            stale.target_entity_index = 333;
            stale.linked_entity_index = 334;
            stale.multipart_first_segment_index = 335;
            stale.movement_blocked = true;
            stale.stage_var_1 = 7;
            stale.stage_var_2 = 8;
            stale.attack_substate = 9;
            stale.animation_frame = 10;
        }
        respawning.begin_source_turn_at(pickup_position);
        respawning.dispatch_source_slot(&FlatWorld, &pickup_player, 650, false, false, None);
        let holder = respawning
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == 650)
            .expect("respawning pickup holder");
        assert!(holder.collected);
        assert_eq!(holder.action, SPELL_HOLDER_ACTIONS[usize::from(family)]);
        assert_eq!(holder.owner_id, pickup_player.entity_index.cast_signed());
        let replacement = respawning
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == 700)
            .expect("same-family replacement");
        assert_eq!(
            (replacement.class, replacement.model, replacement.action),
            (
                SPELL_PICKUP_CLASS,
                family,
                SPELL_RESPAWNING_PICKUP_ACTIONS[usize::from(family)],
            )
        );
        assert!(replacement.active);
        assert!(!replacement.collected);
        assert!(replacement.visible);
        assert_eq!(replacement.position, pickup_position);
        assert_eq!(replacement.action, holder.action + 2);
        assert_eq!(
            (
                replacement.authored_index,
                replacement.max_life,
                replacement.life,
                replacement.pending_damage,
                replacement.pending_attacker,
                replacement.yaw,
                replacement.desired_heading,
                replacement.min_speed,
                replacement.actual_speed,
                replacement.max_speed,
            ),
            (0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
            "replacement uses fresh constructor life, RNG-adjacent, and movement state"
        );
        assert_eq!(
            (
                replacement.target_entity_index,
                replacement.linked_entity_index,
                replacement.multipart_first_segment_index,
                replacement.movement_blocked,
                replacement.stage_var_1,
                replacement.stage_var_2,
                replacement.attack_substate,
                replacement.state_value,
                replacement.state_timer,
                replacement.animation_frame,
            ),
            (0, 0, 0, false, 0, 0, 0, 0, 0, 0),
            "replacement uses fresh constructor linkage and action state"
        );
        let replacement_source = respawning.arena.slots[700];
        assert_eq!(replacement.entity_rng, replacement_source.entity_rng);
        assert_ne!(replacement.entity_rng, holder.entity_rng);
        assert_eq!(
            (
                replacement_source.class,
                replacement_source.model,
                replacement_source.action,
                replacement_source.phase,
                replacement.phase,
                replacement_source.control_flags,
            ),
            (
                SPELL_PICKUP_CLASS,
                family,
                SPELL_RESPAWNING_PICKUP_ACTIONS[usize::from(family)],
                700_u16.to_le_bytes()[0],
                700_u16.to_le_bytes()[0],
                8,
            ),
            "replacement source record is the fresh same-family constructor"
        );
        assert_eq!(
            respawning.arena.pool.occupant(700),
            Some(SourceOccupant::SpellPickup { family })
        );
        let fresh_rng = replacement.entity_rng;
        respawning.begin_source_turn_at(far_player.position);
        respawning.dispatch_source_slot(&FlatWorld, &far_player, 700, false, false, None);
        let replacement = respawning
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == 700)
            .expect("replacement after its own source dispatch");
        assert_eq!(
            (
                replacement.collected,
                replacement.life,
                replacement.max_life,
                replacement.entity_rng,
                replacement.phase,
                respawning.arena.slots[700].entity_rng,
                respawning.arena.slots[700].phase,
            ),
            (false, 0, 0, fresh_rng, 189, fresh_rng, 189),
            "later dispatch preserves and advances the fresh replacement source state"
        );

        let mut exhausted = template.session(10_000, 1_000);
        exhausted.has_fireball = false;
        exhausted.has_possession = false;
        exhausted.has_castle_spell = false;
        exhausted.has_speed_spell = false;
        exhausted.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
        install_test_player_source(&mut exhausted, pickup_player.entity_index);
        install_spell_pickup(
            &mut exhausted,
            family,
            SPELL_RESPAWNING_PICKUP_ACTIONS[usize::from(family)],
            650,
            pickup_position,
        );
        exhausted.begin_source_turn_at(pickup_position);
        exhausted.dispatch_source_slot(&FlatWorld, &pickup_player, 650, false, false, None);
        assert!(
            exhausted
                .actors
                .iter()
                .find(|actor| actor.source_entity_index == 650)
                .is_some_and(|actor| actor.collected),
            "allocation failure cannot roll back family {family} acquisition"
        );
        assert_eq!(
            exhausted
                .actors
                .iter()
                .filter(|actor| {
                    actor.class == SPELL_PICKUP_CLASS
                        && actor.model == family
                        && actor.active
                        && !actor.collected
                })
                .count(),
            0,
            "allocation failure creates no family {family} replacement"
        );
    }
}

#[test]
fn archer_particle_pose_updates_original_collision_offset() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(3);
    let archer = mission.actors.iter_mut()
        .find(|actor| actor.authored_index == 101).unwrap();
    assert_eq!(archer.collision_vertical_offset, 125);
    for (uses_alternate, expected) in [(true, 120), (false, 125)] {
        archer.entity_rng = (0..=u16::MAX)
            .find(|seed| (next_rng16(*seed) % 20 <= 10) == uses_alternate).unwrap();
        crate::level1_mission::archers::enter_archer_attack_pose(archer);
        assert_eq!(archer.collision_vertical_offset, expected);
        crate::level1_mission::archers::leave_archer_attack_pose(archer);
        assert_eq!(archer.collision_vertical_offset, 125);
    }
}

#[test]
fn archer_constructor_cadence_acquires_and_spawns_source_shaped_arrow() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(3);
    let first = mission
        .actors()
        .iter()
        .find(|actor| actor.authored_index == 101)
        .copied()
        .unwrap();
    assert_eq!(first.source_entity_index, 1);
    assert_eq!(first.phase, 0);
    assert_eq!(first.actual_speed, ARCHER_MIN_SPEED);
    let expected_rng = next_rng16(1);
    assert_eq!(first.entity_rng, expected_rng);
    assert_eq!(first.yaw, ((expected_rng & 0x07ff) as i16).wrapping_sub(1));

    let mut target = first.position;
    move_entity(&mut target, first.yaw, 0, 1_024);
    let player = FlightState {
        entity_index: 152,
        position: target,
        ..FlightState::default()
    };
    mission.step(&FlatWorld, &player);
    let first = mission
        .actors()
        .iter()
        .find(|actor| actor.authored_index == 101)
        .unwrap();
    assert_eq!(first.action, 34);
    assert_eq!(first.actual_speed, 0);
    assert!(matches!(first.render_parameter_index, Some(1 | 206)));

    let mut arrow_id = None;
    for _ in 0..ARCHER_DECISION_CADENCE {
        mission.step(&FlatWorld, &player);
        if let Some(Level1MissionEvent::ArcherArrowSpawned { projectile_id, .. }) = mission
            .events()
            .iter()
            .find(|event| matches!(event, Level1MissionEvent::ArcherArrowSpawned { .. }))
        {
            arrow_id = Some(*projectile_id);
            break;
        }
    }
    let arrow_id = arrow_id.expect("Archer attack cadence must create an arrow");
    assert!(mission.projectiles().iter().any(|projectile| {
        matches!(
            projectile,
            Level1Projectile::ArcherArrow(arrow)
                if arrow.id == arrow_id
                    && arrow.speed == ARCHER_ARROW_SPEED
                    && arrow.life_ticks <= ARCHER_ARROW_LIFETIME_TICKS
                    && arrow.payload == ARCHER_ARROW_PAYLOAD
        )
    }));
}

#[test]
fn archer_ground_clamp_and_avoidance_follow_source_heading_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut actor = template
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .unwrap();
    actor.position = Position {
        x: 0x10f8,
        y: 0x1080,
        z: 256,
    };
    actor.yaw = 512;
    actor.desired_heading = 512;
    actor.actual_speed = 30;

    let mut direct = actor.position;
    relax_to_terrain(&mut direct, &FlatWorld, 0, -128);
    move_entity(&mut direct, actor.yaw, 0, actor.actual_speed);
    let world = OneBlockedTileWorld {
        blocked_x: (direct.x >> 8) as u8,
        blocked_y: (direct.y >> 8) as u8,
    };
    assert_ne!(
        (actor.position.x >> 8, actor.position.y >> 8),
        (direct.x >> 8, direct.y >> 8)
    );

    let expected_heading = [
        actor.yaw.wrapping_add(341) & 0x07ff,
        archer_second_avoidance_heading(actor.yaw),
        archer_opposite_heading(actor.yaw),
    ]
    .into_iter()
    .find(|heading| {
        let mut candidate = actor.position;
        relax_to_terrain(&mut candidate, &world, 0, -128);
        move_entity(&mut candidate, *heading, 0, actor.actual_speed);
        let changed_tile =
            (actor.position.x >> 8, actor.position.y >> 8) != (candidate.x >> 8, candidate.y >> 8);
        !changed_tile || archer_candidate_is_valid(&world, candidate)
    })
    .expect("one source avoidance heading is clear");
    let resident_start = actor;
    assert_eq!(move_archer(&mut actor, &world), ArcherMoveResult::Alternate);
    assert_eq!(actor.position.z, 128);
    assert_ne!(
        (actor.position.x >> 8, actor.position.y >> 8),
        (direct.x >> 8, direct.y >> 8)
    );
    assert_eq!(
        actor.yaw,
        expected_heading.wrapping_add(turn_toward(
            expected_heading,
            actor.desired_heading,
            ARCHER_TURN_LIMIT,
        )) & 0x07ff
    );

    let mut resident_mission = template.session(10_000, 1_000);
    resident_mission.arena.pool = Level1SourcePool::from_free_stack(&[500]).unwrap();
    let resident_slot = resident_mission
        .spawn_house_resident(resident_start.position, 4, 33, 0)
        .unwrap()
        .unwrap();
    let resident = resident_mission.dynamic_residents[usize::from(resident_slot)]
        .as_mut()
        .unwrap();
    resident.position = resident_start.position;
    resident.yaw = resident_start.yaw;
    resident.desired_heading = resident_start.desired_heading;
    resident.actual_speed = resident_start.actual_speed;
    resident.life = resident_start.life;
    assert_eq!(
        move_resident_archer(resident, &world),
        ArcherMoveResult::Alternate
    );
    assert_eq!(
        (
            resident.position,
            resident.yaw,
            resident.life,
            resident.movement_blocked,
        ),
        (
            actor.position,
            actor.yaw,
            actor.life,
            actor.movement_blocked,
        ),
        "authored and house-spawned Archers share the exact movement body"
    );

    let mut wrapped_actor = resident_start;
    wrapped_actor.position = Position {
        x: u16::MAX - 5,
        y: 20_000,
        z: 0,
    };
    wrapped_actor.yaw = 512;
    wrapped_actor.desired_heading = 512;
    wrapped_actor.actual_speed = 30;
    let mut predicted_wrap = wrapped_actor.position;
    move_entity(
        &mut predicted_wrap,
        wrapped_actor.yaw,
        0,
        wrapped_actor.actual_speed,
    );
    assert!(
        predicted_wrap.x < 100,
        "the source-width X coordinate wraps before collision validation"
    );
    assert_eq!(
        move_archer(&mut wrapped_actor, &FlatWorld),
        ArcherMoveResult::DirectCrossTile
    );
    let resident = resident_mission.dynamic_residents[usize::from(resident_slot)]
        .as_mut()
        .unwrap();
    resident.position = Position {
        x: u16::MAX - 5,
        y: 20_000,
        z: 0,
    };
    resident.yaw = 512;
    resident.desired_heading = 512;
    resident.actual_speed = 30;
    assert_eq!(
        move_resident_archer(resident, &FlatWorld),
        ArcherMoveResult::DirectCrossTile
    );
    assert_eq!(resident.position, wrapped_actor.position);
}

#[test]
fn archer_altitude_descends_by_128_and_clamps_to_ground_zero() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut actor = template
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .unwrap();
    actor.position = Position {
        x: 10_000,
        y: 10_000,
        z: 300,
    };
    actor.actual_speed = 0;

    assert_eq!(
        move_archer(&mut actor, &FlatWorld),
        ArcherMoveResult::DirectSameTile
    );
    assert_eq!(actor.position.z, 172);
    move_archer(&mut actor, &FlatWorld);
    assert_eq!(actor.position.z, 44);
    move_archer(&mut actor, &FlatWorld);
    assert_eq!(actor.position.z, 0);
}

#[test]
fn archer_slope_threshold_accepts_19_and_rejects_20() {
    let position = Position {
        x: 0x1080,
        y: 0x1080,
        z: 0,
    };
    let slope_19 = OneCornerSlopeWorld {
        tile_x: 0x10,
        tile_y: 0x10,
        raw_height: 19,
    };
    let slope_20 = OneCornerSlopeWorld {
        raw_height: 20,
        ..slope_19
    };
    assert_eq!(tile_slope_metric(&slope_19, position), 19);
    assert!(archer_candidate_is_valid(&slope_19, position));
    assert_eq!(tile_slope_metric(&slope_20, position), 20);
    assert!(!archer_candidate_is_valid(&slope_20, position));
}

#[test]
fn archer_exhausting_all_source_candidates_sets_life_to_minus_one() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut actor = template
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .unwrap();
    actor.position = Position {
        x: 0x1080,
        y: 0x1080,
        z: 0,
    };
    actor.yaw = 0;
    actor.desired_heading = 0;
    actor.actual_speed = 384;

    assert_eq!(
        move_archer(&mut actor, &UniformMaterialWorld { material_mask: 1 }),
        ArcherMoveResult::Blocked
    );
    assert_eq!(
        actor.position,
        Position {
            x: 0x1080,
            y: 0x1080,
            z: 0
        }
    );
    assert_eq!(actor.yaw, 0x0400);
    assert_eq!(actor.life, -1);
}

#[test]
fn archer_byte_preserving_avoidance_headings_match_reconstructed_c() {
    assert_eq!(archer_second_avoidance_heading(0x0123), 0x07ce);
    assert_eq!(archer_second_avoidance_heading(0x0000), 0x06ab);
    assert_eq!(archer_opposite_heading(0x0123), 0x0523);
    assert_eq!(archer_opposite_heading(0x07ff), 0x03ff);
}

#[test]
fn archer_roam_links_nearest_unlinked_peer_when_no_target_is_available() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut archers = template
        .actors()
        .iter()
        .filter(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .take(4)
        .collect::<Vec<_>>();
    archers[0].active = true;
    archers[0].source_entity_index = 10;
    archers[0].position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    archers[0].yaw = 0;
    archers[0].desired_heading = 0;
    archers[0].phase = 0;
    archers[0].actual_speed = 0;
    for (index, distance) in [(1, 768_u16), (2, 512), (3, 512)] {
        archers[index].active = true;
        archers[index].source_entity_index =
            10 + u16::try_from(index).expect("focused Archer ordinal fits u16");
        archers[index].position = Position {
            x: 10_000,
            y: 10_000_u16.wrapping_sub(distance),
            z: 0,
        };
    }
    let mut views = archers.clone();
    views.reverse();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 40_000,
            y: 40_000,
            z: 0,
        },
        ..FlightState::default()
    };

    let mut targeting_lists = TargetingSourceLists::default();
    let mut rebuilt_order = views
        .iter()
        .map(|actor| actor.source_entity_index)
        .collect::<Vec<_>>();
    rebuilt_order.sort_unstable();
    let model = usize::from(archers[0].model);
    let mut tail = 0;
    for source_slot in rebuilt_order {
        TargetingSourceLists::append(
            &mut targeting_lists.class_5_model_heads[model],
            &mut tail,
            &mut targeting_lists.next,
            source_slot,
        );
    }
    step_archer_roam(
        &mut archers[0],
        &FlatWorld,
        &player,
        &views,
        &[],
        &targeting_lists,
    );
    assert_eq!(archers[0].action, 35);
    assert_eq!(
        archers[0].linked_entity_index, 12,
        "equal nearest distance retains the first rebuilt-list row, not actor container order"
    );

    archers[0].action = ARCHER_ACTION;
    archers[0].linked_entity_index = 0;
    archers[3].position.y = 9_744;
    let mut nearer_views = archers.clone();
    nearer_views.reverse();
    step_archer_roam(
        &mut archers[0],
        &FlatWorld,
        &player,
        &nearer_views,
        &[],
        &targeting_lists,
    );
    assert_eq!(
        archers[0].linked_entity_index, 13,
        "distance order may replace the earlier source row only on strict improvement"
    );
}

#[test]
fn linked_archer_copies_peer_target_and_enters_attack_pose_on_source_cadence() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut archers = template
        .actors()
        .iter()
        .filter(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .take(2)
        .collect::<Vec<_>>();
    archers[0].active = true;
    archers[0].source_entity_index = 10;
    archers[0].action = 35;
    archers[0].linked_entity_index = 11;
    archers[0].phase = ARCHER_DECISION_CADENCE;
    archers[0].actual_speed = ARCHER_MIN_SPEED;
    archers[1].active = true;
    archers[1].source_entity_index = 11;
    archers[1].action = 34;
    archers[1].target_entity_index = 152;
    let views = archers.clone();

    step_archer_linked(&mut archers[0], &FlatWorld, &views);
    assert_eq!(archers[0].action, 34);
    assert_eq!(archers[0].target_entity_index, 152);
    assert_eq!(archers[0].linked_entity_index, 0);
    assert_eq!(archers[0].actual_speed, 0);
    assert!(matches!(archers[0].render_parameter_index, Some(1 | 206)));
}

#[test]
fn linked_archer_damage_immediately_alerts_valid_partner() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(3);
    let archer_indices = mission
        .actors
        .iter()
        .enumerate()
        .filter_map(|(index, actor)| (actor.kind == Level1ActorKind::Archer).then_some(index))
        .take(2)
        .collect::<Vec<_>>();
    let follower_index = archer_indices[0];
    let partner_index = archer_indices[1];
    let partner_slot = mission.actors[partner_index].source_entity_index;
    mission.actors[follower_index].action = 35;
    mission.actors[follower_index].linked_entity_index = partner_slot;
    mission.actors[follower_index].pending_damage = 250;
    mission.actors[follower_index].pending_attacker = 152;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 40_000,
            y: 40_000,
            z: 0,
        },
        ..FlightState::default()
    };

    mission.step(&FlatWorld, &player);
    let follower = mission.actors[follower_index];
    let partner = mission.actors[partner_index];
    assert_eq!(follower.action, 34);
    assert_eq!(follower.target_entity_index, 152);
    assert_eq!(follower.linked_entity_index, 0);
    assert_eq!(partner.action, 34);
    assert_eq!(partner.target_entity_index, 152);
    assert_eq!(partner.linked_entity_index, 0);
}

#[test]
fn archer_absence_drives_group5_immediately_and_speed_jar_after_source_delay() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 4_000);
    mission.activate_group(3);
    mission.objective_states = [2, 2, 1, 1, 1];
    mission.current_stage = 2;
    mission.current_text_selector = 50;

    // idx109 arms to 16 in the G3 spawn update because that update's
    // rebuilt model-4 list predates the newly allocated Archers.
    mission
        .authored_allocations
        .iter_mut()
        .find(|allocation| allocation.authored_index == 109)
        .unwrap()
        .state_timer = 16;
    let archer_indices = mission
        .actors
        .iter_mut()
        .filter_map(|actor| {
            (actor.kind == Level1ActorKind::Archer).then(|| {
                actor.active = false;
                actor.authored_index
            })
        })
        .collect::<Vec<_>>();
    for authored_index in archer_indices {
        mission.mark_allocation_pending_delete(authored_index);
    }

    mission.step(&FlatWorld, &FlightState::default());
    assert_eq!(mission.objective_states[2], 2);
    assert_eq!(mission.current_stage, 3);
    assert_eq!(
        mission
            .authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == 109)
            .unwrap()
            .state_timer,
        15
    );

    // The next update's objective switch idx153 creates G5. Its sole
    // switch normally reuses a lower slot and therefore waits for the
    // following source scan before it can create G6.
    mission.step(&FlatWorld, &FlightState::default());
    assert!(mission.allocation_slot(190).is_some_and(|slot| slot != 0));
    assert_eq!(mission.count_alive(Level1ActorKind::Firefly), 0);

    mission.objective_states[3] = 2;
    mission.step(&FlatWorld, &FlightState::default());
    assert_eq!(mission.count_alive(Level1ActorKind::Firefly), 5);

    for _ in 0..12 {
        mission.step(&FlatWorld, &FlightState::default());
        assert!(
            !mission
                .actors()
                .iter()
                .any(|actor| actor.kind == Level1ActorKind::SpeedSpellJar && actor.active)
        );
    }
    mission.step(&FlatWorld, &FlightState::default());
    assert!(
        mission
            .actors()
            .iter()
            .any(|actor| actor.kind == Level1ActorKind::SpeedSpellJar && actor.active)
    );
}

#[test]
fn speed_release_is_model17_timed_and_independent_of_archer_survival() {
    fn switch_index(mission: &Level1MissionState) -> usize {
        mission
            .authored_allocations
            .iter()
            .position(|allocation| allocation.authored_index == 109)
            .expect("row 109 Archer-extinction switch")
    }

    fn speed_index(mission: &Level1MissionState) -> usize {
        mission
            .authored_allocations
            .iter()
            .position(|allocation| allocation.authored_index == 100)
            .expect("row 100 Speed jar")
    }

    fn retire_authored_archers(mission: &mut Level1MissionState) {
        let authored_indices = mission
            .actors
            .iter_mut()
            .filter_map(|actor| {
                (actor.class == 5 && actor.model == 4).then(|| {
                    actor.active = false;
                    actor.visible = false;
                    actor.life = -1;
                    actor.authored_index
                })
            })
            .collect::<Vec<_>>();
        for authored_index in authored_indices {
            mission.mark_allocation_pending_delete(authored_index);
        }
    }

    fn sound_41_count(mission: &Level1MissionState) -> usize {
        mission
            .events()
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::MissionSound { sound_id: 41, .. }))
            .count()
    }

    fn install_imported_model_four(
        mission: &mut Level1MissionState,
        switch_slot: u16,
        action: u8,
    ) -> u16 {
        let source_slot = (1..ENTITY_POOL_SIZE)
            .map(|slot| u16::try_from(slot).expect("source slot fits u16"))
            .find(|slot| {
                mission.arena.pool.occupant(*slot) == Some(SourceOccupant::ImportedLive)
                    && *slot != switch_slot
            })
            .expect("reset-imported source authority");
        let record = &mut mission.arena.slots[usize::from(source_slot)];
        record.active = true;
        record.class = 5;
        record.model = 4;
        record.action = action;
        record.control_flags &= !SOURCE_DISABLED_FLAG;
        assert_eq!(
            (
                mission.arena.pool.occupant(source_slot),
                record.active,
                record.class,
                record.model,
                record.action,
                record.control_flags & SOURCE_DISABLED_FLAG,
            ),
            (Some(SourceOccupant::ImportedLive), true, 5, 4, action, 0,),
            "active reset authority for action {action}"
        );
        source_slot
    }

    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();

    // The canonical matrix keeps this test symbol fixed, but its old
    // timer-only assertion is replaced here. All four lower-slot authored
    // class-5/model-4 rows freeze row 109 at zero indefinitely.
    let mut authored = template.session(10_000, 2_000);
    authored.activate_group(3);
    let authored_switch = switch_index(&authored);
    let authored_speed = speed_index(&authored);
    let authored_switch_slot = authored.authored_allocations[authored_switch].source_entity_index;
    assert_eq!(
        (
            authored.authored_allocations[authored_switch].kind,
            authored.authored_allocations[authored_switch].subtype,
            authored.authored_allocations[authored_switch].activation_group,
            authored.authored_allocations[authored_switch].stage_tag,
            authored.authored_allocations[authored_switch].state,
            authored.authored_allocations[authored_switch].consumed,
        ),
        (11, 17, 3, 11, AuthoredAllocationState::Active, true)
    );
    assert_eq!(
        (
            authored.authored_allocations[authored_speed].kind,
            authored.authored_allocations[authored_speed].subtype,
            authored.authored_allocations[authored_speed].activation_group,
            authored.authored_allocations[authored_speed].state,
            authored.authored_allocations[authored_speed].consumed,
        ),
        (15, 3, 11, AuthoredAllocationState::Dormant, false)
    );
    assert!(
        authored
            .actors()
            .iter()
            .filter(|actor| actor.class == 5 && actor.model == 4 && actor.active)
            .all(|actor| actor.source_entity_index < authored_switch_slot),
        "the four authored Archers occupy lower source slots than row 109"
    );
    for _ in 0..17 {
        authored.begin_source_turn();
        assert!(authored.archers_present_at_turn_start);
        authored.step_switch_slot(&FlightState::default(), authored_switch_slot);
        assert_eq!(
            authored.authored_allocations[authored_switch].state_timer, 0,
            "a live authored model-4 Archer freezes the empty-list countdown"
        );
        assert_eq!(sound_41_count(&authored), 0);
    }
    assert!(
        authored
            .stage_group_broadcasts
            .iter()
            .all(|group| *group != 11),
        "G11 must not release while any authored Archer is live"
    );

    // Reset/imported authorities carry no mutable life field in the
    // lossless reset schema, so an active ImportedLive row supplies the
    // source's non-negative-life case. Each source-excluded action is
    // independently absent from the production turn-start model-4 census.
    for excluded_action in [180, 232, 234] {
        let mut excluded = template.session(10_000, 2_000);
        excluded.activate_group(3);
        retire_authored_archers(&mut excluded);
        let excluded_switch = switch_index(&excluded);
        let excluded_switch_slot =
            excluded.authored_allocations[excluded_switch].source_entity_index;
        install_imported_model_four(&mut excluded, excluded_switch_slot, excluded_action);
        excluded.authored_allocations[excluded_switch].state_timer = 1;

        excluded.begin_source_turn();
        assert!(
            !excluded.archers_present_at_turn_start,
            "imported action {excluded_action} must be excluded from the rebuilt model-4 list"
        );
        excluded.step_switch_slot(&FlightState::default(), excluded_switch_slot);
        assert_eq!(
            excluded.authored_allocations[excluded_switch].state_timer, 1,
            "excluded action {excluded_action} reaches the terminal release sample"
        );
        assert_eq!(sound_41_count(&excluded), 1);
        assert_eq!(excluded.stage_group_broadcasts.last(), Some(&11));
    }

    // An otherwise identical normal-action imported authority participates
    // in that same rebuilt list and freezes the terminal sample.
    let mut imported = template.session(10_000, 2_000);
    imported.activate_group(3);
    retire_authored_archers(&mut imported);
    let imported_switch = switch_index(&imported);
    let imported_switch_slot = imported.authored_allocations[imported_switch].source_entity_index;
    install_imported_model_four(&mut imported, imported_switch_slot, 33);
    imported.authored_allocations[imported_switch].state_timer = 1;
    imported.begin_source_turn();
    assert!(
        imported.archers_present_at_turn_start,
        "normal action 33 must enter the rebuilt model-4 list"
    );
    imported.step_switch_slot(&FlightState::default(), imported_switch_slot);
    assert_eq!(
        imported.authored_allocations[imported_switch].state_timer,
        1
    );
    assert_eq!(sound_41_count(&imported), 0);
    assert!(
        imported
            .stage_group_broadcasts
            .iter()
            .all(|group| *group != 11)
    );

    // PLAN-14 house-spawned residents are model-list authorities too.
    // The resident is allocated above row 109, proving that a higher slot
    // still blocks the turn-start census sampled by the lower switch.
    let mut dynamic = template.session(10_000, 2_000);
    dynamic.activate_group(3);
    retire_authored_archers(&mut dynamic);
    let dynamic_switch = switch_index(&dynamic);
    let dynamic_switch_slot = dynamic.authored_allocations[dynamic_switch].source_entity_index;
    let dynamic_archer_slot = dynamic
        .spawn_house_resident(
            Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            },
            4,
            33,
            0,
        )
        .unwrap()
        .expect("house-spawned Archer");
    assert!(dynamic_switch_slot < dynamic_archer_slot);
    dynamic.authored_allocations[dynamic_switch].state_timer = 1;
    dynamic.begin_source_turn();
    assert!(dynamic.archers_present_at_turn_start);
    dynamic.observed_resident_behavior_mask = 0x01;
    assert_eq!(dynamic.remaining_resident_behavior_mask(), 0x0e);

    // The final Archer qualified when UpdateEntities rebuilt the list.
    // Killing it before the lower row-109 switch dispatch cannot recensus
    // that frozen list: the terminal sample remains blocked this turn.
    {
        let resident = dynamic.dynamic_residents[usize::from(dynamic_archer_slot)]
            .as_mut()
            .unwrap();
        resident.life = -1;
        resident.action = 37;
        resident.phase = 0;
    }
    assert!(
        dynamic.dynamic_residents[usize::from(dynamic_archer_slot)]
            .unwrap()
            .active
    );
    assert!(matches!(
        dynamic.arena.pool.occupant(dynamic_archer_slot),
        Some(SourceOccupant::Resident { .. })
    ));
    dynamic.step_switch_slot(&FlightState::default(), dynamic_switch_slot);
    assert_eq!(dynamic.authored_allocations[dynamic_switch].state_timer, 1);
    assert_eq!(sound_41_count(&dynamic), 0);
    assert!(
        dynamic
            .stage_group_broadcasts
            .iter()
            .all(|group| *group != 11)
    );
    assert_eq!(
        dynamic.remaining_resident_behavior_mask(),
        0x0e,
        "PLAN-10 must preserve the Builder, Villager, and Trader bits"
    );

    // Only the next source turn rebuilds an empty model-4 list. The lower
    // switch then releases at its exact terminal boundary, before the
    // still-occupied higher action-37 resident slot dispatches.
    dynamic.begin_source_turn();
    assert!(!dynamic.archers_present_at_turn_start);
    assert!(
        dynamic.dynamic_residents[usize::from(dynamic_archer_slot)]
            .unwrap()
            .active
    );
    assert!(matches!(
        dynamic.arena.pool.occupant(dynamic_archer_slot),
        Some(SourceOccupant::Resident { .. })
    ));
    dynamic.step_switch_slot(&FlightState::default(), dynamic_switch_slot);
    assert_eq!(sound_41_count(&dynamic), 1);
    assert_eq!(dynamic.stage_group_broadcasts.last(), Some(&11));
    assert_eq!(dynamic.remaining_resident_behavior_mask(), 0x0e);
    assert!(
        dynamic.dynamic_residents[usize::from(dynamic_archer_slot)]
            .unwrap()
            .active,
        "the lower switch releases before the higher final-Archer slot dispatches"
    );
    dynamic.dispatch_source_slot(
        &FlatWorld,
        &FlightState::default(),
        dynamic_archer_slot,
        false,
        false,
        None,
    );
    assert!(
        !dynamic.dynamic_residents[usize::from(dynamic_archer_slot)]
            .unwrap()
            .active
    );
    assert_eq!(dynamic.remaining_resident_behavior_mask(), 0x0e);
    dynamic.begin_source_turn();
    assert!(dynamic.dynamic_residents[usize::from(dynamic_archer_slot)].is_none());
    assert_eq!(dynamic.remaining_resident_behavior_mask(), 0x0e);

    // With the complete model-4 list empty, the exact sample sequence is
    // 0 -> 16, fifteen decrements to 1, then release on sample 17.
    let mut countdown = template.session(10_000, 2_000);
    countdown.activate_group(3);
    retire_authored_archers(&mut countdown);
    countdown.begin_source_turn();
    let countdown_switch = switch_index(&countdown);
    let countdown_speed = speed_index(&countdown);
    let countdown_switch_slot =
        countdown.authored_allocations[countdown_switch].source_entity_index;
    assert!(!countdown.archers_present_at_turn_start);
    for empty_sample in 1_i16..=16 {
        countdown.begin_source_turn();
        countdown.step_switch_slot(&FlightState::default(), countdown_switch_slot);
        assert_eq!(
            countdown.authored_allocations[countdown_switch].state_timer,
            17 - empty_sample,
            "empty model-4 sample {empty_sample}"
        );
        assert_eq!(sound_41_count(&countdown), 0);
        assert!(
            countdown
                .stage_group_broadcasts
                .iter()
                .all(|group| *group != 11)
        );
        assert_eq!(
            countdown.authored_allocations[countdown_speed].state,
            AuthoredAllocationState::Dormant
        );
    }
    assert_eq!(
        countdown.authored_allocations[countdown_switch].state_timer, 1,
        "one tick before release"
    );

    countdown.begin_source_turn();
    countdown.authored_allocations[countdown_switch].phase = u8::MAX;
    countdown.arena.slots[usize::from(countdown_switch_slot)].phase = u8::MAX;
    let release_rng = countdown.global_rng();
    let rebuilds_before_release = countdown.source_pool_rebuild_count;
    countdown.step_switch_slot(&FlightState::default(), countdown_switch_slot);
    assert_eq!(EXIT_SWITCH_SOUND, 41);
    assert!(matches!(
        countdown.events(),
        [Level1MissionEvent::MissionSound {
            sound_id: 41,
            source_entity_index,
            position,
            random_state,
            ..
        }] if *source_entity_index == countdown_switch_slot
            && *position == countdown.authored_allocations[countdown_switch].position
            && *random_state == release_rng
    ));
    assert_eq!(sound_41_count(&countdown), 1);
    assert_eq!(countdown.stage_group_broadcasts, [3, 11]);
    assert_eq!(
        countdown.source_pool_rebuild_count,
        rebuilds_before_release.wrapping_add(1)
    );
    assert_eq!(
        countdown.authored_allocations[countdown_switch].state_timer, 1,
        "the release branch consumes without decrementing the terminal sample"
    );
    assert_eq!(
        (
            countdown.authored_allocations[countdown_switch].phase,
            countdown.arena.slots[usize::from(countdown_switch_slot)].phase,
        ),
        (0, 0),
        "switch and source-slot phases wrap together after release"
    );
    assert_eq!(
        countdown.authored_allocations[countdown_switch].state,
        AuthoredAllocationState::PendingDelete
    );
    assert_eq!(
        countdown.arena.pool.occupant(countdown_switch_slot),
        Some(SourceOccupant::Authored(109)),
        "sound and nested G11 allocation precede switch unlink/reclaim"
    );
    let speed = countdown.authored_allocations[countdown_speed];
    assert!(speed.consumed);
    assert_eq!(speed.state, AuthoredAllocationState::Active);
    assert_ne!(speed.source_entity_index, 0);
    assert_ne!(speed.source_entity_index, countdown_switch_slot);

    countdown.step_switch_slot(&FlightState::default(), countdown_switch_slot);
    assert_eq!(
        sound_41_count(&countdown),
        1,
        "a pending-delete switch cannot duplicate sound or release"
    );
    assert_eq!(
        countdown
            .stage_group_broadcasts
            .iter()
            .filter(|group| **group == 11)
            .count(),
        1
    );
    countdown.begin_source_turn();
    assert_eq!(countdown.arena.pool.occupant(countdown_switch_slot), None);
    assert_eq!(
        (
            countdown.authored_allocations[countdown_switch].source_entity_index,
            countdown.authored_allocations[countdown_switch].state,
            countdown.authored_allocations[countdown_switch].consumed,
        ),
        (0, AuthoredAllocationState::Released, true)
    );
}

#[test]
fn four_archers_plus_three_goats_fail_but_four_goats_pass() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.castle_exists = true;
    mission.castle_level = 1;
    mission.castle_mana_capacity = CASTLE_STAGE_ONE_MANA_CAPACITY;
    mission.castle_mana = 4 * (ARCHER_LIFE / 2) + 3 * 300;
    assert_eq!(mission.castle_mana, 2_900);
    assert_eq!(mission.secured_mana_percent(), 14);
    mission.castle_mana += 300;
    assert_eq!(mission.castle_mana, 3_200);
    assert_eq!(mission.secured_mana_percent(), 16);
}
