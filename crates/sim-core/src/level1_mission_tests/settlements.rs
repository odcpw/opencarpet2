#[test]
fn house_resident_constructors_own_exact_source_slots_and_hit_actions() {
    let mut terrain_to_house = qualified_house_state();
    terrain_to_house.action = crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION;
    terrain_to_house.life = 1;
    terrain_to_house.owner_entity_index = 152;
    terrain_to_house.control_flags |= 1;
    assert!(terrain_to_house.dispatch_build_entry(&FlatWorld));
    assert_eq!(terrain_to_house.action, crate::house::HOUSE_LIVE_ACTION);
    assert_eq!(
        terrain_to_house.life,
        i32::from(terrain_to_house.parameter.life_mana_scalar) * 1_000
    );
    assert_eq!(
        terrain_to_house.control_flags & 1,
        0,
        "owned action 51 clears the neutral-house bit"
    );

    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[503, 502, 501, 500]).unwrap();
    let position = Position {
        x: 12_345,
        y: 23_456,
        z: 640,
    };
    let baseline_hash = mission.source_arena_hash_v1();
    for (slot, model, action, kind, speeds, reset_counter) in [
        (500, 4, 33, DynamicResidentKind::Archer, (30, 30, 0), 0),
        (501, 12, 97, DynamicResidentKind::Builder, (54, 24, 24), 2),
        (502, 13, 105, DynamicResidentKind::Villager, (54, 18, 18), 2),
        (503, 14, 113, DynamicResidentKind::Trader, (54, 18, 18), 2),
    ] {
        assert_eq!(
            mission
                .spawn_house_resident(position, model, action, 152)
                .unwrap(),
            Some(slot)
        );
        let resident = mission.dynamic_residents[usize::from(slot)].unwrap();
        assert_eq!(resident.kind, kind);
        assert_eq!(resident.position, position);
        assert_eq!(
            (
                resident.minimum_speed,
                resident.actual_speed,
                resident.maximum_speed
            ),
            speeds
        );
        assert_eq!(resident.reset_counter, reset_counter);
        let constructor_seed = next_rng16(slot.wrapping_add(mission.global_rng as u16));
        assert_eq!(
            resident.yaw,
            i16::try_from(constructor_seed & 0x07ff).unwrap() - 1
        );
        assert_eq!(resident.desired_heading, resident.yaw);
        assert_eq!(resident.life, 1_000);
        assert_eq!(resident.pending_damage, 1);
        assert_eq!(resident.pending_attacker, 152);
        assert_eq!(
            mission.arena.pool.occupant(slot),
            Some(SourceOccupant::Resident {
                source_entity_index: slot,
                model,
                action,
            })
        );
    }
    assert_ne!(mission.source_arena_hash_v1(), baseline_hash);

    let player = FlightState {
        entity_index: 152,
        ..FlightState::default()
    };
    let resident_dispositions = mission
        .source_sprite_dispositions(&player)
        .expect("all live resident tuples are source-qualified");
    for source_entity_index in [500_u16, 502] {
        assert!(
            resident_dispositions.iter().any(|disposition| matches!(
                disposition,
                SourceSpriteDisposition::Legacy {
                    source_entity_index: index,
                    family: crate::source_sprite_tmap::SourceSpriteLegacyFamily::Resident,
                } if *index == source_entity_index
            )),
            "dynamic Archer/Villager slot {source_entity_index} must enter the qualified resident renderer"
        );
    }
    for source_entity_index in [501_u16, 503] {
        assert!(
            resident_dispositions.iter().any(|disposition| matches!(
                disposition,
                SourceSpriteDisposition::Render(submission)
                    if submission.source_entity_index == source_entity_index
            )),
            "dynamic Builder/Trader slot {source_entity_index} must retain its concrete compositor submission"
        );
    }
    mission.arena.slots[502].control_flags = 1;
    assert!(
        mission
            .source_sprite_dispositions(&player)
            .expect("resident no-draw state remains a typed disposition")
            .iter()
            .any(|disposition| matches!(
                disposition,
                SourceSpriteDisposition::Excluded {
                    source_entity_index: 502,
                    reason:
                        crate::source_sprite_tmap::SourceSpriteExclusionReason::SourceNoDrawFlags,
                }
            )),
        "resident source flags must reach the typed draw exclusion before the legacy renderer"
    );
    mission.arena.slots[502].control_flags = 0;
    mission.dynamic_residents[502].as_mut().unwrap().visible = false;
    assert!(
        mission
            .source_sprite_dispositions(&player)
            .expect("linked hidden Villager remains source-qualified")
            .iter()
            .any(|disposition| matches!(
                disposition,
                SourceSpriteDisposition::Legacy {
                    source_entity_index: 502,
                    family: crate::source_sprite_tmap::SourceSpriteLegacyFamily::Resident,
                }
            )),
        "a map-linked Villager must keep a typed non-drawing legacy route before becoming visible"
    );
    mission.dynamic_residents[502].as_mut().unwrap().visible = true;

    let ordered_requests = [
        HouseResidentRequest {
            position,
            model: 4,
            action: 33,
            attacker_entity_index: 152,
        },
        HouseResidentRequest {
            position,
            model: 12,
            action: 97,
            attacker_entity_index: 152,
        },
        HouseResidentRequest {
            position,
            model: 13,
            action: 105,
            attacker_entity_index: 152,
        },
        HouseResidentRequest {
            position,
            model: 14,
            action: 113,
            attacker_entity_index: 152,
        },
    ];
    let mut ordered = template.session(10_000, 1_000);
    ordered.arena.pool = Level1SourcePool::from_free_stack(&[603, 602, 601, 600]).unwrap();
    assert_eq!(
        ordered
            .spawn_house_residents_atomic(&ordered_requests)
            .unwrap(),
        Some(vec![600, 601, 602, 603])
    );
    assert_eq!(
        ordered
            .dynamic_residents()
            .map(|resident| (
                resident.source_entity_index,
                resident.model,
                resident.action
            ))
            .collect::<Vec<_>>(),
        [(600, 4, 33), (601, 12, 97), (602, 13, 105), (603, 14, 113),]
    );

    let mut exhausted = template.session(10_000, 1_000);
    exhausted.arena.pool = Level1SourcePool::from_free_stack(&[700]).unwrap();
    let before_exhaustion = exhausted.clone();
    assert_eq!(
        exhausted
            .spawn_house_residents_atomic(&ordered_requests[..2])
            .unwrap(),
        None
    );
    assert_eq!(
        exhausted, before_exhaustion,
        "partial resident allocation must not leak arena, RNG, phase, or event state"
    );

    let mut demolition = template.session(10_000, 1_000);
    demolition.arena.pool.occupants[11] = Some(SourceOccupant::ImportedLive);
    demolition.arena.slots[11].active = true;
    demolition.arena.slots[11].index = 11;
    let order = demolition
        .commit_imported_house_demolition(11, 3, &ordered_requests[..1])
        .unwrap()
        .expect("resident and xtype transaction");
    assert!(matches!(
        order.as_slice(),
        [
            HouseDemolitionCommitEvent::ResidentCreated {
                model: 4,
                action: 33,
                ..
            },
            HouseDemolitionCommitEvent::XtypeActivated(3),
            HouseDemolitionCommitEvent::MapChainUnlinked(11),
            HouseDemolitionCommitEvent::BuildingDisabled(11),
        ]
    ));
    assert!(!demolition.arena.slots[11].active);
    assert_eq!(
        demolition.arena.pool.occupant(11),
        Some(SourceOccupant::ImportedLive),
        "disable precedes the next ascending reclamation pass"
    );

    for slot in 500_u16..=503 {
        assert_eq!(
            mission.source_entity_position(slot, &player),
            Some(position),
            "house residents remain typed damage-mailbox attackers"
        );
    }
    mission.dynamic_residents[500].as_mut().unwrap().active = false;
    assert_eq!(
        mission.source_entity_position(500, &player),
        Some(position),
        "same-turn deactivation cannot erase a pending attacker's recoil origin"
    );
    mission.dynamic_residents[500].as_mut().unwrap().active = true;

    let authored_slot = 300_u16;
    let actor = mission
        .actors
        .first_mut()
        .expect("qualified authored actor");
    actor.source_entity_index = authored_slot;
    actor.active = true;
    mission.arena.pool.replace_occupant(
        authored_slot,
        SourceOccupant::Authored(actor.authored_index),
    );
    mission.arena.slots[usize::from(authored_slot)].active = true;
    let imported = SourceEntityView {
        source_entity_index: 100,
        source_id: 100,
        authority: SourceEntityAuthority::LiveHouse,
        active: true,
        visible: true,
        class: HOUSE_CLASS,
        model: HOUSE_MODEL,
        action: crate::house::HOUSE_LIVE_ACTION,
        phase: 7,
        entity_rng: 99,
        control_flags: 8,
        position: Position {
            x: 1_024,
            y: 2_048,
            z: 64,
        },
        max_life: 1_000,
        life: 900,
        pending_damage: 0,
        pending_attacker: 0,
        owner_entity_index: 152,
        current_attacker: 0,
        target_entity_index: 0,
        linked_entity_index: 0,
        actual_speed: 0,
        maximum_speed: 0,
        collision_half_width: 256,
        collision_half_depth: 256,
        collision_vertical_offset: 0,
        collision_half_height: 256,
        villager_entry_eligible: true,
        builder_placement_latch: 0,
    };
    let before_views = mission.clone();
    let before_view_hash = mission.source_arena_hash_v1();
    let mut source_views = mission.source_entity_views(&player, &[imported]);
    assert!(
        source_views
            .windows(2)
            .all(|pair| { pair[0].source_entity_index < pair[1].source_entity_index })
    );
    assert!(source_views.iter().any(|view| *view == imported));
    assert!(source_views.iter().any(|view| {
        view.source_entity_index == authored_slot
            && view.authority == SourceEntityAuthority::AuthoredActor
    }));
    assert!(source_views.iter().any(|view| {
        view.source_entity_index == 500 && view.authority == SourceEntityAuthority::DynamicResident
    }));
    assert!(source_views.iter().any(|view| {
        view.source_entity_index == player.entity_index
            && view.authority == SourceEntityAuthority::Player
    }));
    source_views[0].life = source_views[0].life.wrapping_add(1);
    assert_eq!(mission, before_views, "derived views are never stored");
    assert_eq!(
        mission.source_arena_hash_v1(),
        before_view_hash,
        "derived views are never directly hashed"
    );

    let archer_constructor_rng = mission.dynamic_residents[500].unwrap().entity_rng;
    dispatch_isolated_source_turn(&mut mission, &player);
    for (slot, expected_action) in [
        (500_u16, 34),
        (501_u16, 102),
        (502_u16, 110),
        (503_u16, 118),
    ] {
        let resident = mission.dynamic_residents[usize::from(slot)].unwrap();
        assert_eq!(resident.life, 999);
        assert_eq!(resident.action, expected_action);
        assert_eq!(
            resident.pending_damage, 1,
            "all four resident mailboxes retain the damage dword after clearing only the attacker word"
        );
        assert_eq!(resident.pending_attacker, 0);
        assert_eq!(resident.current_attacker, 152);
        assert_eq!(
            mission.arena.slots[usize::from(slot)].action,
            expected_action
        );
    }
    let archer = mission.dynamic_residents[500].unwrap();
    let archer_hit_rng = next_rng16(archer_constructor_rng);
    assert_eq!(archer.reset_counter, 0);
    assert_eq!(archer.actual_speed, 0);
    assert_eq!(archer.entity_rng, archer_hit_rng);
    if archer_hit_rng % 20 <= 10 {
        assert_eq!(
            (
                archer.render_parameter_index,
                archer.base_tmap,
                archer.logical_height,
            ),
            (
                ARCHER_ATTACK_RENDER_INDEX_B,
                ARCHER_ATTACK_BASE_TMAP_B,
                ARCHER_ATTACK_LOGICAL_HEIGHT_B,
            )
        );
    } else {
        assert_eq!(
            (
                archer.render_parameter_index,
                archer.base_tmap,
                archer.logical_height,
            ),
            (
                ARCHER_ATTACK_RENDER_INDEX_A,
                ARCHER_ATTACK_BASE_TMAP_A,
                ARCHER_LOGICAL_HEIGHT,
            )
        );
    }
    assert_eq!(mission.remaining_resident_behavior_mask(), 0);
    mission.observed_resident_behavior_mask = 0x05;
    mission.begin_source_turn_at(player.position);
    let views = mission.source_entity_views(&player, &[]);
    let effects = mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, 501, false, false, None, 0, 0,
    );
    for effect in effects {
        mission.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(
        mission.remaining_resident_behavior_mask(),
        0x08,
        "Builder dispatch clears only bit 0x02 and preserves the independently owned Trader bit"
    );
    let trader_before = mission.dynamic_residents[503].unwrap();
    let views = mission.source_entity_views(&player, &[]);
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, 503, false, false, None, 0, 0,
    );
    assert_eq!(
        mission.remaining_resident_behavior_mask(),
        0,
        "production Trader dispatch closes the final resident gap bit 0x08"
    );
    assert_eq!(
        mission.dynamic_residents[503].unwrap().phase,
        trader_before.phase.wrapping_add(1)
    );

    let trader_position = Position {
        x: 10 << 8,
        y: 12 << 8,
        z: 0,
    };
    let trader_case = |slot: u16, action: u8| {
        let mut case = template.session(10_000, 1_000);
        case.arena.pool = Level1SourcePool::from_free_stack(&[slot]).unwrap();
        let trader_slot = case
            .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
            .unwrap()
            .unwrap();
        assert_eq!(trader_slot, slot);
        {
            let trader = case.dynamic_residents[usize::from(trader_slot)]
                .as_mut()
                .unwrap();
            trader.action = action;
            trader.phase = 1;
            trader.reset_counter = 0;
            trader.pending_damage = 0;
            trader.pending_attacker = 0;
            trader.actual_speed = trader.maximum_speed;
        }
        case.arena.slots[usize::from(trader_slot)].action = action;
        case.arena.slots[usize::from(trader_slot)].phase = 1;
        case.observed_resident_behavior_mask = 0x07;
        (case, trader_slot)
    };

    // All eight table rows execute through the production resident
    // dispatcher. The three aliases prove same-call fallthrough by
    // moving through action 113 before their phase advances.
    for (offset, action, expected_action) in [
        (0_u16, TRADER_INITIAL_ACTION, TRADER_FREE_ACTION),
        (1, TRADER_FREE_ACTION, TRADER_FREE_ACTION),
        (2, TRADER_FREE_ALIAS_ACTION_A, TRADER_FREE_ACTION),
        (3, TRADER_FREE_ALIAS_ACTION_B, TRADER_FREE_ACTION),
        (4, TRADER_PRE_KILL_ACTION, TRADER_KILL_ACTION),
        (5, TRADER_KILL_ACTION, TRADER_KILL_ACTION),
        (6, TRADER_HIT_ACTION, TRADER_FREE_ACTION),
        (7, TRADER_STAGED_ACTION, TRADER_STAGED_ACTION),
    ] {
        let (mut case, trader_slot) = trader_case(520 + offset, action);
        if action == TRADER_HIT_ACTION {
            case.dynamic_residents[usize::from(trader_slot)]
                .as_mut()
                .unwrap()
                .target_entity_index = 999;
        }
        let before = case.dynamic_residents[usize::from(trader_slot)].unwrap();
        case.begin_source_turn_at(player.position);
        let views = case.source_entity_views(&player, &[]);
        let effects = case.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            trader_slot,
            false,
            false,
            None,
            0,
            0,
        );
        for effect in effects {
            case.apply_local_source_effect(effect).unwrap();
        }
        let trader = case.dynamic_residents[usize::from(trader_slot)].unwrap();
        assert_eq!(
            (trader.action, trader.phase),
            (expected_action, before.phase.wrapping_add(1)),
            "Trader action {action} dispatch"
        );
        if matches!(
            action,
            TRADER_INITIAL_ACTION
                | TRADER_FREE_ACTION
                | TRADER_FREE_ALIAS_ACTION_A
                | TRADER_FREE_ALIAS_ACTION_B
        ) {
            assert_ne!(
                trader.position, before.position,
                "action {action} executes the action-113 mover in the same call"
            );
        }
        assert_eq!(
            trader.actual_speed,
            if trader.action == TRADER_HIT_ACTION {
                trader.minimum_speed
            } else {
                trader.maximum_speed
            }
        );
        assert_eq!(case.remaining_resident_behavior_mask(), 0);
    }

    // Action 113 consumes the attacker word but preserves the damage
    // dword, and linked life is consulted after the direct mailbox.
    let mut mailbox = template.session(10_000, 1_000);
    mailbox.arena.pool = Level1SourcePool::from_free_stack(&[541, 540]).unwrap();
    let mailbox_slot = mailbox
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    let linked_slot = mailbox
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    assert_eq!((mailbox_slot, linked_slot), (540, 541));
    {
        let trader = mailbox.dynamic_residents[usize::from(mailbox_slot)]
            .as_mut()
            .unwrap();
        trader.phase = 1;
        trader.reset_counter = 0;
        trader.pending_damage = 10;
        trader.pending_attacker = 151;
        trader.life = 1_000;
        trader.linked_entity_index = linked_slot;
        let linked = mailbox.dynamic_residents[usize::from(linked_slot)]
            .as_mut()
            .unwrap();
        linked.life = 900;
        linked.current_attacker = player.entity_index;
    }
    mailbox.begin_source_turn_at(player.position);
    let views = mailbox.source_entity_views(&player, &[]);
    mailbox.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        mailbox_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let trader = mailbox.dynamic_residents[usize::from(mailbox_slot)].unwrap();
    assert_eq!(
        (
            trader.life,
            trader.pending_damage,
            trader.pending_attacker,
            trader.current_attacker,
            trader.target_entity_index,
            trader.action,
            trader.actual_speed,
        ),
        (
            900,
            10,
            0,
            player.entity_index,
            player.entity_index,
            TRADER_HIT_ACTION,
            trader.minimum_speed,
        ),
        "linked life/current-attacker overwrite follows direct mailbox consumption"
    );
    assert_eq!(mailbox.player_archer_target_ticks(), 200);

    // The entity-local two-draw LCG runs after movement and before the
    // strict source-ordered house scan. Exactly-threshold and nearer rows
    // are rejected; an equal qualifying tie retains the first source row.
    let (mut search, search_slot) = trader_case(550, TRADER_FREE_ACTION);
    {
        let trader = search.dynamic_residents[usize::from(search_slot)]
            .as_mut()
            .unwrap();
        trader.position = Position::default();
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.entity_rng = u16::MAX;
        trader.desired_heading = 7;
    }
    search.arena.slots[usize::from(search_slot)].phase = TRADER_DECISION_CADENCE;
    let house_view = |source_entity_index: u16, x: u16, eligible: bool| {
        let mut house = imported;
        house.source_entity_index = source_entity_index;
        house.source_id = source_entity_index;
        house.position = Position { x, y: 0, z: 0 };
        house.villager_entry_eligible = eligible;
        house
    };
    assert_eq!(
        squared_wrapping_xy_distance(
            Position::default(),
            Position {
                x: 15_360,
                y: 0,
                z: 0,
            }
        ),
        TRADER_HOUSE_SEARCH_MIN_DISTANCE_SQUARED
    );
    assert!(
        squared_wrapping_xy_distance(
            Position::default(),
            Position {
                x: 15_359,
                y: 0,
                z: 0,
            }
        ) < TRADER_HOUSE_SEARCH_MIN_DISTANCE_SQUARED
    );
    assert!(
        squared_wrapping_xy_distance(
            Position::default(),
            Position {
                x: 15_361,
                y: 0,
                z: 0,
            }
        ) > TRADER_HOUSE_SEARCH_MIN_DISTANCE_SQUARED
    );
    let mut views = vec![
        house_view(90, 15_361, false),
        house_view(100, 15_361, true),
        house_view(101, 15_361, true),
        house_view(102, 15_360, true),
        house_view(103, 15_359, true),
        house_view(104, 16_000, true),
        resident_source_view(&search, &player, search_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    let first_draw = next_rng16(u16::MAX);
    let second_draw = next_rng16(first_draw);
    let sign = if first_draw % 157 < 79 { -1 } else { 1 };
    let delta = i16::try_from((second_draw & 0x00ff) + 85).unwrap();
    let expected_heading = 7_i16.wrapping_add(sign * delta) & 0x07ff;
    search.begin_source_turn_at(player.position);
    search.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        search_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let trader = search.dynamic_residents[usize::from(search_slot)].unwrap();
    assert_eq!(
        (
            trader.entity_rng,
            trader.desired_heading,
            trader.target_entity_index,
            trader.actual_speed,
        ),
        (
            second_draw,
            expected_heading,
            100,
            trader.maximum_speed.wrapping_add(12),
        )
    );

    // Target validation and the literal strict 3-D 0x800 comparison are
    // separate from search eligibility. Above the boundary the target is
    // faced and retained; at the boundary admission is requested.
    let (mut approach, approach_slot) = trader_case(560, TRADER_FREE_ACTION);
    {
        let trader = approach.dynamic_residents[usize::from(approach_slot)]
            .as_mut()
            .unwrap();
        trader.position = Position::default();
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.target_entity_index = 100;
    }
    approach.arena.slots[usize::from(approach_slot)].phase = TRADER_DECISION_CADENCE;
    let mut above = house_view(100, 0, true);
    above.position.z = 2_049;
    let mut views = vec![
        above,
        resident_source_view(&approach, &player, approach_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    approach.begin_source_turn_at(player.position);
    let effects = approach.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        approach_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::SyncResidentProjection { .. }]
    ));
    let trader = approach.dynamic_residents[usize::from(approach_slot)].unwrap();
    assert_eq!(
        (trader.action, trader.target_entity_index),
        (TRADER_FREE_ACTION, 100)
    );
    assert_eq!(
        trader.desired_heading,
        i16::try_from(heading_for_positions(Position::default(), above.position)).unwrap()
    );

    let (mut boundary, boundary_slot) = trader_case(561, TRADER_FREE_ACTION);
    {
        let trader = boundary.dynamic_residents[usize::from(boundary_slot)]
            .as_mut()
            .unwrap();
        trader.position = Position::default();
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.target_entity_index = 100;
    }
    boundary.arena.slots[usize::from(boundary_slot)].phase = TRADER_DECISION_CADENCE;
    let mut exact = house_view(100, 0, true);
    exact.position.z = i16::try_from(TRADER_HOUSE_APPROACH_RANGE).unwrap();
    let mut views = vec![
        exact,
        resident_source_view(&boundary, &player, boundary_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    boundary.begin_source_turn_at(player.position);
    let effects = boundary.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        boundary_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [
            SettlementEffect::SyncResidentProjection { .. },
            SettlementEffect::TryEnterVillager {
                resident_source_entity_index,
                house_source_entity_index: 100,
            },
        ] if *resident_source_entity_index == boundary_slot
    ));
    assert_eq!(
        (
            boundary.dynamic_residents[usize::from(boundary_slot)]
                .unwrap()
                .action,
            boundary.dynamic_residents[usize::from(boundary_slot)]
                .unwrap()
                .reset_counter,
        ),
        (TRADER_PRE_KILL_ACTION, 1)
    );

    let (mut invalid, invalid_slot) = trader_case(562, TRADER_FREE_ACTION);
    {
        let trader = invalid.dynamic_residents[usize::from(invalid_slot)]
            .as_mut()
            .unwrap();
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.target_entity_index = 100;
    }
    invalid.arena.slots[usize::from(invalid_slot)].phase = TRADER_DECISION_CADENCE;
    let mut invalid_target = house_view(100, trader_position.x, true);
    invalid_target.class = 3;
    let mut views = vec![
        invalid_target,
        resident_source_view(&invalid, &player, invalid_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    invalid.begin_source_turn_at(player.position);
    invalid.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        invalid_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let trader = invalid.dynamic_residents[usize::from(invalid_slot)].unwrap();
    assert_eq!(
        (
            trader.action,
            trader.target_entity_index,
            trader.actual_speed,
        ),
        (TRADER_FREE_ACTION, 0, trader.maximum_speed)
    );
    let (mut dead_target, dead_target_slot) = trader_case(563, TRADER_FREE_ACTION);
    {
        let trader = dead_target.dynamic_residents[usize::from(dead_target_slot)]
            .as_mut()
            .unwrap();
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.target_entity_index = 100;
    }
    let mut inactive_house = house_view(100, trader_position.x, true);
    inactive_house.active = false;
    let mut views = vec![
        inactive_house,
        resident_source_view(&dead_target, &player, dead_target_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    dead_target.begin_source_turn_at(player.position);
    dead_target.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        dead_target_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let trader = dead_target.dynamic_residents[usize::from(dead_target_slot)].unwrap();
    assert_eq!(
        (trader.action, trader.target_entity_index),
        (TRADER_FREE_ACTION, 0),
        "inactive/dead houses fail target validation without an entry effect"
    );

    // Action 118 keeps its target and existing hit speed strictly below
    // the parameter range, then returns to base+1 and restores maximum
    // speed at the exact boundary.
    for (offset, distance, expected_action) in [
        (0_u16, TRADER_HIT_RELEASE_RANGE - 1, TRADER_HIT_ACTION),
        (1, TRADER_HIT_RELEASE_RANGE, TRADER_FREE_ACTION),
    ] {
        let (mut hit, hit_slot) = trader_case(564 + offset, TRADER_HIT_ACTION);
        {
            let trader = hit.dynamic_residents[usize::from(hit_slot)]
                .as_mut()
                .unwrap();
            trader.position = Position::default();
            trader.phase = TRADER_DECISION_CADENCE;
            trader.actual_speed = 0;
            trader.target_entity_index = player.entity_index;
        }
        let mut target = imported;
        target.source_entity_index = player.entity_index;
        target.source_id = player.entity_index;
        target.authority = SourceEntityAuthority::Player;
        target.class = 3;
        target.model = 0;
        target.position = Position {
            x: u16::try_from(if distance < TRADER_HIT_RELEASE_RANGE {
                TRADER_HIT_RELEASE_RANGE
            } else {
                TRADER_HIT_RELEASE_RANGE - 1
            })
            .unwrap(),
            y: 0,
            z: 0,
        };
        target.life = 1_000;
        target.active = true;
        target.control_flags = 0;
        let mut views = vec![target, resident_source_view(&hit, &player, hit_slot)];
        views.sort_unstable_by_key(|view| view.source_entity_index);
        let turn_start_player = FlightState {
            position: target.position,
            actual_speed: 7,
            ..player
        };
        let current_player = FlightState {
            position: Position {
                x: u16::try_from(distance).unwrap(),
                y: 0,
                z: 0,
            },
            actual_speed: 91,
            ..player
        };
        hit.begin_source_turn_at(turn_start_player.position);
        hit.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &turn_start_player,
            &views,
            0,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(
            hit.arena.targeting.players().collect::<Vec<_>>(),
            vec![player.entity_index],
            "turn-start membership is bound before player flight"
        );
        let inserted_record = SourceSlot {
            index: 900,
            active: true,
            class: 3,
            model: 0,
            action: 0,
            phase: 0,
            entity_rng: 900,
            control_flags: 8,
        };
        hit.arena.pool.occupants[900] = Some(SourceOccupant::ImportedLive);
        hit.arena.pool.disabled[900] = false;
        hit.arena.slots[900] = inserted_record;
        let mut inserted_player = SourceEntityView::imported_record(inserted_record);
        inserted_player.position = Position {
            x: u16::try_from(distance / 2).unwrap(),
            y: 0,
            z: 0,
        };
        inserted_player.life = 1_000;
        inserted_player.max_life = 1_000;
        views.push(inserted_player);
        hit.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &current_player,
            &views,
            hit_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(
            hit.arena.targeting.players().collect::<Vec<_>>(),
            vec![player.entity_index],
            "same-turn insertion cannot change frozen membership or ascending order"
        );
        let live_player = source_view(&hit.targeting_source_views, player.entity_index)
            .expect("bound player row remains addressable");
        assert_eq!(
            (live_player.position, live_player.actual_speed),
            (current_player.position, current_player.actual_speed),
            "the later seeker resolves current FlightState values, not the copied turn-start row"
        );
        let trader = hit.dynamic_residents[usize::from(hit_slot)].unwrap();
        assert_eq!(trader.action, expected_action);
        assert_eq!(
            trader.actual_speed,
            if expected_action == TRADER_HIT_ACTION {
                0
            } else {
                trader.maximum_speed
            }
        );
        assert_eq!(
            trader.target_entity_index,
            if expected_action == TRADER_HIT_ACTION {
                player.entity_index
            } else {
                0
            }
        );
    }

    // A reset-shaped restored Trader and a house-created Trader enter the
    // same production action body and finish byte-for-byte equal.
    let (mut spawned, restored_slot) = trader_case(570, TRADER_INITIAL_ACTION);
    let restored_resident = spawned.dynamic_residents[usize::from(restored_slot)].unwrap();
    let mut restored = template.session(10_000, 1_000);
    restored.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    restored.arena.pool.occupants[usize::from(restored_slot)] = Some(SourceOccupant::Resident {
        source_entity_index: restored_slot,
        model: TRADER_MODEL,
        action: TRADER_FREE_ACTION,
    });
    restored.dynamic_residents[usize::from(restored_slot)] = Some(restored_resident);
    bind_dynamic_source_record(
        &mut restored.arena.slots,
        restored_slot,
        SourceOccupant::Resident {
            source_entity_index: restored_slot,
            model: TRADER_MODEL,
            action: TRADER_FREE_ACTION,
        },
        restored.global_rng,
    );
    restored.arena.slots[usize::from(restored_slot)].phase = restored_resident.phase;
    restored.arena.slots[usize::from(restored_slot)].entity_rng = restored_resident.entity_rng;
    restored.observed_resident_behavior_mask = 0x07;
    for case in [&mut spawned, &mut restored] {
        case.begin_source_turn_at(player.position);
        let views = case.source_entity_views(&player, &[]);
        let effects = case.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            restored_slot,
            false,
            false,
            None,
            0,
            0,
        );
        for effect in effects {
            case.apply_local_source_effect(effect).unwrap();
        }
    }
    assert_eq!(
        restored.dynamic_residents[usize::from(restored_slot)],
        spawned.dynamic_residents[usize::from(restored_slot)]
    );
    assert_eq!(
        restored.arena.slots[usize::from(restored_slot)],
        spawned.arena.slots[usize::from(restored_slot)]
    );

    // Combat death uses 116 -> 117 and phase-gated reclaim, while a
    // terminal/admitted 116 disables immediately without a death burst.
    let mut death = template.session(10_000, 1_000);
    death.arena.pool = Level1SourcePool::from_free_stack(&[572, 571]).unwrap();
    let death_slot = death
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    {
        let trader = death.dynamic_residents[usize::from(death_slot)]
            .as_mut()
            .unwrap();
        trader.reset_counter = 0;
        trader.pending_damage = 1_001;
        trader.pending_attacker = player.entity_index;
        trader.phase = 1;
    }
    death.begin_source_turn_at(player.position);
    let views = death.source_entity_views(&player, &[]);
    death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    let trader = death.dynamic_residents[usize::from(death_slot)].unwrap();
    assert_eq!(
        (
            trader.life,
            trader.pending_damage,
            trader.pending_attacker,
            trader.current_attacker,
            trader.kill_credit_entity,
            trader.action,
        ),
        (
            -1,
            1_001,
            0,
            player.entity_index,
            player.entity_index,
            TRADER_PRE_KILL_ACTION,
        )
    );
    let views = death.source_entity_views(&player, &[]);
    death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    assert_eq!(
        death.dynamic_residents[usize::from(death_slot)]
            .unwrap()
            .action,
        TRADER_KILL_ACTION
    );
    death.dynamic_residents[usize::from(death_slot)]
        .as_mut()
        .unwrap()
        .phase = 0;
    let views = death.source_entity_views(&player, &[]);
    let effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    assert_eq!(death.player_archer_target_ticks(), 200);
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::DisableSourceSlot {
            source_entity_index,
        }] if *source_entity_index == death_slot
    ));
    assert_eq!(death.death_bursts().len(), 1);
    for effect in effects {
        death.apply_local_source_effect(effect).unwrap();
    }
    assert!(!death.resident_projection_is_linked(death_slot));
    assert!(matches!(
        death.arena.pool.occupant(death_slot),
        Some(SourceOccupant::Resident { .. })
    ));
    death.begin_source_turn_at(player.position);
    assert!(death.dynamic_residents[usize::from(death_slot)].is_none());
    assert_eq!(death.arena.pool.occupant(death_slot), None);

    let (mut terminal, terminal_slot) = trader_case(573, TRADER_PRE_KILL_ACTION);
    terminal.dynamic_residents[usize::from(terminal_slot)]
        .as_mut()
        .unwrap()
        .reset_counter = 1;
    terminal.begin_source_turn_at(player.position);
    let views = terminal.source_entity_views(&player, &[]);
    let effects = terminal.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        terminal_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::DisableSourceSlot {
            source_entity_index,
        }] if *source_entity_index == terminal_slot
    ));
    assert!(terminal.death_bursts().is_empty());

    // `PreKillEntity` mutates linked children immediately. A higher slot
    // therefore runs action 117 later in this source turn; an already
    // visited lower slot defers that action body to the next turn.
    let mut linked_order = template.session(10_000, 1_000);
    linked_order.arena.pool = Level1SourcePool::from_free_stack(&[583, 582, 581]).unwrap();
    let lower_slot = linked_order
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    let parent_slot = linked_order
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    let higher_slot = linked_order
        .spawn_house_resident(trader_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    {
        let lower = linked_order.dynamic_residents[usize::from(lower_slot)]
            .as_mut()
            .unwrap();
        lower.phase = 1;
        lower.pending_damage = 0;
        lower.pending_attacker = 0;
        lower.actual_speed = 0;
        let parent = linked_order.dynamic_residents[usize::from(parent_slot)]
            .as_mut()
            .unwrap();
        parent.action = TRADER_PRE_KILL_ACTION;
        parent.reset_counter = 0;
        parent.linked_entity_index = higher_slot;
        parent.phase = 1;
        let higher = linked_order.dynamic_residents[usize::from(higher_slot)]
            .as_mut()
            .unwrap();
        higher.phase = 0;
        higher.linked_entity_index = lower_slot;
        higher.kill_credit_entity = player.entity_index;
    }
    linked_order.begin_source_turn_at(player.position);
    let turn_start = linked_order.source_entity_views(&player, &[]);
    linked_order.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        lower_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let lower_phase = linked_order.dynamic_residents[usize::from(lower_slot)]
        .unwrap()
        .phase;
    linked_order.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        parent_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        (
            linked_order.dynamic_residents[usize::from(higher_slot)]
                .unwrap()
                .action,
            linked_order.dynamic_residents[usize::from(lower_slot)]
                .unwrap()
                .action,
            linked_order.dynamic_residents[usize::from(lower_slot)]
                .unwrap()
                .phase,
            linked_order.dynamic_residents[usize::from(parent_slot)]
                .unwrap()
                .kill_credit_entity,
        ),
        (
            TRADER_KILL_ACTION,
            TRADER_KILL_ACTION,
            lower_phase,
            player.entity_index,
        )
    );
    let effects = linked_order.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        higher_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::DisableSourceSlot { .. }]
    ));
    assert_eq!(
        linked_order.dynamic_residents[usize::from(lower_slot)]
            .unwrap()
            .phase,
        lower_phase,
        "the lower-slot action-117 mutation waits until the next source turn"
    );

    // The production effect sink owns capacity. Success increments the
    // live HouseFamily once, while a full-house rejection atomically
    // restores the Trader to action 113 without a resident counter.
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let production_world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    let mut admission = production_world.session();
    let (house_source_entity_index, house_position) = admission
        .live_world
        .houses()
        .iter()
        .find(|house| house.active && house.occupants < i32::from(house.capacity))
        .map(|house| (house.entity_index, house.position))
        .expect("Level 1 has a live house with resident capacity");
    let admitted_slot = admission
        .mission
        .spawn_house_resident(house_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    {
        let trader = admission.mission.dynamic_residents[usize::from(admitted_slot)]
            .as_mut()
            .unwrap();
        trader.pending_damage = 0;
        trader.pending_attacker = 0;
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.reset_counter = 0;
        trader.target_entity_index = house_source_entity_index;
    }
    admission.mission.arena.slots[usize::from(admitted_slot)].phase = TRADER_DECISION_CADENCE;
    let occupants_before = admission
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == house_source_entity_index)
        .unwrap()
        .occupants;
    admission.mission.begin_source_turn_at(player.position);
    let views = crate::native_world::level1_turn_start_source_views(
        &admission.mission,
        &player,
        &admission.live_world,
    );
    let effects = admission.mission.dispatch_source_slot_with_views_and_look(
        &admission.terrain,
        &player,
        &views,
        admitted_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [
            SettlementEffect::SyncResidentProjection { .. },
            SettlementEffect::TryEnterVillager {
                resident_source_entity_index,
                house_source_entity_index: target,
            },
        ] if *resident_source_entity_index == admitted_slot
            && *target == house_source_entity_index
    ));
    crate::native_world::apply_level1_source_effects(
        &mut admission.mission,
        &mut admission.live_world,
        &effects,
    )
    .unwrap();
    assert_eq!(
        admission
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == house_source_entity_index)
            .unwrap()
            .occupants,
        occupants_before + 1
    );
    assert_eq!(
        (
            admission.mission.dynamic_residents[usize::from(admitted_slot)]
                .unwrap()
                .action,
            admission.mission.dynamic_residents[usize::from(admitted_slot)]
                .unwrap()
                .reset_counter,
        ),
        (TRADER_PRE_KILL_ACTION, 1)
    );
    let views = crate::native_world::level1_turn_start_source_views(
        &admission.mission,
        &player,
        &admission.live_world,
    );
    let effects = admission.mission.dispatch_source_slot_with_views_and_look(
        &admission.terrain,
        &player,
        &views,
        admitted_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::DisableSourceSlot { .. }]
    ));
    crate::native_world::apply_level1_source_effects(
        &mut admission.mission,
        &mut admission.live_world,
        &effects,
    )
    .unwrap();

    while admission
        .live_world
        .try_enter_resident(house_source_entity_index)
        == crate::house::HouseResidentEntry::Entered
    {}
    let full_occupants = admission
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == house_source_entity_index)
        .unwrap()
        .occupants;
    let full_slot = admission
        .mission
        .spawn_house_resident(house_position, TRADER_MODEL, TRADER_FREE_ACTION, 0)
        .unwrap()
        .unwrap();
    {
        let trader = admission.mission.dynamic_residents[usize::from(full_slot)]
            .as_mut()
            .unwrap();
        trader.pending_damage = 0;
        trader.pending_attacker = 0;
        trader.phase = TRADER_DECISION_CADENCE;
        trader.actual_speed = 0;
        trader.reset_counter = 0;
        trader.target_entity_index = house_source_entity_index;
    }
    admission.mission.arena.slots[usize::from(full_slot)].phase = TRADER_DECISION_CADENCE;
    admission.mission.begin_source_turn_at(player.position);
    let views = crate::native_world::level1_turn_start_source_views(
        &admission.mission,
        &player,
        &admission.live_world,
    );
    let effects = admission.mission.dispatch_source_slot_with_views_and_look(
        &admission.terrain,
        &player,
        &views,
        full_slot,
        false,
        false,
        None,
        0,
        0,
    );
    crate::native_world::apply_level1_source_effects(
        &mut admission.mission,
        &mut admission.live_world,
        &effects,
    )
    .unwrap();
    let trader = admission.mission.dynamic_residents[usize::from(full_slot)].unwrap();
    assert_eq!(
        (
            admission
                .live_world
                .houses()
                .iter()
                .find(|house| house.entity_index == house_source_entity_index)
                .unwrap()
                .occupants,
            trader.action,
            trader.reset_counter,
            trader.target_entity_index,
            trader.actual_speed,
            trader.active,
            admission.mission.arena.slots[usize::from(full_slot)].action,
        ),
        (
            full_occupants,
            TRADER_FREE_ACTION,
            0,
            0,
            trader.maximum_speed,
            true,
            TRADER_FREE_ACTION,
        )
    );

    // Every Builder table row reaches the house-created production
    // resident and the shared source-view/effect sink. These cases pin
    // the exact 96..103 boundaries without introducing another Builder
    // authority or another executable test name.
    let builder_position = Position {
        x: 80 << 8,
        y: 80 << 8,
        z: 0,
    };
    let target_position = Position {
        x: 100 << 8,
        y: 100 << 8,
        z: 0,
    };
    let builder_case = |free_stack: &[u16]| {
        let mut case = template.session(10_000, 1_000);
        case.arena.pool = Level1SourcePool::from_free_stack(free_stack).unwrap();
        let slot = case
            .spawn_house_resident(builder_position, BUILDER_MODEL, BUILDER_ROAM_ACTION, 0)
            .unwrap()
            .unwrap();
        {
            let builder = case.dynamic_residents[usize::from(slot)].as_mut().unwrap();
            builder.pending_damage = 0;
            builder.pending_attacker = 0;
            builder.actual_speed = 0;
            builder.phase = 1;
        }
        case.arena.slots[usize::from(slot)].phase = 1;
        (case, slot)
    };
    let target_view = |entity_index: u16, position: Position| {
        let mut view = imported;
        view.source_entity_index = entity_index;
        view.source_id = entity_index;
        view.authority = SourceEntityAuthority::LiveHouse;
        view.active = true;
        view.visible = true;
        view.class = HOUSE_CLASS;
        view.model = HOUSE_MODEL;
        view.action = crate::house::HOUSE_LIVE_ACTION;
        view.position = position;
        view.life = 10_000;
        view.collision_half_width = 256;
        view.collision_half_depth = 384;
        view
    };
    let selected_19_seed = (0_u32..)
        .find(|seed| next_rng32(*seed) % 60 + 17 == 19)
        .unwrap();
    let invalid_76_seed = (0_u32..)
        .find(|seed| next_rng32(*seed) % 60 + 17 == 76)
        .unwrap();
    let invalid_rng = next_rng32(invalid_76_seed);
    assert_eq!(
        select_builder_building_index(invalid_rng),
        19,
        "zero-initialized BLDGPRM row 76 wraps through fallback row 17 and selects first eligible row 19"
    );
    assert_eq!(invalid_rng, next_rng32(invalid_76_seed));

    let spec_19 = builder_building_spec(19).unwrap();
    assert_eq!(
        (
            spec_19.sprite_width,
            spec_19.sprite_height,
            spec_19.footprint_width,
            spec_19.footprint_height,
        ),
        (2, 1, 6, 4)
    );
    let overlap_center = Position {
        x: 120 << 8,
        y: 120 << 8,
        z: 0,
    };
    let mut building_302 = target_view(302, overlap_center);
    let mut building_300 = target_view(300, overlap_center);
    building_302.collision_half_width = 64;
    building_302.collision_half_depth = 96;
    building_300.collision_half_width = 64;
    building_300.collision_half_depth = 96;
    let mut model_2_first = target_view(1, overlap_center);
    model_2_first.class = 3;
    model_2_first.model = 2;
    let mut ordered_blockers = vec![building_302, model_2_first, building_300];
    ordered_blockers.sort_unstable_by_key(|view| view.source_entity_index);
    assert_eq!(
        builder_placement_blocker(&ordered_blockers, overlap_center, 128, 128),
        Some(BuilderPlacementBlocker::Building(300)),
        "the complete building list is scanned before class-3/model-2, with ascending ties"
    );

    let mut non_45_building = target_view(2, overlap_center);
    non_45_building.model = 42;
    assert_eq!(
        builder_placement_blocker(&[non_45_building], overlap_center, 128, 128),
        None,
        "pinned list construction excludes class-10 non-model-45 rows"
    );
    let mut model_2_second = model_2_first;
    model_2_second.source_entity_index = 20;
    model_2_second.source_id = 20;
    model_2_first.source_entity_index = 21;
    model_2_first.source_id = 21;
    assert_eq!(
        builder_placement_blocker(&[model_2_second, model_2_first], overlap_center, 128, 128,),
        Some(BuilderPlacementBlocker::Model2(20))
    );
    let mut model_67 = model_2_first;
    model_67.source_entity_index = 22;
    model_67.source_id = 22;
    model_67.model = 67;
    assert_eq!(
        builder_placement_blocker(&[model_67], overlap_center, 128, 128),
        Some(BuilderPlacementBlocker::Model67(22))
    );
    let mut latched_builder = model_2_first;
    latched_builder.source_entity_index = 23;
    latched_builder.source_id = 23;
    latched_builder.class = MISSION_ACTOR_CLASS;
    latched_builder.model = BUILDER_MODEL;
    latched_builder.action = BUILDER_ROAM_ACTION;
    latched_builder.position = Position::default();
    latched_builder.builder_placement_latch = 1;
    assert_eq!(
        builder_placement_blocker(&[latched_builder], overlap_center, 128, 128),
        Some(BuilderPlacementBlocker::BuilderLatch(23)),
        "the model-12 font flag blocks globally without an overlap test"
    );
    let mut excluded_builders = Vec::new();
    for (index, action, active, life, latch) in [
        (24, 180, true, 1, 1),
        (25, 232, true, 1, 1),
        (26, 234, true, 1, 1),
        (27, BUILDER_ROAM_ACTION, false, 1, 1),
        (28, BUILDER_ROAM_ACTION, true, -1, 1),
        (29, BUILDER_ROAM_ACTION, true, 1, 0),
    ] {
        let mut excluded = latched_builder;
        excluded.source_entity_index = index;
        excluded.source_id = index;
        excluded.action = action;
        excluded.active = active;
        excluded.life = life;
        excluded.builder_placement_latch = latch;
        excluded_builders.push(excluded);
    }
    assert_eq!(
        builder_placement_blocker(&excluded_builders, overlap_center, 128, 128),
        None,
        "rows excluded from the pinned model-12 list do not falsely block"
    );
    let height_probe = Position {
        x: 110 << 8,
        y: 110 << 8,
        z: 0,
    };
    let mut probe_start_x = ((height_probe.x >> 8) as u8).wrapping_sub(2);
    let probe_start_y = ((height_probe.y >> 8) as u8).wrapping_sub(1);
    if probe_start_x.wrapping_add(probe_start_y) & 1 != 0 {
        probe_start_x = probe_start_x.wrapping_add(1);
    }
    assert!(builder_site_height_is_eligible(
        &OneCornerSlopeWorld {
            tile_x: probe_start_x,
            tile_y: probe_start_y,
            raw_height: 15,
        },
        height_probe,
        4,
        3,
    ));
    assert!(!builder_site_height_is_eligible(
        &OneCornerSlopeWorld {
            tile_x: probe_start_x,
            tile_y: probe_start_y,
            raw_height: 16,
        },
        height_probe,
        4,
        3,
    ));

    let (mut placement, builder_slot) = builder_case(&[901, 900]);
    {
        let builder = placement.dynamic_residents[usize::from(builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 7;
    }
    placement.arena.slots[usize::from(builder_slot)].action = BUILDER_SEARCH_ACTION;
    placement.begin_source_turn_at(player.position);
    placement.global_rng = selected_19_seed;
    placement.clear_global_rng_trace();
    let builder_rng_before = placement.dynamic_residents[usize::from(builder_slot)]
        .unwrap()
        .entity_rng;
    let mut views = vec![
        resident_source_view(&placement, &player, builder_slot),
        target_view(200, target_position),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    let mut omitted_selection = placement.clone();
    omitted_selection.dynamic_residents[usize::from(builder_slot)]
        .as_mut()
        .unwrap()
        .reset_counter = 4;
    omitted_selection.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(omitted_selection.global_rng_trace().is_empty());
    let placement_effects = placement.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        placement.global_rng_trace(),
        [GlobalRngTraceEntry {
            pass_index: 0,
            source_slot,
            site: GlobalRngSite::BuilderSelection,
            before,
            after,
        }] if *source_slot == builder_slot
            && *before == selected_19_seed
            && *after == next_rng32(selected_19_seed)
    ));
    let placed_house = placement_effects
        .iter()
        .find_map(|effect| match effect {
            SettlementEffect::InitializeBuilderHouse { house } => Some(*house),
            _ => None,
        })
        .expect("Builder action 96 production house");
    assert_eq!(
        (
            placed_house.entity_index,
            placed_house.building_index,
            placed_house.action,
            placed_house.max_life,
            placed_house.life,
            placed_house.occupants,
            placed_house.capacity,
            placed_house.collision_half_width,
            placed_house.collision_half_depth,
            placed_house.collision_half_height,
            placed_house.control_flags,
        ),
        (901, 19, 0, 30, 30, 2, 6, 1_408, 1_152, 256, 0x0d)
    );
    assert_eq!(placed_house.position.x & 0x00ff, 0);
    assert_eq!(placed_house.position.y & 0x00ff, 0);
    assert_eq!(placed_house.position.z, 0);
    assert!(matches!(
        placement_effects.as_slice(),
        [
            SettlementEffect::SyncResidentProjection {
                source_entity_index,
                ..
            },
            SettlementEffect::CreateBuilderHouse { house },
            SettlementEffect::MissionSound {
                sound_id: BUILDER_BUILD_SOUND,
                source_entity_index: sound_source,
                ..
            },
            SettlementEffect::InitializeBuilderHouse {
                house: initialized_house,
            },
            SettlementEffect::SetBuilderHouseAction {
                source_entity_index: action_house,
                action: HOUSE_TERRAIN_TO_LIVE_ACTION,
            },
        ] if *source_entity_index == builder_slot
            && house.entity_index == 901
            && house.action == 0
            && *sound_source == builder_slot
            && initialized_house.entity_index == 901
            && initialized_house.building_index == 19
            && initialized_house.action == 0
            && *action_house == 901
    ));
    let builder = placement.dynamic_residents[usize::from(builder_slot)].unwrap();
    assert_eq!(
        (
            builder.action,
            builder.target_entity_index,
            builder.reset_counter,
            builder.builder_placement_latch,
            builder.entity_rng,
            placement.global_rng,
        ),
        (
            BUILDER_POST_BUILD_ACTION,
            0,
            1,
            1,
            next_rng16(next_rng16(builder_rng_before)),
            next_rng32(selected_19_seed),
        )
    );
    assert_eq!(
        placement.arena.pool.occupant(placed_house.entity_index),
        Some(SourceOccupant::ImportedLive)
    );
    assert_eq!(
        (
            placement.arena.slots[usize::from(placed_house.entity_index)].class,
            placement.arena.slots[usize::from(placed_house.entity_index)].model,
            placement.arena.slots[usize::from(placed_house.entity_index)].action,
            placement.arena.slots[usize::from(placed_house.entity_index)].phase,
            placement.arena.slots[usize::from(placed_house.entity_index)].entity_rng,
        ),
        (
            HOUSE_CLASS,
            HOUSE_MODEL,
            0,
            901_u16 as u8,
            901_u16.wrapping_add(placement.global_rng as u16),
        )
    );

    // The production sink inserts the row into HouseFamily, source map,
    // collision/possession projections, and presentation before sound.
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let production_world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");

    let gameplay_effects = placement_effects
        .iter()
        .copied()
        .filter(|effect| !matches!(effect, SettlementEffect::SyncResidentProjection { .. }))
        .collect::<Vec<_>>();
    assert!(matches!(
        gameplay_effects.as_slice(),
        [
            SettlementEffect::CreateBuilderHouse { house: constructor },
            SettlementEffect::MissionSound {
                sound_id: BUILDER_BUILD_SOUND,
                ..
            },
            SettlementEffect::InitializeBuilderHouse { house: initialized },
            SettlementEffect::SetBuilderHouseAction {
                source_entity_index,
                action: HOUSE_TERRAIN_TO_LIVE_ACTION,
            },
        ] if constructor.entity_index == placed_house.entity_index
            && constructor.action == 0
            && constructor.building_index == 0
            && initialized.entity_index == placed_house.entity_index
            && initialized.action == 0
            && initialized.building_index == 19
            && *source_entity_index == placed_house.entity_index
    ));

    for (prefix_len, expected) in [
        (2, (0_u8, 0_u8, 0_i16, false)),
        (3, (0, 0, 0, true)),
        (4, (0, 19, 6, true)),
        (5, (HOUSE_TERRAIN_TO_LIVE_ACTION, 19, 6, true)),
    ] {
        let mut prefix = production_world.session();
        prefix.mission = placement.clone();
        crate::native_world::apply_level1_source_effects(
            &mut prefix.mission,
            &mut prefix.live_world,
            &placement_effects[..prefix_len],
        )
        .unwrap();
        let house = prefix
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == placed_house.entity_index)
            .unwrap();
        assert_eq!(
            (
                house.action,
                house.building_index,
                house.capacity,
                prefix.mission.events().iter().any(|event| {
                    matches!(
                        event,
                        Level1MissionEvent::MissionSound {
                            sound_id: BUILDER_BUILD_SOUND,
                            ..
                        }
                    )
                }),
            ),
            expected,
            "Builder source-order prefix {prefix_len}"
        );
    }

    let mut production = production_world.session();
    production.mission = placement.clone();
    let render_updates = crate::native_world::apply_level1_source_effects(
        &mut production.mission,
        &mut production.live_world,
        &placement_effects,
    )
    .unwrap();
    assert_eq!(
        render_updates
            .iter()
            .map(|seed| seed.entity_index)
            .collect::<Vec<_>>(),
        [builder_slot, placed_house.entity_index]
    );
    assert_eq!(
        production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == placed_house.entity_index)
            .copied(),
        Some(HouseState {
            action: HOUSE_TERRAIN_TO_LIVE_ACTION,
            ..placed_house
        })
    );
    assert!(
        production
            .mission
            .arena
            .map_chains
            .entity_chain(
                placed_house.position.x.to_be_bytes()[0],
                placed_house.position.y.to_be_bytes()[0],
            )
            .contains(&placed_house.entity_index)
    );
    assert!(
        production
            .mission
            .possessed_buildings()
            .iter()
            .any(|building| {
                building.entity_index == placed_house.entity_index
                    && building.render_parameter_index == POSSESSED_BUILDING_RENDER_INDEX
                    && building.base_tmap == POSSESSED_BUILDING_BASE_TMAP
                    && building.active
            })
    );
    assert!(matches!(
        production.mission.events().last(),
        Some(Level1MissionEvent::MissionSound {
            sound_id: BUILDER_BUILD_SOUND,
            source_entity_index,
            ..
        }) if *source_entity_index == builder_slot
    ));
    // 901 is higher than Builder slot 900, so action 51 dispatches this
    // turn and enters the completed BUILD lifecycle immediately.
    assert!(matches!(
        production
            .live_world
            .step_house_source_slot(placed_house.entity_index, &FlatWorld)
            .as_slice(),
        [HouseStepEvent::ConstructionPass { remaining: 29, .. }]
    ));
    assert_eq!(
        production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == placed_house.entity_index)
            .map(|house| (house.action, house.life)),
        Some((HOUSE_TERRAIN_TO_LIVE_ACTION, 29))
    );
    for _ in 0..29 {
        let _ = production
            .live_world
            .step_house_source_slot(placed_house.entity_index, &FlatWorld);
    }
    assert_eq!(
        production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == placed_house.entity_index)
            .map(|house| (house.action, house.life, house.occupants)),
        Some((crate::house::HOUSE_LIVE_ACTION, 9_000, 2))
    );

    let selected_40_seed = (0_u32..)
        .find(|seed| select_builder_building_index(next_rng32(*seed)) == 40)
        .unwrap();
    let spec_40 = builder_building_spec(40).unwrap();
    assert_eq!(
        (
            spec_40.sprite_width,
            spec_40.sprite_height,
            spec_40.footprint_width,
            spec_40.footprint_height,
        ),
        (62, 19, 21, 23)
    );
    let (mut non_square, non_square_builder_slot) = builder_case(&[905, 904]);
    {
        let builder = non_square.dynamic_residents[usize::from(non_square_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 7;
    }
    non_square.begin_source_turn_at(player.position);
    non_square.global_rng = selected_40_seed;
    let mut non_square_views = vec![
        resident_source_view(&non_square, &player, non_square_builder_slot),
        target_view(200, target_position),
    ];
    non_square_views.sort_unstable_by_key(|view| view.source_entity_index);
    let non_square_effects = non_square.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &non_square_views,
        non_square_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let non_square_house = non_square_effects
        .iter()
        .find_map(|effect| match effect {
            SettlementEffect::InitializeBuilderHouse { house } => Some(*house),
            _ => None,
        })
        .expect("row-40 non-square Builder house");
    assert_eq!(
        (
            non_square_house.entity_index,
            non_square_house.building_index,
            non_square_house.capacity,
            non_square_house.collision_half_width,
            non_square_house.collision_half_depth,
            non_square_house.parameter,
        ),
        (
            905,
            40,
            120,
            3_328,
            3_584,
            HouseParameter {
                life_mana_scalar: 100,
                flags: 0x03,
                destruction_successor: 0,
            },
        )
    );
    assert_eq!(
        (
            spec_19.footprint_width,
            spec_19.footprint_height,
            spec_40.footprint_width,
            spec_40.footprint_height,
        ),
        (6, 4, 21, 23),
        "the qualified source-folded BUILD rows preserve two distinct owner footprints"
    );
    let mut non_square_production = production_world.session();
    non_square_production.mission = non_square;
    crate::native_world::apply_level1_source_effects(
        &mut non_square_production.mission,
        &mut non_square_production.live_world,
        &non_square_effects,
    )
    .unwrap();
    assert_eq!(
        non_square_production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == non_square_house.entity_index)
            .map(|house| {
                (
                    house.action,
                    house.building_index,
                    house.capacity,
                    house.collision_half_width,
                    house.collision_half_depth,
                )
            }),
        Some((HOUSE_TERRAIN_TO_LIVE_ACTION, 40, 120, 3_328, 3_584,))
    );
    assert!(
        non_square_production
            .mission
            .possessed_buildings()
            .iter()
            .any(|building| {
                building.entity_index == non_square_house.entity_index
                    && building.render_parameter_index == POSSESSED_BUILDING_RENDER_INDEX
                    && building.base_tmap == POSSESSED_BUILDING_BASE_TMAP
                    && building.render_mode == POSSESSED_BUILDING_RENDER_MODE
                    && building.logical_height == POSSESSED_BUILDING_LOGICAL_HEIGHT
            })
    );
    assert!(
        non_square_production
            .mission
            .initial_building_blockers
            .iter()
            .any(|blocker| {
                blocker.source_entity_index == non_square_house.entity_index
                    && blocker.half_x == 3_328
                    && blocker.half_y == 3_584
            })
    );

    // The inverse allocation order proves lower-slot deferral without
    // changing the house constructor or effect path.
    let (mut lower_house, lower_builder_slot) = builder_case(&[100, 600]);
    {
        let builder = lower_house.dynamic_residents[usize::from(lower_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 7;
    }
    lower_house.begin_source_turn_at(player.position);
    lower_house.global_rng = selected_19_seed;
    let mut lower_views = vec![
        resident_source_view(&lower_house, &player, lower_builder_slot),
        target_view(200, target_position),
    ];
    lower_views.sort_unstable_by_key(|view| view.source_entity_index);
    let lower_effects = lower_house.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &lower_views,
        lower_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let lower_created = lower_effects
        .iter()
        .find_map(|effect| match effect {
            SettlementEffect::InitializeBuilderHouse { house } => Some(*house),
            _ => None,
        })
        .unwrap();
    assert_eq!((lower_builder_slot, lower_created.entity_index), (600, 100));
    let mut lower_production = production_world.session();
    lower_production.mission = lower_house;
    crate::native_world::apply_level1_source_effects(
        &mut lower_production.mission,
        &mut lower_production.live_world,
        &lower_effects,
    )
    .unwrap();
    assert_eq!(
        lower_production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == 100)
            .map(|house| house.life),
        Some(30),
        "a newly allocated lower house defers its action-51 dispatch"
    );
    let _ = lower_production
        .live_world
        .step_house_source_slot(100, &FlatWorld);
    assert_eq!(
        lower_production
            .live_world
            .houses()
            .iter()
            .find(|house| house.entity_index == 100)
            .map(|house| house.life),
        Some(29)
    );

    // One occupied attempt remains in action 96 and advances to the next
    // side. Removing the blocker becomes visible when the next source
    // turn rebuilds dword_38527, then accepts the second (west) site.
    let (mut site_loop, loop_builder_slot) = builder_case(&[911, 910]);
    {
        let builder = site_loop.dynamic_residents[usize::from(loop_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 11;
    }
    site_loop.begin_source_turn_at(player.position);
    site_loop.global_rng = selected_19_seed;
    let mut occupied = target_view(201, target_position);
    occupied.position = target_position;
    occupied.collision_half_width = 20_000;
    occupied.collision_half_depth = 20_000;
    let mut occupied_views = vec![
        resident_source_view(&site_loop, &player, loop_builder_slot),
        target_view(200, target_position),
        occupied,
    ];
    occupied_views.sort_unstable_by_key(|view| view.source_entity_index);
    let rejected_effects = site_loop.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &occupied_views,
        loop_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(
        rejected_effects
            .iter()
            .all(|effect| !matches!(effect, SettlementEffect::CreateBuilderHouse { .. }))
    );
    assert_eq!(
        site_loop.dynamic_residents[usize::from(loop_builder_slot)]
            .map(|builder| (builder.action, builder.reset_counter)),
        Some((BUILDER_SEARCH_ACTION, 1))
    );
    occupied.active = false;
    occupied.visible = false;
    site_loop.refresh_source_turn_entity(&player, occupied.source_entity_index, Some(occupied));
    site_loop.begin_source_turn_at(player.position);
    site_loop.global_rng = selected_19_seed;
    let mut next_views = vec![
        resident_source_view(&site_loop, &player, loop_builder_slot),
        target_view(200, target_position),
    ];
    next_views.sort_unstable_by_key(|view| view.source_entity_index);
    let second_effects = site_loop.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &next_views,
        loop_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let second_house = second_effects
        .iter()
        .find_map(|effect| match effect {
            SettlementEffect::InitializeBuilderHouse { house } => Some(*house),
            _ => None,
        })
        .unwrap();
    assert!(
        second_house
            .position
            .x
            .wrapping_sub(target_position.x)
            .cast_signed()
            < 0,
        "the second placement-loop candidate is west of the target"
    );

    let (mut water, water_builder_slot) = builder_case(&[921, 920]);
    {
        let builder = water.dynamic_residents[usize::from(water_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 5;
    }
    water.begin_source_turn_at(player.position);
    water.global_rng = selected_19_seed;
    let mut water_views = vec![
        resident_source_view(&water, &player, water_builder_slot),
        target_view(200, target_position),
    ];
    water_views.sort_unstable_by_key(|view| view.source_entity_index);
    water.dispatch_source_slot_with_views_and_look(
        &UniformMaterialWorld { material_mask: 1 },
        &player,
        &water_views,
        water_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        water.dynamic_residents[usize::from(water_builder_slot)].map(|builder| {
            (
                builder.action,
                builder.reset_counter,
                builder.target_entity_index,
            )
        }),
        Some((BUILDER_ROAM_ACTION, 2, 0))
    );

    let (mut slope, slope_builder_slot) = builder_case(&[926, 925]);
    let slope_seed = 17_u16;
    {
        let builder = slope.dynamic_residents[usize::from(slope_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = slope_seed;
    }
    slope.begin_source_turn_at(player.position);
    slope.global_rng = selected_19_seed;
    let slope_rng_x = next_rng16(slope_seed);
    let slope_rng_y = next_rng16(slope_rng_x);
    let slope_candidate = Position {
        x: target_position.x.wrapping_add(
            ((slope_rng_x % 3) << 8)
                .wrapping_add(256)
                .wrapping_add(1_024)
                .wrapping_add(256),
        ),
        y: target_position
            .y
            .wrapping_add(((slope_rng_y % 3) << 8).wrapping_sub(1_280)),
        z: 0,
    };
    let mut slope_corner_x = ((slope_candidate.x >> 8) as u8).wrapping_sub(2);
    let slope_corner_y = ((slope_candidate.y >> 8) as u8).wrapping_sub(1);
    if slope_corner_x.wrapping_add(slope_corner_y) & 1 != 0 {
        slope_corner_x = slope_corner_x.wrapping_add(1);
    }
    let mut slope_views = vec![
        resident_source_view(&slope, &player, slope_builder_slot),
        target_view(200, target_position),
    ];
    slope_views.sort_unstable_by_key(|view| view.source_entity_index);
    let slope_effects = slope.dispatch_source_slot_with_views_and_look(
        &OneCornerSlopeWorld {
            tile_x: slope_corner_x,
            tile_y: slope_corner_y,
            raw_height: 16,
        },
        &player,
        &slope_views,
        slope_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(
        slope_effects
            .iter()
            .all(|effect| !matches!(effect, SettlementEffect::CreateBuilderHouse { .. }))
    );
    assert_eq!(
        slope.dynamic_residents[usize::from(slope_builder_slot)]
            .map(|builder| (builder.action, builder.reset_counter)),
        Some((BUILDER_SEARCH_ACTION, 1))
    );

    // Exhaustion is deliberately non-transactional: selection and both
    // entity draws survive, and action 105/latch commit despite no house,
    // map seed, presentation row, or sound.
    let (mut exhausted_builder, exhausted_slot) = builder_case(&[930]);
    {
        let builder = exhausted_builder.dynamic_residents[usize::from(exhausted_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 13;
    }
    exhausted_builder.begin_source_turn_at(player.position);
    exhausted_builder.global_rng = selected_19_seed;
    let exhausted_rng = exhausted_builder.dynamic_residents[usize::from(exhausted_slot)]
        .unwrap()
        .entity_rng;
    let mut exhausted_views = vec![
        resident_source_view(&exhausted_builder, &player, exhausted_slot),
        target_view(200, target_position),
    ];
    exhausted_views.sort_unstable_by_key(|view| view.source_entity_index);
    let exhausted_effects = exhausted_builder.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &exhausted_views,
        exhausted_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        exhausted_effects.as_slice(),
        [SettlementEffect::SyncResidentProjection { .. }]
    ));
    let exhausted_state = exhausted_builder.dynamic_residents[usize::from(exhausted_slot)].unwrap();
    assert_eq!(
        (
            exhausted_state.action,
            exhausted_state.builder_placement_latch,
            exhausted_state.target_entity_index,
            exhausted_state.entity_rng,
            exhausted_builder.global_rng,
        ),
        (
            BUILDER_POST_BUILD_ACTION,
            1,
            0,
            next_rng16(next_rng16(exhausted_rng)),
            next_rng32(selected_19_seed),
        )
    );
    let mut exhausted_production = production_world.session();
    exhausted_production.mission = exhausted_builder.clone();
    let exhausted_live_before = exhausted_production.live_world.clone();
    let exhausted_building_count = exhausted_production.mission.possessed_buildings.len();
    let exhausted_collision_count = exhausted_production
        .mission
        .initial_source_collision_targets
        .len();
    let exhausted_render_updates = crate::native_world::apply_level1_source_effects(
        &mut exhausted_production.mission,
        &mut exhausted_production.live_world,
        &exhausted_effects,
    )
    .unwrap();
    assert_eq!(
        exhausted_render_updates
            .iter()
            .map(|seed| seed.entity_index)
            .collect::<Vec<_>>(),
        [exhausted_slot],
        "allocation exhaustion emits only the generic Builder projection"
    );
    assert_eq!(exhausted_production.live_world, exhausted_live_before);
    assert_eq!(
        exhausted_production.mission.possessed_buildings.len(),
        exhausted_building_count
    );
    assert_eq!(
        exhausted_production
            .mission
            .initial_source_collision_targets
            .len(),
        exhausted_collision_count
    );
    assert!(
        exhausted_production
            .mission
            .events()
            .iter()
            .all(|event| !matches!(
                event,
                Level1MissionEvent::MissionSound {
                    sound_id: BUILDER_BUILD_SOUND,
                    source_entity_index,
                    ..
                } if *source_entity_index == exhausted_slot
            ))
    );

    let (mut duplicate_commit, duplicate_builder_slot) = builder_case(&[1, 932]);
    {
        let builder = duplicate_commit.dynamic_residents[usize::from(duplicate_builder_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_SEARCH_ACTION;
        builder.target_entity_index = 200;
        builder.reset_counter = 0;
        builder.entity_rng = 13;
    }
    duplicate_commit.begin_source_turn_at(player.position);
    duplicate_commit.global_rng = selected_19_seed;
    let mut duplicate_views = vec![
        resident_source_view(&duplicate_commit, &player, duplicate_builder_slot),
        target_view(200, target_position),
    ];
    duplicate_views.sort_unstable_by_key(|view| view.source_entity_index);
    let duplicate_effects = duplicate_commit.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &duplicate_views,
        duplicate_builder_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(duplicate_effects.iter().any(|effect| {
        matches!(
            effect,
            SettlementEffect::CreateBuilderHouse { house }
                if house.entity_index == 1
        )
    }));
    let mut duplicate_production = production_world.session();
    duplicate_production.mission = duplicate_commit;
    let duplicate_live_before = duplicate_production.live_world.clone();
    let mut duplicate_expected_mission = duplicate_production.mission.clone();
    duplicate_expected_mission
        .rollback_builder_house_allocation(1)
        .unwrap();
    let duplicate_error = crate::native_world::apply_level1_source_effects(
        &mut duplicate_production.mission,
        &mut duplicate_production.live_world,
        &duplicate_effects,
    )
    .unwrap_err();
    assert!(duplicate_error.contains("already live"));
    assert_eq!(
        duplicate_production.live_world, duplicate_live_before,
        "failed HouseFamily insertion leaves the authoritative house world byte-for-byte unchanged"
    );
    assert_eq!(
        duplicate_production.mission, duplicate_expected_mission,
        "failed HouseFamily insertion rolls back source allocation, map/render/collision projections, and sound as one authority"
    );
    assert_eq!(
        duplicate_production.mission.source_arena_hash_v1(),
        duplicate_expected_mission.source_arena_hash_v1()
    );
    assert_eq!(duplicate_production.mission.arena.pool.occupant(1), None);
    assert!(
        duplicate_production
            .mission
            .events()
            .iter()
            .all(|event| !matches!(
                event,
                Level1MissionEvent::MissionSound {
                    sound_id: BUILDER_BUILD_SOUND,
                    source_entity_index,
                    ..
                } if *source_entity_index == duplicate_builder_slot
            ))
    );
    assert_eq!(
        duplicate_production.mission.dynamic_residents[usize::from(duplicate_builder_slot)].map(
            |builder| {
                (
                    builder.action,
                    builder.target_entity_index,
                    builder.builder_placement_latch,
                )
            }
        ),
        Some((BUILDER_POST_BUILD_ACTION, 0, 1)),
        "host commit failure preserves the source Builder terminal transition while rolling back only the split house authority"
    );

    {
        let builder = exhausted_builder.dynamic_residents[usize::from(exhausted_slot)]
            .as_mut()
            .unwrap();
        builder.phase = BUILDER_DECISION_CADENCE;
        builder.actual_speed = 0;
    }
    let mut cleanup_views = vec![
        resident_source_view(&exhausted_builder, &player, exhausted_slot),
        target_view(200, target_position),
    ];
    cleanup_views.sort_unstable_by_key(|view| view.source_entity_index);
    exhausted_builder.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &cleanup_views,
        exhausted_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        exhausted_builder.dynamic_residents[usize::from(exhausted_slot)].map(|builder| {
            (
                builder.action,
                builder.target_entity_index,
                builder.actual_speed,
                builder.builder_placement_latch,
            )
        }),
        Some((BUILDER_POST_BUILD_ACTION, 200, 36, 1,)),
        "action 105 continues through the shared townie entry band after an abandoned build"
    );

    // Actions 97, 98, 99, 100, 102, and 103 use exact strict
    // boundaries and ascending source-list ties.
    let (builder_band, band_slot) = builder_case(&[941, 940]);
    let band_base = builder_band.clone();
    for (action, phase, reset_counter, target, expected_action, expected_reset) in [
        (BUILDER_ROAM_ACTION, 39, 0, 0, BUILDER_ROAM_ACTION, 0),
        (BUILDER_ROAM_ACTION, 40, 0, 0, BUILDER_FIND_HOUSE_ACTION, 1),
        (BUILDER_PRE_KILL_ACTION, 1, 0, 0, BUILDER_KILL_ACTION, 0),
        (BUILDER_RESET_ACTION, 1, 99, 0, BUILDER_ROAM_ACTION, 5),
    ] {
        let mut case = band_base.clone();
        {
            let builder = case.dynamic_residents[usize::from(band_slot)]
                .as_mut()
                .unwrap();
            builder.action = action;
            builder.phase = phase;
            builder.reset_counter = reset_counter;
            builder.target_entity_index = target;
            builder.builder_placement_latch = 1;
            builder.actual_speed = 0;
        }
        case.begin_source_turn_at(player.position);
        let views = case.source_entity_views(&player, &[]);
        case.dispatch_source_slot_with_views_and_look(
            &FlatWorld, &player, &views, band_slot, false, false, None, 0, 0,
        );
        let builder = case.dynamic_residents[usize::from(band_slot)].unwrap();
        assert_eq!(
            (builder.action, builder.reset_counter),
            (expected_action, expected_reset),
            "Builder action {action}"
        );
        if matches!(action, BUILDER_ROAM_ACTION | BUILDER_RESET_ACTION) {
            assert_eq!(builder.builder_placement_latch, 0);
        }
    }

    let mut nearest = band_base.clone();
    {
        let builder = nearest.dynamic_residents[usize::from(band_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_FIND_HOUSE_ACTION;
        builder.position = builder_position;
    }
    nearest.begin_source_turn_at(player.position);
    let first = target_view(
        210,
        Position {
            x: builder_position.x.wrapping_add(2_000),
            ..builder_position
        },
    );
    let second = target_view(
        211,
        Position {
            x: builder_position.x.wrapping_sub(2_000),
            ..builder_position
        },
    );
    let mut nearest_views = vec![
        resident_source_view(&nearest, &player, band_slot),
        second,
        first,
    ];
    nearest_views.sort_unstable_by_key(|view| view.source_entity_index);
    nearest.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &nearest_views,
        band_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        nearest.dynamic_residents[usize::from(band_slot)].map(|builder| {
            (
                builder.action,
                builder.target_entity_index,
                builder.reset_counter,
            )
        }),
        Some((BUILDER_APPROACH_ACTION, 210, 10))
    );

    for (distance, expected_action, expected_reset) in [
        (BUILDER_HOUSE_APPROACH_RANGE - 1, BUILDER_SEARCH_ACTION, 0),
        (BUILDER_HOUSE_APPROACH_RANGE, BUILDER_APPROACH_ACTION, 9),
    ] {
        let mut approach = band_base.clone();
        {
            let builder = approach.dynamic_residents[usize::from(band_slot)]
                .as_mut()
                .unwrap();
            builder.action = BUILDER_APPROACH_ACTION;
            builder.phase = 40;
            builder.reset_counter = 10;
            builder.position = builder_position;
            builder.actual_speed = 0;
            builder.target_entity_index = 212;
        }
        approach.begin_source_turn_at(player.position);
        let target = target_view(
            212,
            Position {
                x: builder_position.x.wrapping_add(distance as u16),
                z: BUILDER_GROUND_CLEARANCE,
                ..builder_position
            },
        );
        let mut approach_views = vec![resident_source_view(&approach, &player, band_slot), target];
        approach_views.sort_unstable_by_key(|view| view.source_entity_index);
        approach.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &approach_views,
            band_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(
            approach.dynamic_residents[usize::from(band_slot)]
                .map(|builder| { (builder.action, builder.reset_counter) }),
            Some((expected_action, expected_reset))
        );
    }

    for (label, reset_counter, include_target, x, expected_action, expected_reset) in [
        ("expired-near", 0_i32, true, 1, BUILDER_SEARCH_ACTION, 0),
        ("invalid-near", 10_i32, false, 1, BUILDER_SEARCH_ACTION, 0),
        ("expired-far", 0_i32, true, 5000, BUILDER_ROAM_ACTION, 5),
        ("invalid-far", 10_i32, false, 5000, BUILDER_ROAM_ACTION, 5),
    ] {
        let mut approach = band_base.clone();
        {
            let builder = approach.dynamic_residents[usize::from(band_slot)]
                .as_mut()
                .unwrap();
            builder.action = BUILDER_APPROACH_ACTION;
            builder.phase = 40;
            builder.reset_counter = reset_counter;
            builder.position = Position { x, y: 1, z: 0 };
            builder.actual_speed = 0;
            builder.target_entity_index = 214;
        }
        approach.begin_source_turn_at(player.position);
        let mut approach_views = vec![resident_source_view(&approach, &player, band_slot)];
        if include_target {
            approach_views.push(target_view(214, Position::default()));
        }
        approach_views.sort_unstable_by_key(|view| view.source_entity_index);
        approach.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &approach_views,
            band_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(
            approach.dynamic_residents[usize::from(band_slot)].map(|builder| {
                (
                    builder.action,
                    builder.reset_counter,
                    builder.target_entity_index,
                )
            }),
            Some((expected_action, expected_reset, 214)),
            "source22E60 {label}: expiry sets97, then the same callback's distance check may select96"
        );
    }

    for (distance, expected_action) in [
        (BUILDER_HIT_RELEASE_RANGE - 1, BUILDER_HIT_ACTION),
        (BUILDER_HIT_RELEASE_RANGE, BUILDER_ROAM_ACTION),
    ] {
        let mut hit = band_base.clone();
        {
            let builder = hit.dynamic_residents[usize::from(band_slot)]
                .as_mut()
                .unwrap();
            builder.action = BUILDER_HIT_ACTION;
            builder.phase = 40;
            builder.position = builder_position;
            builder.actual_speed = 0;
            builder.target_entity_index = 213;
        }
        hit.begin_source_turn_at(player.position);
        let mut target = target_view(
            213,
            Position {
                x: builder_position.x.wrapping_add(distance as u16),
                z: BUILDER_GROUND_CLEARANCE,
                ..builder_position
            },
        );
        target.class = 3;
        target.model = 0;
        let mut hit_views = vec![resident_source_view(&hit, &player, band_slot), target];
        hit_views.sort_unstable_by_key(|view| view.source_entity_index);
        hit.dispatch_source_slot_with_views_and_look(
            &FlatWorld, &player, &hit_views, band_slot, false, false, None, 0, 0,
        );
        let builder = hit.dynamic_residents[usize::from(band_slot)].unwrap();
        assert_eq!(builder.action, expected_action);
        if expected_action == BUILDER_ROAM_ACTION {
            assert_eq!(
                (
                    builder.reset_counter,
                    builder.target_entity_index,
                    builder.actual_speed,
                ),
                (5, 0, builder.maximum_speed)
            );
        }
    }

    // Mailbox fatality, kill cadence, effect order, disable/unlink, and
    // next-turn reclamation are all exercised on the same Builder body.
    let mut death = band_base.clone();
    {
        let builder = death.dynamic_residents[usize::from(band_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_ROAM_ACTION;
        builder.phase = 1;
        builder.life = 5;
        builder.pending_damage = 6;
        builder.pending_attacker = player.entity_index;
    }
    death.begin_source_turn_at(player.position);
    let death_views = death.source_entity_views(&player, &[]);
    death.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &death_views,
        band_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let dying = death.dynamic_residents[usize::from(band_slot)].unwrap();
    assert_eq!(
        (
            dying.action,
            dying.life,
            dying.pending_damage,
            dying.pending_attacker,
            dying.current_attacker,
            dying.kill_credit_entity,
        ),
        (
            BUILDER_PRE_KILL_ACTION,
            -1,
            6,
            0,
            player.entity_index,
            player.entity_index,
        )
    );
    {
        let builder = death.dynamic_residents[usize::from(band_slot)]
            .as_mut()
            .unwrap();
        builder.action = BUILDER_KILL_ACTION;
        builder.phase = 7;
    }
    let death_views = death.source_entity_views(&player, &[]);
    let no_kill_effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &death_views,
        band_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(
        no_kill_effects
            .iter()
            .all(|effect| !matches!(effect, SettlementEffect::DisableSourceSlot { .. }))
    );
    {
        let builder = death.dynamic_residents[usize::from(band_slot)]
            .as_mut()
            .unwrap();
        builder.phase = 8;
    }
    let death_views = death.source_entity_views(&player, &[]);
    let kill_effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &death_views,
        band_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        kill_effects.as_slice(),
        [SettlementEffect::DisableSourceSlot {
            source_entity_index
        }] if *source_entity_index == band_slot
    ));
    assert_eq!(death.death_bursts.len(), 1);
    for effect in kill_effects {
        death.apply_local_source_effect(effect).unwrap();
    }
    assert!(!death.resident_projection_is_linked(band_slot));
    assert!(matches!(
        death.arena.pool.occupant(band_slot),
        Some(SourceOccupant::Resident { .. })
    ));
    death.begin_source_turn();
    assert!(death.dynamic_residents[usize::from(band_slot)].is_none());
    assert_eq!(death.arena.pool.occupant(band_slot), None);

    // Every Villager table row reaches the shared body from a
    // house-created production resident, not a parallel test model.
    let mut villager_band = template.session(10_000, 1_000);
    villager_band.arena.pool = Level1SourcePool::from_free_stack(&[651, 650]).unwrap();
    let villager_slot = villager_band
        .spawn_house_resident(position, 13, 105, 0)
        .unwrap()
        .unwrap();
    let villager_base = villager_band.clone();
    for (action, phase, reset_counter, expected_action, expected_active) in [
        (104, 1, 0, 105, true),
        (105, 1, 0, 105, true),
        (106, 1, 0, 105, true),
        (107, 1, 0, 105, true),
        (108, 1, 0, 109, true),
        (109, 0, 0, 109, false),
        (110, 40, 0, 105, true),
        (111, 1, 0, 111, true),
    ] {
        let mut case = villager_base.clone();
        {
            let resident = case.dynamic_residents[usize::from(villager_slot)]
                .as_mut()
                .unwrap();
            resident.action = action;
            resident.phase = phase;
            resident.reset_counter = reset_counter;
            resident.pending_damage = 0;
            resident.pending_attacker = 0;
            resident.current_attacker = 0;
            resident.target_entity_index = 0;
            resident.actual_speed = 0;
        }
        case.arena.slots[usize::from(villager_slot)].action = action;
        case.arena.slots[usize::from(villager_slot)].phase = phase;
        case.observed_resident_behavior_mask = 0;
        case.begin_source_turn_at(player.position);
        let views = case.source_entity_views(&player, &[]);
        let effects = case.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            villager_slot,
            false,
            false,
            None,
            0,
            0,
        );
        for effect in effects {
            case.apply_local_source_effect(effect).unwrap();
        }
        let resident = case.dynamic_residents[usize::from(villager_slot)].unwrap();
        assert_eq!(
            (resident.action, resident.active),
            (expected_action, expected_active),
            "house-created Villager action {action}"
        );
        assert_eq!(
            case.remaining_resident_behavior_mask(),
            0x0b,
            "only the Villager bit clears in an isolated band dispatch"
        );
        if action == 109 {
            assert_eq!(case.death_bursts.len(), 1);
            assert!(!case.resident_projection_is_linked(villager_slot));
            assert!(matches!(
                case.arena.pool.occupant(villager_slot),
                Some(SourceOccupant::Resident { .. })
            ));
            case.begin_source_turn();
            assert!(case.dynamic_residents[usize::from(villager_slot)].is_none());
            assert_eq!(case.arena.pool.occupant(villager_slot), None);
        }
    }

    // Dynamic entry uses the same source view and exactly-once house
    // counter mutation. The resident remains visible in action 108 until
    // its next source dispatch, then is reclaimed by the next turn.
    let mut entry = villager_base.clone();
    let mut entry_house = qualified_house_state();
    entry_house.entity_index = 1;
    entry_house.source_id = 1;
    entry_house.position = position;
    entry_house.occupants = 2;
    entry_house.capacity = 5;
    assert!(entry_house.parameter.produces_villagers());
    entry.authored_houses[1] = Some(entry_house);
    {
        let resident = entry.dynamic_residents[usize::from(villager_slot)]
            .as_mut()
            .unwrap();
        resident.action = 105;
        resident.phase = 40;
        resident.reset_counter = 0;
        resident.pending_damage = 0;
        resident.pending_attacker = 0;
        resident.position = position;
        resident.actual_speed = 0;
        resident.target_entity_index = 1;
    }
    entry.arena.slots[usize::from(villager_slot)].action = 105;
    entry.arena.slots[usize::from(villager_slot)].phase = 40;
    entry.begin_source_turn_at(player.position);
    let views = entry.source_entity_views(&player, &[]);
    let effects = entry.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        villager_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [
            SettlementEffect::SyncResidentProjection { .. },
            SettlementEffect::TryEnterVillager {
                resident_source_entity_index,
                house_source_entity_index: 1,
            }
        ] if *resident_source_entity_index == villager_slot
    ));
    for effect in effects {
        entry.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(entry.authored_houses[1].unwrap().occupants, 3);
    assert_eq!(
        (
            entry.dynamic_residents[usize::from(villager_slot)]
                .unwrap()
                .action,
            entry.dynamic_residents[usize::from(villager_slot)]
                .unwrap()
                .active,
        ),
        (108, true)
    );
    let next_views = entry.source_entity_views(&player, &[]);
    let effects = entry.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &next_views,
        villager_slot,
        false,
        false,
        None,
        0,
        0,
    );
    for effect in effects {
        entry.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(entry.authored_houses[1].unwrap().occupants, 3);
    assert!(!entry.resident_projection_is_linked(villager_slot));
    entry.begin_source_turn();
    assert!(entry.dynamic_residents[usize::from(villager_slot)].is_none());

    let mut rejected = villager_base.clone();
    let mut full_house = entry_house;
    full_house.occupants = i32::from(full_house.capacity);
    rejected.authored_houses[1] = Some(full_house);
    {
        let resident = rejected.dynamic_residents[usize::from(villager_slot)]
            .as_mut()
            .unwrap();
        resident.action = 105;
        resident.phase = 40;
        resident.reset_counter = 0;
        resident.pending_damage = 0;
        resident.pending_attacker = 0;
        resident.position = position;
        resident.actual_speed = 0;
        resident.target_entity_index = 1;
    }
    rejected.begin_source_turn_at(player.position);
    let views = rejected.source_entity_views(&player, &[]);
    let effects = rejected.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        villager_slot,
        false,
        false,
        None,
        0,
        0,
    );
    for effect in effects {
        rejected.apply_local_source_effect(effect).unwrap();
    }
    let resident = rejected.dynamic_residents[usize::from(villager_slot)].unwrap();
    assert_eq!(
        (
            rejected.authored_houses[1].unwrap().occupants,
            resident.action,
            resident.target_entity_index,
            resident.reset_counter,
        ),
        (i32::from(full_house.capacity), 105, 0, 0)
    );

    let mut higher = template.session(10_000, 1_000);
    higher.arena.pool = Level1SourcePool::from_free_stack(&[600]).unwrap();
    higher.begin_source_turn_at(player.position);
    let higher_turn_start = higher.source_entity_views(&player, &[]);
    assert_eq!(
        higher.spawn_house_resident(position, 4, 33, 0).unwrap(),
        Some(600)
    );
    higher.observed_resident_behavior_mask = 0;
    let effects = higher.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &higher_turn_start,
        600,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::SyncResidentProjection {
            source_entity_index: 600,
            position: projected,
            active: true,
        }] if *projected == higher.dynamic_residents[600].unwrap().position
    ));
    for effect in effects {
        higher.apply_local_source_effect(effect).unwrap();
    }
    assert!(
        higher.resident_projection_is_linked(600),
        "a newly allocated higher slot dispatches and projects this turn"
    );
    assert_eq!(higher.remaining_resident_behavior_mask(), 0x0e);
    higher
        .apply_local_source_effect(SettlementEffect::DisableSourceSlot {
            source_entity_index: 600,
        })
        .unwrap();
    assert!(!higher.resident_projection_is_linked(600));
    assert_eq!(
        higher.arena.pool.occupant(600),
        Some(SourceOccupant::Resident {
            source_entity_index: 600,
            model: 4,
            action: 33,
        }),
        "disabled deletion remains occupied until the next reclaim"
    );
    higher.begin_source_turn();
    assert_eq!(higher.arena.pool.occupant(600), None);
    assert!(higher.dynamic_residents[600].is_none());

    let mut lower = template.session(10_000, 1_000);
    lower.arena.pool = Level1SourcePool::from_free_stack(&[100]).unwrap();
    lower.begin_source_turn_at(player.position);
    let lower_turn_start = lower.source_entity_views(&player, &[]);
    assert_eq!(
        lower.spawn_house_resident(position, 4, 33, 0).unwrap(),
        Some(100)
    );
    lower.observed_resident_behavior_mask = 0;
    for source_slot in 501_u16..1_000 {
        let effects = lower.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &lower_turn_start,
            source_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert!(effects.is_empty());
    }
    assert!(!lower.resident_projection_is_linked(100));
    assert_eq!(
        lower.remaining_resident_behavior_mask(),
        0x0f,
        "a newly allocated lower slot defers to the next turn"
    );
    lower.finish_source_turn(&player);
    lower.begin_source_turn_at(player.position);
    lower.observed_resident_behavior_mask = 0;
    let next_turn = lower.source_entity_views(&player, &[]);
    let effects = lower.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &next_turn, 100, false, false, None, 0, 0,
    );
    for effect in effects {
        lower.apply_local_source_effect(effect).unwrap();
    }
    assert!(lower.resident_projection_is_linked(100));
    assert_eq!(lower.remaining_resident_behavior_mask(), 0x0e);

    // Action 33 gates on the attacker word, retains the damage dword, and
    // consumes the armed mailbox before any movement or wander RNG.
    let mut mailbox = template.session(10_000, 1_000);
    mailbox.arena.pool = Level1SourcePool::from_free_stack(&[700]).unwrap();
    let mailbox_slot = mailbox
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = mailbox.dynamic_residents[usize::from(mailbox_slot)]
            .as_mut()
            .unwrap();
        resident.actual_speed = 0;
        resident.phase = 1;
        resident.pending_damage = 250;
        resident.current_attacker = 99;
    }
    mailbox.begin_source_turn_at(player.position);
    let views = mailbox.source_entity_views(&player, &[]);
    let seed = mailbox.dynamic_residents[usize::from(mailbox_slot)]
        .unwrap()
        .entity_rng;
    mailbox.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        mailbox_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let resident = mailbox.dynamic_residents[usize::from(mailbox_slot)].unwrap();
    assert_eq!(
        (
            resident.life,
            resident.pending_damage,
            resident.pending_attacker,
            resident.current_attacker,
            resident.action,
            resident.entity_rng,
        ),
        (1_000, 250, 0, 0, 33, seed),
        "damage without an attacker is inert and clears only current-attacker state"
    );
    {
        let resident = mailbox.dynamic_residents[usize::from(mailbox_slot)]
            .as_mut()
            .unwrap();
        resident.pending_attacker = 152;
    }
    let views = mailbox.source_entity_views(&player, &[]);
    mailbox.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        mailbox_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let resident = mailbox.dynamic_residents[usize::from(mailbox_slot)].unwrap();
    assert_eq!(
        (
            resident.life,
            resident.pending_damage,
            resident.pending_attacker,
            resident.current_attacker,
            resident.target_entity_index,
            resident.action,
            resident.entity_rng,
        ),
        (750, 250, 0, 152, 152, 34, next_rng16(seed)),
        "action 33 subtracts damage, copies attacker, clears attacker, then enters action 34"
    );

    // Action 32 is the stationary `sub_1BD90(base=32)` body; action 39
    // clears its counter before the Level-1-zero scripted dispatcher.
    let mut idle = template.session(10_000, 1_000);
    idle.arena.pool = Level1SourcePool::from_free_stack(&[711, 710]).unwrap();
    let idle_slot = idle
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = idle.dynamic_residents[usize::from(idle_slot)]
            .as_mut()
            .unwrap();
        resident.action = 32;
        resident.phase = 1;
        resident.position.z = 640;
        resident.current_attacker = 77;
    }
    idle.begin_source_turn_at(player.position);
    let views = idle.source_entity_views(&player, &[]);
    idle.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, idle_slot, false, false, None, 0, 0,
    );
    let resident = idle.dynamic_residents[usize::from(idle_slot)].unwrap();
    assert_eq!(
        (
            resident.action,
            resident.position.x,
            resident.position.y,
            resident.position.z,
            resident.current_attacker,
        ),
        (32, position.x, position.y, 512, 0)
    );
    {
        let resident = idle.dynamic_residents[usize::from(idle_slot)]
            .as_mut()
            .unwrap();
        resident.pending_damage = 10;
        resident.pending_attacker = 152;
    }
    let idle_seed = idle.dynamic_residents[usize::from(idle_slot)]
        .unwrap()
        .entity_rng;
    let views = idle.source_entity_views(&player, &[]);
    idle.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, idle_slot, false, false, None, 0, 0,
    );
    let resident = idle.dynamic_residents[usize::from(idle_slot)].unwrap();
    assert_eq!(
        (
            resident.action,
            resident.life,
            resident.pending_damage,
            resident.pending_attacker,
            resident.target_entity_index,
            resident.entity_rng,
        ),
        (34, 990, 10, 0, 152, next_rng16(idle_seed))
    );
    {
        let resident = idle.dynamic_residents[usize::from(idle_slot)]
            .as_mut()
            .unwrap();
        resident.action = 39;
        resident.reset_counter = 99;
        resident.pending_attacker = 0;
    }
    let phase_before = idle.dynamic_residents[usize::from(idle_slot)]
        .unwrap()
        .phase;
    let views = idle.source_entity_views(&player, &[]);
    idle.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, idle_slot, false, false, None, 0, 0,
    );
    let resident = idle.dynamic_residents[usize::from(idle_slot)].unwrap();
    assert_eq!(
        (resident.action, resident.reset_counter, resident.phase),
        (39, 0, phase_before.wrapping_add(1))
    );
    let idle_peer = idle
        .spawn_house_resident(
            idle.dynamic_residents[usize::from(idle_slot)]
                .unwrap()
                .position,
            4,
            33,
            0,
        )
        .unwrap()
        .unwrap();
    {
        let resident = idle.dynamic_residents[usize::from(idle_slot)]
            .as_mut()
            .unwrap();
        resident.action = 32;
        resident.phase = ARCHER_DECISION_CADENCE;
        resident.yaw = 0;
        resident.pending_attacker = 0;
        resident.actual_speed = ARCHER_MIN_SPEED;
    }
    let views = idle.source_entity_views(&player, &[]);
    idle.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, idle_slot, false, false, None, 0, 0,
    );
    let resident = idle.dynamic_residents[usize::from(idle_slot)].unwrap();
    assert_eq!(
        (
            resident.action,
            resident.linked_entity_index,
            resident.actual_speed,
        ),
        (32, 0, ARCHER_MIN_SPEED),
        "a resident inserted after UpdateEntities list rebuild is invisible this turn"
    );
    idle.dynamic_residents[usize::from(idle_slot)]
        .as_mut()
        .unwrap()
        .phase = ARCHER_DECISION_CADENCE;
    idle.begin_source_turn_at(player.position);
    let views = idle.source_entity_views(&player, &[]);
    idle.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, idle_slot, false, false, None, 0, 0,
    );
    let resident = idle.dynamic_residents[usize::from(idle_slot)].unwrap();
    assert_eq!(
        (
            resident.action,
            resident.linked_entity_index,
            resident.actual_speed,
        ),
        (35, idle_peer, ARCHER_MIN_SPEED)
    );

    // Equal-distance candidates retain ascending source-list order. The
    // roam body consumes exactly two wander draws before the chosen
    // target's attack-pose draw.
    let mut targeting = template.session(10_000, 1_000);
    targeting.arena.pool = Level1SourcePool::from_free_stack(&[720]).unwrap();
    let targeting_slot = targeting
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    let mut target_position = position;
    move_entity(&mut target_position, 0, 0, 1_024);
    {
        let resident = targeting.dynamic_residents[usize::from(targeting_slot)]
            .as_mut()
            .unwrap();
        resident.phase = ARCHER_ACQUISITION_CADENCE;
        resident.actual_speed = 0;
        resident.yaw = i16::try_from(heading_for_positions(position, target_position)).unwrap();
        resident.desired_heading = resident.yaw;
        resident.pending_damage = 0;
    }
    targeting.begin_source_turn_at(player.position);
    let targeting_seed = targeting.dynamic_residents[usize::from(targeting_slot)]
        .unwrap()
        .entity_rng;
    let resident_view = resident_source_view(&targeting, &player, targeting_slot);
    let mut first_target = imported;
    first_target.source_entity_index = 200;
    first_target.authority = SourceEntityAuthority::Player;
    first_target.class = 3;
    first_target.model = 0;
    first_target.control_flags = 0;
    first_target.position = target_position;
    first_target.max_life = 10_000;
    first_target.life = 10_000;
    let mut second_target = first_target;
    second_target.source_entity_index = 201;
    let mut views = vec![resident_view, second_target, first_target];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    views.reverse();
    targeting.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        targeting_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let resident = targeting.dynamic_residents[usize::from(targeting_slot)].unwrap();
    assert_eq!(resident.action, 34);
    assert_eq!(
        resident.target_entity_index, 200,
        "equal-distance resident acquisition retains the ascending rebuilt-list row, not reversed host-view order"
    );
    assert_eq!(
        resident.entity_rng,
        next_rng16(next_rng16(next_rng16(targeting_seed)))
    );

    for (selector_seed, expected) in [
        (
            (0_u16..=u16::MAX)
                .find(|seed| next_rng16(*seed) % 20 == 10)
                .unwrap(),
            (
                ARCHER_ATTACK_RENDER_INDEX_B,
                ARCHER_ATTACK_BASE_TMAP_B,
                ARCHER_ATTACK_LOGICAL_HEIGHT_B,
            ),
        ),
        (
            (0_u16..=u16::MAX)
                .find(|seed| next_rng16(*seed) % 20 == 11)
                .unwrap(),
            (
                ARCHER_ATTACK_RENDER_INDEX_A,
                ARCHER_ATTACK_BASE_TMAP_A,
                ARCHER_LOGICAL_HEIGHT,
            ),
        ),
    ] {
        let mut selector = template.session(10_000, 1_000);
        selector.arena.pool = Level1SourcePool::from_free_stack(&[730]).unwrap();
        let slot = selector
            .spawn_house_resident(position, 4, 33, 152)
            .unwrap()
            .unwrap();
        {
            let resident = selector.dynamic_residents[usize::from(slot)]
                .as_mut()
                .unwrap();
            resident.entity_rng = selector_seed;
            resident.pending_damage = 0;
        }
        selector.begin_source_turn_at(player.position);
        let views = selector.source_entity_views(&player, &[]);
        selector.dispatch_source_slot_with_views_and_look(
            &FlatWorld, &player, &views, slot, false, false, None, 0, 0,
        );
        let resident = selector.dynamic_residents[usize::from(slot)].unwrap();
        assert_eq!(
            (
                resident.render_parameter_index,
                resident.base_tmap,
                resident.logical_height,
            ),
            expected
        );
        assert_eq!(resident.entity_rng, next_rng16(selector_seed));
    }

    // The house target branch produces the transaction effect and exact
    // action-36/internal-flag pair; the native effect sink owns the house
    // increment and resident disable atomically.
    let mut house_entry = template.session(10_000, 1_000);
    house_entry.arena.pool = Level1SourcePool::from_free_stack(&[740]).unwrap();
    let house_entry_slot = house_entry
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = house_entry.dynamic_residents[usize::from(house_entry_slot)]
            .as_mut()
            .unwrap();
        resident.target_entity_index = 100;
        resident.phase = ARCHER_DECISION_CADENCE;
        resident.actual_speed = 0;
    }
    house_entry.begin_source_turn_at(player.position);
    let mut house_view = imported;
    house_view.source_entity_index = 100;
    house_view.position = position;
    let mut views = vec![
        house_view,
        resident_source_view(&house_entry, &player, house_entry_slot),
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    let effects = house_entry.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        house_entry_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [
            SettlementEffect::SyncResidentProjection {
                source_entity_index,
                active: true,
                ..
            },
            SettlementEffect::TryEnterResident {
                resident_source_entity_index,
                house_source_entity_index: 100,
            },
        ] if *source_entity_index == house_entry_slot
            && *resident_source_entity_index == house_entry_slot
    ));
    let resident = house_entry.dynamic_residents[usize::from(house_entry_slot)].unwrap();
    assert_eq!((resident.action, resident.reset_counter), (36, 1));
    let views = house_entry.source_entity_views(&player, &[]);
    let effects = house_entry.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        house_entry_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        effects,
        [SettlementEffect::DisableSourceSlot {
            source_entity_index: house_entry_slot,
        }]
    );

    // Action 35 uses the turn-start source list for partner state while
    // applying hit alerts immediately to production residents.
    let mut linked = template.session(10_000, 1_000);
    linked.arena.pool = Level1SourcePool::from_free_stack(&[751, 750]).unwrap();
    let follower_slot = linked
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    let peer_slot = linked
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let follower = linked.dynamic_residents[usize::from(follower_slot)]
            .as_mut()
            .unwrap();
        follower.action = 35;
        follower.linked_entity_index = peer_slot;
        follower.phase = 1;
        follower.pending_damage = 7;
        follower.pending_attacker = 152;
        follower.actual_speed = 0;
        let peer = linked.dynamic_residents[usize::from(peer_slot)]
            .as_mut()
            .unwrap();
        peer.phase = ARCHER_DECISION_CADENCE - 1;
        peer.actual_speed = 0;
    }
    linked.begin_source_turn_at(player.position);
    let turn_start = linked.source_entity_views(&player, &[]);
    linked.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        follower_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let follower = linked.dynamic_residents[usize::from(follower_slot)].unwrap();
    let peer = linked.dynamic_residents[usize::from(peer_slot)].unwrap();
    assert_eq!(
        (
            follower.life,
            follower.pending_damage,
            follower.pending_attacker,
            follower.current_attacker,
            follower.action,
            follower.target_entity_index,
            follower.linked_entity_index,
        ),
        (993, 7, 0, 152, 34, 152, 0)
    );
    assert_eq!((peer.action, peer.target_entity_index), (34, 152));
    let peer_phase = peer.phase;
    linked.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        peer_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        linked.dynamic_residents[usize::from(peer_slot)]
            .unwrap()
            .phase,
        peer_phase.wrapping_add(1),
        "higher-slot alerted peers dispatch their new action in the same turn"
    );
    {
        let follower = linked.dynamic_residents[usize::from(follower_slot)]
            .as_mut()
            .unwrap();
        follower.action = 35;
        follower.linked_entity_index = peer_slot;
        follower.phase = ARCHER_DECISION_CADENCE;
        follower.pending_attacker = 0;
        follower.actual_speed = 0;
        let peer = linked.dynamic_residents[usize::from(peer_slot)]
            .as_mut()
            .unwrap();
        peer.action = 33;
        peer.actual_speed = 30_000;
        peer.maximum_speed = 10_000;
    }
    linked.refresh_source_turn_entity(&player, peer_slot, None);
    let views = linked.source_entity_views(&player, &[]);
    linked.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        follower_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let follower = linked.dynamic_residents[usize::from(follower_slot)].unwrap();
    assert_eq!(
        (
            follower.action,
            follower.linked_entity_index,
            follower.actual_speed,
        ),
        (35, peer_slot, 30_000_i16.wrapping_add(10_000)),
        "action 35 uses the exact wrapping sum of an action-33 peer's actual and maximum speeds"
    );
    {
        let follower = linked.dynamic_residents[usize::from(follower_slot)]
            .as_mut()
            .unwrap();
        follower.action = 35;
        follower.linked_entity_index = peer_slot;
        follower.phase = ARCHER_DECISION_CADENCE;
        follower.pending_attacker = 0;
        follower.actual_speed = 0;
        let peer = linked.dynamic_residents[usize::from(peer_slot)]
            .as_mut()
            .unwrap();
        peer.action = 34;
        peer.target_entity_index = 152;
    }
    linked.refresh_source_turn_entity(&player, peer_slot, None);
    let views = linked.source_entity_views(&player, &[]);
    linked.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        follower_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let follower = linked.dynamic_residents[usize::from(follower_slot)].unwrap();
    assert_eq!(
        (
            follower.action,
            follower.target_entity_index,
            follower.linked_entity_index,
        ),
        (34, 152, 0),
        "action 35 copies an action-34 peer target on the exact 30-tick boundary"
    );

    let mut lower_alert = template.session(10_000, 1_000);
    lower_alert.arena.pool = Level1SourcePool::from_free_stack(&[761, 760]).unwrap();
    let lower_peer = lower_alert
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    let higher_follower = lower_alert
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let peer = lower_alert.dynamic_residents[usize::from(lower_peer)]
            .as_mut()
            .unwrap();
        peer.phase = 1;
        peer.actual_speed = 0;
        let follower = lower_alert.dynamic_residents[usize::from(higher_follower)]
            .as_mut()
            .unwrap();
        follower.action = 35;
        follower.linked_entity_index = lower_peer;
        follower.phase = 1;
        follower.pending_damage = 7;
        follower.pending_attacker = 152;
        follower.actual_speed = 0;
    }
    lower_alert.begin_source_turn_at(player.position);
    let turn_start = lower_alert.source_entity_views(&player, &[]);
    lower_alert.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        lower_peer,
        false,
        false,
        None,
        0,
        0,
    );
    let lower_phase = lower_alert.dynamic_residents[usize::from(lower_peer)]
        .unwrap()
        .phase;
    lower_alert.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &turn_start,
        higher_follower,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        (
            lower_alert.dynamic_residents[usize::from(lower_peer)]
                .unwrap()
                .action,
            lower_alert.dynamic_residents[usize::from(lower_peer)]
                .unwrap()
                .phase,
        ),
        (34, lower_phase),
        "lower-slot alert mutation defers its new action until the next turn"
    );

    // Action 34 allocates the shared class-9/model-13 arrow. Its first
    // dispatch consumes one global draw for sound before applying mailbox
    // damage at the arrow's current (not predicted) position.
    let attack_player = FlightState {
        entity_index: 152,
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 0,
        },
        ..FlightState::default()
    };
    let mut attack = template.session(10_000, 1_000);
    attack.arena.pool = Level1SourcePool::from_free_stack(&[771, 770]).unwrap();
    attack.arena.slots[usize::from(attack_player.entity_index)].active = true;
    attack.arena.slots[usize::from(attack_player.entity_index)].class = 3;
    attack.arena.slots[usize::from(attack_player.entity_index)].model = 0;
    let attacker_slot = attack
        .spawn_house_resident(attack_player.position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = attack.dynamic_residents[usize::from(attacker_slot)]
            .as_mut()
            .unwrap();
        resident.action = 34;
        resident.phase = ARCHER_DECISION_CADENCE;
        resident.target_entity_index = attack_player.entity_index;
        resident.actual_speed = 0;
        enter_dynamic_archer_attack_pose(resident);
    }
    attack.begin_source_turn_at(attack_player.position);
    attack
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: attack_player.entity_index,
            active: true,
            x: attack_player.position.x,
            y: attack_player.position.y,
        })
        .unwrap();
    let global_before_arrow = attack.global_rng();
    let mut attack_target = imported;
    attack_target.source_entity_index = attack_player.entity_index;
    attack_target.authority = SourceEntityAuthority::Player;
    attack_target.class = 3;
    attack_target.model = 0;
    attack_target.position = attack_player.position;
    attack_target.max_life = 10_000;
    attack_target.life = 10_000;
    attack_target.control_flags = 0;
    let mut views = vec![
        resident_source_view(&attack, &attack_player, attacker_slot),
        attack_target,
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    let effects = attack.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &attack_player,
        &views,
        attacker_slot,
        false,
        false,
        None,
        0,
        0,
    );
    for effect in effects {
        attack.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(attack.player_archer_target_ticks(), 200);
    let arrow = attack
        .projectiles()
        .iter()
        .find_map(|projectile| match projectile {
            Level1Projectile::ArcherArrow(arrow) => Some(*arrow),
            _ => None,
        })
        .expect("resident action 34 arrow");
    assert_eq!(
        (
            arrow.source_entity_index,
            arrow.owner_entity_index,
            arrow.target_entity_index,
            arrow.speed,
            arrow.life_ticks,
            arrow.payload,
        ),
        (
            771,
            attacker_slot,
            attack_player.entity_index,
            ARCHER_ARROW_SPEED,
            ARCHER_ARROW_LIFETIME_TICKS,
            ARCHER_ARROW_PAYLOAD,
        )
    );
    let mut second_dispatch = attack.clone();
    let Level1Projectile::ArcherArrow(second_arrow) = second_dispatch
        .projectiles
        .iter_mut()
        .find(|projectile| projectile.id() == arrow.id)
        .unwrap()
    else {
        unreachable!()
    };
    second_arrow.sound_initialized = true;
    second_dispatch.clear_global_rng_trace();
    second_dispatch.dispatch_source_slot(
        &FlatWorld,
        &attack_player,
        arrow.source_entity_index,
        false,
        false,
        None,
    );
    assert!(second_dispatch.global_rng_trace().is_empty());

    attack.clear_global_rng_trace();
    attack.dispatch_source_slot(
        &FlatWorld,
        &attack_player,
        arrow.source_entity_index,
        false,
        false,
        None,
    );
    let expected_sound_rng = next_rng32(global_before_arrow);
    assert!(matches!(
        attack.global_rng_trace(),
        [GlobalRngTraceEntry {
            source_slot,
            site: GlobalRngSite::ArcherArrowSound,
            before,
            after,
            ..
        }] if *source_slot == arrow.source_entity_index
            && *before == global_before_arrow
            && *after == expected_sound_rng
    ));
    assert!(attack.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::ArcherArrowSound {
            projectile_id,
            sound_id,
            source_entity_index,
            random_state,
            ..
        } if *projectile_id == arrow.id
            && *sound_id == 33 + (expected_sound_rng & 1) as u16
            && *source_entity_index == arrow.source_entity_index
            && *random_state == expected_sound_rng
    )));
    assert_eq!(attack.global_rng(), expected_sound_rng);
    assert_eq!(attack.player_pending_damage, ARCHER_ARROW_PAYLOAD);
    assert_eq!(attack.player_pending_attacker, attacker_slot);
    assert!(matches!(
        attack
            .projectiles()
            .iter()
            .find(|projectile| projectile.id() == arrow.id),
        Some(Level1Projectile::ArcherArrow(projectile)) if !projectile.active
    ));
    let boundary_origin = Position::default();
    assert!(source_entities_overlap(
        boundary_origin,
        ARCHER_ARROW_COLLISION_HALF_WIDTH,
        ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
        ARCHER_ARROW_COLLISION_HALF_HEIGHT,
        Position {
            x: (PLAYER_COLLISION_HALF_WIDTH - 1).cast_unsigned(),
            ..boundary_origin
        },
        PLAYER_COLLISION_HALF_WIDTH,
        ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
        PLAYER_COLLISION_HALF_HEIGHT,
    ));
    assert!(!source_entities_overlap(
        boundary_origin,
        ARCHER_ARROW_COLLISION_HALF_WIDTH,
        ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
        ARCHER_ARROW_COLLISION_HALF_HEIGHT,
        Position {
            x: PLAYER_COLLISION_HALF_WIDTH.cast_unsigned(),
            ..boundary_origin
        },
        PLAYER_COLLISION_HALF_WIDTH,
        ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
        PLAYER_COLLISION_HALF_HEIGHT,
    ));

    let mut exhausted_attack = template.session(10_000, 1_000);
    exhausted_attack.arena.pool = Level1SourcePool::from_free_stack(&[780]).unwrap();
    let exhausted_slot = exhausted_attack
        .spawn_house_resident(attack_player.position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = exhausted_attack.dynamic_residents[usize::from(exhausted_slot)]
            .as_mut()
            .unwrap();
        resident.action = 34;
        resident.phase = ARCHER_DECISION_CADENCE;
        resident.target_entity_index = attack_player.entity_index;
        resident.actual_speed = 0;
    }
    exhausted_attack.begin_source_turn_at(attack_player.position);
    assert!(
        exhausted_attack.archers_present_at_turn_start,
        "a surviving house-spawned Archer participates in the live census"
    );
    let exhausted_global = exhausted_attack.global_rng();
    let mut views = vec![
        resident_source_view(&exhausted_attack, &attack_player, exhausted_slot),
        attack_target,
    ];
    views.sort_unstable_by_key(|view| view.source_entity_index);
    exhausted_attack.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &attack_player,
        &views,
        exhausted_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(exhausted_attack.projectiles().is_empty());
    assert_eq!(exhausted_attack.player_archer_target_ticks(), 200);
    assert_eq!(exhausted_attack.global_rng(), exhausted_global);

    // Actions 36/37 stage death, advance entity RNG even under allocation
    // exhaustion, emit mana/death presentation, unlink immediately, and
    // reclaim the resident only at the next turn boundary.
    let mut death = template.session(10_000, 1_000);
    death.arena.pool = Level1SourcePool::from_free_stack(&[793, 792, 791, 790]).unwrap();
    death.arena.slots[usize::from(player.entity_index)].active = true;
    death.arena.slots[usize::from(player.entity_index)].class = 3;
    death.arena.slots[usize::from(player.entity_index)].model = 0;
    let death_slot = death
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = death.dynamic_residents[usize::from(death_slot)]
            .as_mut()
            .unwrap();
        resident.action = 36;
        resident.reset_counter = 0;
        resident.life = -1;
        resident.owner_entity_index = 152;
    }
    death.begin_source_turn_at(player.position);
    assert!(
        !death.archers_present_at_turn_start,
        "negative-life residents do not hold the later Archer-extinction gate"
    );
    let views = death.source_entity_views(&player, &[]);
    let effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    for effect in effects {
        death.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(
        death.dynamic_residents[usize::from(death_slot)]
            .unwrap()
            .action,
        37
    );
    {
        let resident = death.dynamic_residents[usize::from(death_slot)]
            .as_mut()
            .unwrap();
        resident.phase = 7;
    }
    let views = death.source_entity_views(&player, &[]);
    let effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::SyncResidentProjection { active: true, .. }]
    ));
    assert!(death.mana_spheres().is_empty());
    assert!(death.death_bursts().is_empty());
    assert_eq!(
        death.dynamic_residents[usize::from(death_slot)]
            .unwrap()
            .phase,
        8
    );
    let death_rng = death.dynamic_residents[usize::from(death_slot)]
        .unwrap()
        .entity_rng;
    let views = death.source_entity_views(&player, &[]);
    let effects = death.dispatch_source_slot_with_views_and_look(
        &FlatWorld, &player, &views, death_slot, false, false, None, 0, 0,
    );
    assert_eq!(
        effects,
        [SettlementEffect::DisableSourceSlot {
            source_entity_index: death_slot,
        }]
    );
    for effect in effects {
        death.apply_local_source_effect(effect).unwrap();
    }
    assert_eq!(
        death.dynamic_residents[usize::from(death_slot)]
            .unwrap()
            .entity_rng,
        next_rng16(death_rng)
    );
    assert!(death.mana_spheres().iter().any(|sphere| {
        sphere.mana == ARCHER_LIFE / 2 && sphere.owner_entity_index == player.entity_index
    }));
    assert_eq!(death.death_bursts().len(), 1);
    assert!(!death.resident_projection_is_linked(death_slot));
    assert!(matches!(
        death.arena.pool.occupant(death_slot),
        Some(SourceOccupant::Resident { .. })
    ));
    death.begin_source_turn_at(player.position);
    assert!(death.dynamic_residents[usize::from(death_slot)].is_none());
    assert_eq!(death.arena.pool.occupant(death_slot), None);

    let mut exhausted_death = template.session(10_000, 1_000);
    exhausted_death.arena.pool = Level1SourcePool::from_free_stack(&[800]).unwrap();
    let exhausted_death_slot = exhausted_death
        .spawn_house_resident(position, 4, 33, 0)
        .unwrap()
        .unwrap();
    {
        let resident = exhausted_death.dynamic_residents[usize::from(exhausted_death_slot)]
            .as_mut()
            .unwrap();
        resident.action = 37;
        resident.phase = 0;
        resident.life = -1;
    }
    exhausted_death.begin_source_turn_at(player.position);
    let exhausted_death_rng = exhausted_death.dynamic_residents[usize::from(exhausted_death_slot)]
        .unwrap()
        .entity_rng;
    let views = exhausted_death.source_entity_views(&player, &[]);
    let effects = exhausted_death.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &views,
        exhausted_death_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(matches!(
        effects.as_slice(),
        [SettlementEffect::DisableSourceSlot { .. }]
    ));
    assert_eq!(
        exhausted_death.dynamic_residents[usize::from(exhausted_death_slot)]
            .unwrap()
            .entity_rng,
        next_rng16(exhausted_death_rng)
    );
    assert!(exhausted_death.mana_spheres().is_empty());
    assert!(exhausted_death.death_bursts().is_empty());
}

#[test]
fn required_resident_observation_mask_starts_nonzero_and_only_real_dispatch_observes_bits() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        ..FlightState::default()
    };
    let fresh = template.session(10_000, 1_000);
    assert_eq!(fresh.required_resident_behavior_mask(), 0x0f);
    assert_eq!(fresh.observed_resident_behavior_mask(), 0);
    assert_eq!(fresh.remaining_resident_behavior_mask(), 0x0f);

    for (slot, model, action, expected_bit) in [
        (600, 4, 33, RESIDENT_ARCHER_OBSERVATION),
        (601, 12, 97, RESIDENT_BUILDER_OBSERVATION),
        (602, 13, 105, RESIDENT_VILLAGER_OBSERVATION),
        (603, 14, 113, RESIDENT_TRADER_OBSERVATION),
    ] {
        let mut mission = template.session(10_000, 1_000);
        mission.arena.pool = Level1SourcePool::from_free_stack(&[slot]).unwrap();
        let resident_slot = mission
            .spawn_house_resident(player.position, model, action, 0)
            .unwrap()
            .unwrap();
        assert_eq!(resident_slot, slot);
        assert_eq!(mission.observed_resident_behavior_mask(), 0);
        mission.begin_source_turn_at(player.position);
        let views = mission.source_entity_views(&player, &[]);
        let _ = mission.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            resident_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(mission.observed_resident_behavior_mask(), expected_bit);
        assert_eq!(
            mission.remaining_resident_behavior_mask(),
            REQUIRED_RESIDENT_BEHAVIOR_MASK & !expected_bit
        );
        assert_ne!(mission.resident_behavior_observation_digest_v1(), 0);
    }
}

#[test]
fn house_resident_allocation_exhaustion_and_unknown_pairs_are_explicit() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    let before = mission.source_arena_hash_v1();
    assert_eq!(
        mission
            .spawn_house_resident(Position::default(), 4, 33, 152)
            .unwrap(),
        None
    );
    assert_eq!(mission.source_arena_hash_v1(), before);
    assert!(
        mission
            .spawn_house_resident(Position::default(), 99, 99, 152)
            .unwrap_err()
            .contains("unsupported house resident")
    );
}

#[test]
fn action_51_overlap_uses_wrapped_i16_delta_and_promoted_extent_sums() {
    let first = Position {
        x: 0x7fff,
        y: 10,
        z: i16::MIN,
    };
    let wrapped_neighbour = Position {
        x: 0x8000,
        y: 10,
        z: i16::MAX,
    };
    assert!(source_entities_overlap_xy(
        first,
        20_000,
        1,
        wrapped_neighbour,
        20_000,
        1,
    ));
    assert!(
        source_entities_overlap_xy(
            Position { x: 0, y: 0, z: 0 },
            20_000,
            1,
            Position {
                x: 39_999,
                y: 0,
                z: 30_000,
            },
            20_000,
            1,
        ),
        "C integer promotion keeps the 40,000 extent sum instead of wrapping i16"
    );
    assert!(source_entities_overlap_xy(
        Position { x: 0, y: 0, z: 0 },
        20_000,
        1,
        Position {
            x: 40_000,
            y: 0,
            z: -30_000,
        },
        20_000,
        1,
    ));
    assert!(!source_entities_overlap_xy(
        Position { x: 0, y: 0, z: 0 },
        100,
        1,
        Position { x: 200, y: 0, z: 0 },
        100,
        1,
    ));
}

#[test]
fn action_51_first_pass_walks_raw_tiles_and_chains_with_exact_class_5_truth_table() {
    for model in 0..=u8::MAX {
        assert_eq!(
            house_construction_kills_class_5(model),
            !matches!(model, 6 | 8 | 10 | 16 | 22 | 23 | 27),
            "class-5 protection mismatch for model {model}"
        );
    }

    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    let configure =
        |mission: &mut Level1MissionState, slot: u16, class: u8, model: u8, action: u8, id: u16| {
            let index = usize::from(slot);
            mission.arena.slots[index] = SourceSlot {
                index: slot,
                active: true,
                class,
                model,
                action,
                phase: 0,
                entity_rng: slot,
                control_flags: 8,
            };
            mission.arena.ids[index] = id;
            mission.arena.lives[index] = 100;
            mission.arena.house_links[index] = [11, 12];
        };
    configure(&mut mission, 2, 9, 99, 0, 2);
    configure(&mut mission, 3, 2, 1, 6, 3);
    configure(&mut mission, 4, 5, 25, 200, 4);
    configure(&mut mission, 5, 5, 27, 0, 5);
    configure(&mut mission, 6, 5, 1, 0, 500);
    configure(&mut mission, 7, 5, 28, 0, 7);

    let mut chains = RenderableMapChains::empty();
    for slot in [6_u16, 5, 4, 3, 2] {
        chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: 10 << 8,
                y: 20 << 8,
            })
            .unwrap();
    }
    chains
        .sync_entity(RenderableMapSeed {
            entity_index: 7,
            active: true,
            x: 11 << 8,
            y: 20 << 8,
        })
        .unwrap();
    mission.set_reset_source_map_chains(chains);
    let raw_topology_before = mission.source_map_chains().canonical_topology_bytes();
    let footprint = CastleBuildFootprint::from_owner_cells(9, 2, 1, &[0xff, 0xff, 1, 1]).unwrap();
    mission.apply_house_construction_first_pass(
        &[],
        20,
        500,
        Position {
            x: (10 << 8) + 200,
            y: 20 << 8,
            z: 0,
        },
        &footprint,
    );

    assert_eq!(
        mission.house_construction_effects(),
        [
            HouseConstructionSourceEffect::DrawingDisabled {
                house_entity_index: 20,
                tile: u16::from_le_bytes([10, 20]),
                source_entity_index: 3,
            },
            HouseConstructionSourceEffect::ActorKilledAndLinked {
                house_entity_index: 20,
                house_source_id: 500,
                tile: u16::from_le_bytes([10, 20]),
                source_entity_index: 4,
            },
            HouseConstructionSourceEffect::ActorKilledAndLinked {
                house_entity_index: 20,
                house_source_id: 500,
                tile: u16::from_le_bytes([11, 20]),
                source_entity_index: 7,
            },
        ]
    );
    assert_eq!(
        mission.arena.slots[3].control_flags,
        8 | SOURCE_DISABLED_FLAG
    );
    assert_eq!(mission.arena.lives[4], -1, "model 25/action 200 is killed");
    assert_eq!(mission.arena.house_links[4], [500, 500]);
    assert_eq!(
        (mission.arena.lives[5], mission.arena.house_links[5]),
        (100, [11, 12])
    );
    assert_eq!(
        (mission.arena.lives[6], mission.arena.house_links[6]),
        (100, [11, 12])
    );
    assert_eq!(
        (mission.arena.lives[7], mission.arena.house_links[7]),
        (-1, [500, 500])
    );
    assert_eq!(
        mission.arena.map_chains.entity_chain(10, 20),
        [2, 3, 4, 5, 6],
        "sub_57390 never unlinks the current raw chain"
    );
    assert_eq!(
        mission.source_map_chains().canonical_topology_bytes(),
        raw_topology_before,
        "sub_57390 leaves every raw map head and old link unchanged"
    );
}

#[test]
fn action_51_completion_allocates_every_frozen_class_3_overlap_in_slot_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[901, 900]).unwrap();
    mission.begin_source_turn();
    let parent = |slot: u16, life: i32, active: bool| {
        let mut view = SourceEntityView::imported_record(SourceSlot {
            index: slot,
            active,
            class: 3,
            model: 1,
            action: 0,
            phase: 0,
            entity_rng: slot,
            control_flags: 8,
        });
        view.source_id = slot + 1_000;
        view.position = Position {
            x: 1_050,
            y: 2_050,
            z: slot.cast_signed(),
        };
        view.life = life;
        view.collision_half_width = 100;
        view.collision_half_depth = 100;
        view
    };
    let views = vec![
        parent(30, 1, true),
        parent(10, 0, true),
        parent(40, -1, true),
        parent(20, 1, false),
    ];
    for (slot, selector) in [(10_u16, 1_i16), (20, 2), (30, 3), (40, 4)] {
        let index = usize::from(slot);
        mission.arena.ids[index] = slot + 1_000;
        mission.arena.building_indices[index] = selector;
        mission.arena.axes[index] = Position {
            x: 20_000 + slot,
            y: 30_000 + slot,
            z: slot.cast_signed(),
        };
        mission.arena.class_3_action_states[index] = 9;
    }
    mission
        .apply_house_construction_completion(
            &views,
            77,
            Position {
                x: 1_000,
                y: 2_000,
                z: -9_000,
            },
            100,
            100,
            |selector| Some((selector.wrapping_add(1), selector.wrapping_add(2))),
        )
        .unwrap();

    let children = mission.house_completion_constructions();
    assert_eq!(
        children.len(),
        2,
        "completion effects: {:?}",
        mission.house_construction_effects()
    );
    assert_eq!(
        children
            .iter()
            .map(|child| (child.source_entity_index, child.parent_entity_index))
            .collect::<Vec<_>>(),
        [(900, 10), (901, 20)]
    );
    assert_eq!(
        (
            children[0].owner_entity_index,
            children[0].position,
            children[0].stage,
            children[0].collision_half_width,
            children[0].collision_half_depth,
            children[0].max_life,
            children[0].life,
            children[0].control_flags,
            children[0].constructor_latch,
            children[0].yaw,
            children[0].fov,
        ),
        (
            1_010,
            mission.arena.axes[10],
            1,
            castle_shift_for_tiles(2),
            castle_shift_for_tiles(3),
            0,
            0,
            1,
            1,
            0,
            256,
        )
    );
    assert_eq!(
        (
            mission.arena.slots[900].class,
            mission.arena.slots[900].model,
            mission.arena.slots[900].action,
            mission.arena.slots[900].phase,
            mission.arena.slots[900].control_flags,
            mission.arena.ids[900],
            mission.arena.building_indices[900],
        ),
        (10, 42, 44, 900_u16.to_le_bytes()[0], 1, 1_010, 0)
    );
    assert_eq!(
        (
            mission.arena.class_3_action_states[10],
            mission.arena.class_3_action_states[20],
            mission.arena.class_3_action_states[30],
            mission.arena.class_3_action_states[40],
        ),
        (4, 4, 9, 9),
        "successful parents commit word_0x2e=4; exhausted and ineligible parents do not"
    );
    assert!(matches!(
        mission.house_construction_effects(),
        [
            HouseConstructionSourceEffect::ConstructionAllocated {
                parent_entity_index: 10,
                source_entity_index: 900,
                ..
            },
            HouseConstructionSourceEffect::ConstructionAllocated {
                parent_entity_index: 20,
                source_entity_index: 901,
                ..
            },
            HouseConstructionSourceEffect::ConstructionAllocationFailed {
                parent_entity_index: 30,
                ..
            },
        ]
    ));
}

#[test]
fn fallback_completion_clears_later_house_seeker_list_heads() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    mission.arena.pool.replaceable[700] = true;
    mission.arena.pool.replaceable_stack.push(700);
    mission.arena.pool.raw_replaceable_cursor = 0;
    mission.begin_source_turn();
    let mut parent = SourceEntityView::imported_record(SourceSlot {
        index: 10,
        active: true,
        class: 3,
        model: 1,
        action: 0,
        phase: 0,
        entity_rng: 10,
        control_flags: 8,
    });
    parent.position = Position {
        x: 100,
        y: 100,
        z: 0,
    };
    parent.life = 1;
    parent.collision_half_width = 100;
    parent.collision_half_depth = 100;
    mission.arena.building_indices[10] = 1;
    mission.arena.axes[10] = Position {
        x: 300,
        y: 400,
        z: 5,
    };
    let views = [parent];
    mission
        .apply_house_construction_completion(
            &views,
            50,
            Position {
                x: 100,
                y: 100,
                z: 0,
            },
            100,
            100,
            |_| Some((2, 2)),
        )
        .unwrap();
    assert_eq!(mission.house_completion_constructions().len(), 1);

    let mut house = parent;
    house.source_entity_index = 60;
    house.class = 10;
    house.model = 45;
    let mut blocker = parent;
    blocker.source_entity_index = 61;
    blocker.class = 10;
    blocker.model = 42;
    assert!(Level1MissionState::house_action_51_blocked(
        &[house, blocker],
        60
    ));
    assert!(
        !mission.current_house_action_51_blocked(&[house, blocker], 60),
        "fallback allocation zeroes dword_38535 before the later house"
    );
    mission
        .apply_house_construction_completion(
            &views,
            51,
            Position {
                x: 100,
                y: 100,
                z: 0,
            },
            100,
            100,
            |_| Some((2, 2)),
        )
        .unwrap();
    assert_eq!(
        mission.house_completion_constructions().len(),
        1,
        "fallback also zeroes dword_38519 for later completion consumers"
    );
}

#[test]
fn action_51_revisits_replaced_later_slot_and_uses_zeroed_fields_for_second_fallback() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    for slot in [20_usize, 25] {
        mission.arena.pool.replaceable[slot] = true;
    }
    mission.arena.pool.replaceable_stack.extend([25, 20]);
    mission.arena.pool.raw_replaceable_cursor = 1;
    mission.begin_source_turn();

    let parent = |slot: u16, position: Position| {
        let mut view = SourceEntityView::imported_record(SourceSlot {
            index: slot,
            active: true,
            class: 3,
            model: 1,
            action: 0,
            phase: 0,
            entity_rng: slot,
            control_flags: 8,
        });
        view.source_id = 1_000 + slot;
        view.position = position;
        view.life = 1;
        view.collision_half_width = 20;
        view.collision_half_depth = 20;
        view
    };
    let overlap = Position {
        x: 1_000,
        y: 2_000,
        z: 0,
    };
    let views = [
        parent(10, overlap),
        parent(
            20,
            Position {
                x: 20_000,
                y: 30_000,
                z: 0,
            },
        ),
        parent(30, overlap),
    ];
    let replacement_position = views[1].position;
    let replacement_q_position = Position {
        x: 9_000,
        y: 11_000,
        z: 0,
    };
    mission
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: 20,
            active: true,
            x: replacement_position.x,
            y: replacement_position.y,
        })
        .unwrap();
    mission
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: 25,
            active: true,
            x: replacement_q_position.x,
            y: replacement_q_position.y,
        })
        .unwrap();
    assert_eq!(
        mission.arena.map_chains.entity_chain(
            replacement_position.x.to_be_bytes()[0],
            replacement_position.y.to_be_bytes()[0],
        ),
        [20]
    );
    for slot in [10_u16, 20, 25, 30] {
        let index = usize::from(slot);
        mission.arena.ids[index] = 1_000 + slot;
        mission.arena.building_indices[index] = 1;
        mission.arena.axes[index] = overlap;
        mission.arena.class_3_action_states[index] = 9;
    }

    mission
        .apply_house_construction_completion(&views, 77, overlap, 40, 40, |_| Some((2, 2)))
        .unwrap();

    assert_eq!(
        mission
            .house_completion_constructions()
            .iter()
            .map(|child| (child.source_entity_index, child.parent_entity_index))
            .collect::<Vec<_>>(),
        [(20, 10), (25, 20)],
        "the live replacement is revisited and creates from its zeroed source fields"
    );
    assert!(matches!(
        mission.house_construction_effects(),
        [
            HouseConstructionSourceEffect::ConstructionAllocated {
                parent_entity_index: 10,
                source_entity_index: 20,
                ..
            },
            HouseConstructionSourceEffect::ConstructionAllocated {
                parent_entity_index: 20,
                source_entity_index: 25,
                ..
            }
        ]
    ));
    assert_eq!(
        (
            mission.arena.class_3_action_states[10],
            mission.arena.class_3_action_states[20],
            mission.arena.class_3_action_states[25],
            mission.arena.class_3_action_states[30],
        ),
        (4, 4, 0, 9),
        "the live replacement becomes the second parent and its zero next link prevents slot 30 from being visited"
    );
    assert_eq!(
        mission.arena.slots[20].class, 10,
        "the retry at slot 20 observes the new model-42 row, not the frozen class-3 geometry"
    );
    assert!(
        mission
            .arena
            .map_chains
            .entity_chain(
                replacement_position.x.to_be_bytes()[0],
                replacement_position.y.to_be_bytes()[0],
            )
            .is_empty(),
        "fallback NewEvent unlinks the replaced row from its old raw tile"
    );
    assert!(
        !mission
            .arena
            .map_chains
            .linked_entity_indices()
            .contains(&20),
        "the model-42 subtype constructor does not reinsert the fallback row"
    );
    assert!(
        mission
            .arena
            .map_chains
            .entity_chain(
                replacement_q_position.x.to_be_bytes()[0],
                replacement_q_position.y.to_be_bytes()[0],
            )
            .is_empty()
            && !mission
                .arena
                .map_chains
                .linked_entity_indices()
                .contains(&25),
        "the second replacement commits its own exact raw unlink"
    );
    let second = mission
        .house_completion_constructions()
        .iter()
        .find(|child| child.source_entity_index == 25)
        .expect("second fallback child");
    assert_eq!(
        (
            second.position,
            second.stage,
            second.owner_entity_index,
            second.parent_entity_index,
            mission.arena.axes[25],
            mission.arena.building_indices[25],
        ),
        (Position::default(), 0, 1_010, 20, Position::default(), 0),
        "the second constructor/tail reads the first child's live zeroed axis and selector"
    );
    assert!(!mission.current_house_action_51_blocked(&[], 77));
}

#[test]
fn action_51_fallback_replacing_current_parent_observes_post_memset_alias() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    mission.arena.pool.replaceable[10] = true;
    mission.arena.pool.replaceable_stack.push(10);
    mission.arena.pool.raw_replaceable_cursor = 0;
    mission.begin_source_turn();

    let poisoned_axis = Position {
        x: 7_000,
        y: 8_000,
        z: 90,
    };
    let mut parent = SourceEntityView::imported_record(SourceSlot {
        index: 10,
        active: true,
        class: 3,
        model: 1,
        action: 0,
        phase: 0,
        entity_rng: 10,
        control_flags: 8,
    });
    parent.source_id = 777;
    parent.position = poisoned_axis;
    parent.life = 1;
    parent.collision_half_width = 20;
    parent.collision_half_depth = 20;
    let mut later = parent;
    later.source_entity_index = 30;
    later.position.x = later.position.x.wrapping_add(20_000);
    let views = [parent, later];

    mission.arena.ids[10] = 777;
    mission.arena.building_indices[10] = 9;
    mission.arena.axes[10] = poisoned_axis;
    mission.arena.class_3_action_states[10] = 9;
    mission.arena.class_3_action_states[30] = 7;

    mission
        .apply_house_construction_completion(&views, 77, poisoned_axis, 40, 40, |selector| {
            match selector {
                0 => Some((1, 1)),
                9 => Some((4, 3)),
                _ => None,
            }
        })
        .unwrap();

    let child = mission
        .house_completion_constructions()
        .iter()
        .find(|child| child.source_entity_index == 10)
        .copied()
        .expect("current parent is replaced by its own model-42 child");
    assert_eq!(
        child.position,
        Position::default(),
        "the aliased constructor position is read only after NewEvent memset"
    );
    assert_eq!(
        (
            child.stage,
            child.owner_entity_index,
            child.parent_entity_index,
            child.collision_half_width,
            child.collision_half_depth,
        ),
        (
            0,
            10,
            10,
            castle_shift_for_tiles(1),
            castle_shift_for_tiles(1)
        )
    );
    assert_eq!(
        (
            mission.arena.ids[10],
            mission.arena.building_indices[10],
            mission.arena.axes[10],
            mission.arena.class_3_action_states[10],
            mission.arena.class_3_action_states[30],
        ),
        (10, 0, Position::default(), 4, 7)
    );
    assert_eq!(mission.house_construction_effects().len(), 1);
}

#[test]
fn fallback_new_event_clears_all_34_heads_without_rewriting_other_next_links() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    mission.arena.pool.replaceable[900] = true;
    mission.arena.pool.replaceable_stack.push(900);
    mission.arena.pool.raw_replaceable_cursor = 0;
    mission.begin_source_turn();

    let mut views = Vec::new();
    let make_view = |slot: u16, class: u8, model: u8, position: Position| {
        let mut view = SourceEntityView::imported_record(SourceSlot {
            index: slot,
            active: true,
            class,
            model,
            action: 0,
            phase: 0,
            entity_rng: slot,
            control_flags: 8,
        });
        view.source_id = slot;
        view.position = position;
        view.life = 1;
        view.collision_half_width = 20;
        view.collision_half_depth = 20;
        view
    };
    let overlap = Position {
        x: 1_000,
        y: 2_000,
        z: 0,
    };
    views.push(make_view(10, 3, 1, overlap));
    views.push(make_view(
        20,
        3,
        1,
        Position {
            x: 20_000,
            y: 30_000,
            z: 0,
        },
    ));
    for model in 0_u8..29 {
        views.push(make_view(100 + u16::from(model), 5, model, overlap));
    }
    views.push(make_view(200, 9, 1, overlap));
    views.push(make_view(201, 10, 39, overlap));
    views.push(make_view(202, 10, 45, overlap));
    views.push(make_view(203, 10, 42, overlap));

    mission.arena.targeting = Level1MissionState::targeting_source_lists_from_views(&views);
    mission.targeting_source_views = Arc::new(views.clone());
    mission.targeting_imported_lists_sampled = true;
    assert!(
        mission
            .arena
            .targeting
            .all_heads()
            .iter()
            .all(|head| *head != 0),
        "every model head and all five standalone heads are populated"
    );
    assert_eq!(mission.arena.targeting.class_9().collect::<Vec<_>>(), [200]);
    let next_before = mission.arena.targeting.next.clone();
    mission.arena.building_indices[10] = 1;
    mission.arena.axes[10] = overlap;
    mission.arena.building_indices[20] = 1;
    mission.arena.axes[20] = views[1].position;

    mission
        .apply_house_construction_completion(&views, 77, overlap, 40, 40, |_| Some((2, 2)))
        .unwrap();

    assert_eq!(mission.arena.targeting.all_heads(), [0; 34]);
    for source_slot in 1_u16..ENTITY_POOL_SIZE as u16 {
        if source_slot != 900 {
            assert_eq!(
                mission.arena.targeting.next[usize::from(source_slot)],
                next_before[usize::from(source_slot)],
                "fallback head clear must not rewrite non-replacement next_0 for slot {source_slot}"
            );
        }
    }
    assert_eq!(mission.arena.targeting.next[900], 0);
    let effects_after_first = mission.house_construction_effects().to_vec();
    mission
        .apply_house_construction_completion(&views, 77, overlap, 40, 40, |_| Some((2, 2)))
        .unwrap();
    assert_eq!(mission.house_construction_effects(), effects_after_first);
    assert!(!mission.current_house_action_51_blocked(&views, 77));
}

#[test]
fn fallback_new_event_splices_raw_head_middle_tail_singleton_and_unlinked_rows() {
    #[derive(Clone, Copy)]
    enum Case {
        Head,
        Middle,
        Tail,
        Singleton,
        Unlinked,
    }

    let raw_position = Position {
        x: 0x3400,
        y: 0x1200,
        z: 0,
    };
    let poisoned_axis = Position {
        x: 0x5600,
        y: 0x7800,
        z: 99,
    };
    let tile = u16::from_le_bytes([0x34, 0x12]);
    for case in [
        Case::Head,
        Case::Middle,
        Case::Tail,
        Case::Singleton,
        Case::Unlinked,
    ] {
        let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
        let mut mission = template.session(10_000, 2_000);
        mission.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
        mission.arena.pool.replaceable[50] = true;
        mission.arena.pool.replaceable_stack.push(50);
        mission.arena.pool.raw_replaceable_cursor = 0;
        mission.arena.map_chains = RenderableMapChains::empty();

        let mut insert = |source_slot| {
            mission
                .arena
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: raw_position.x,
                    y: raw_position.y,
                })
                .unwrap();
        };
        match case {
            Case::Head => {
                insert(60);
                insert(50);
            }
            Case::Middle => {
                insert(60);
                insert(50);
                insert(40);
            }
            Case::Tail => {
                insert(50);
                insert(40);
            }
            Case::Singleton => insert(50),
            Case::Unlinked => {
                insert(60);
                insert(40);
                mission
                    .arena
                    .map_chains
                    .sync_entity(RenderableMapSeed {
                        entity_index: 50,
                        active: false,
                        x: raw_position.x,
                        y: raw_position.y,
                    })
                    .unwrap();
            }
        }
        mission.arena.axes[50] = poisoned_axis;

        let allocation = mission
            .allocate_new_event_slot(SourceOccupant::CastleConstruction(1))
            .expect("replacement NewEvent");
        assert_eq!(
            allocation,
            SourceAllocation {
                slot: 50,
                kind: SourceAllocationKind::Replacement,
            }
        );
        bind_dynamic_source_record(
            &mut mission.arena.slots,
            50,
            SourceOccupant::CastleConstruction(1),
            mission.global_rng,
        );
        mission.arena.slots[50].phase = 50;
        mission.arena.slots[50].control_flags = 1;

        let expected_chain: &[u16] = match case {
            Case::Head => &[60],
            Case::Middle => &[40, 60],
            Case::Tail => &[40],
            Case::Singleton => &[],
            Case::Unlinked => &[40, 60],
        };
        assert_eq!(
            mission.arena.map_chains.entity_chain(0x34, 0x12),
            expected_chain,
            "exact raw chain after {} replacement",
            match case {
                Case::Head => "head",
                Case::Middle => "middle",
                Case::Tail => "tail",
                Case::Singleton => "singleton",
                Case::Unlinked => "unlinked",
            }
        );
        assert_eq!(
            mission.arena.map_chains.tile_head(tile),
            expected_chain.first().copied().unwrap_or(0)
        );
        assert_eq!(
            (
                mission.arena.map_chains.old_map_entity(50),
                mission.arena.map_chains.next_entity(50),
                mission.arena.map_chains.is_linked(50),
            ),
            (0, 0, false),
            "the replaced row is memset and model 42 remains raw-unlinked"
        );
        if matches!(case, Case::Middle | Case::Unlinked) {
            assert_eq!(mission.arena.map_chains.old_map_entity(40), 60);
            assert_eq!(mission.arena.map_chains.next_entity(60), 40);
        }
        assert_eq!(mission.arena.axes[50], Position::default());
        assert_eq!(
            mission
                .arena
                .map_chains
                .tile_head(u16::from_le_bytes([0x56, 0x78])),
            0,
            "SetMapEntity uses raw membership, never axis_0x9A"
        );
    }
}

#[test]
fn action_51_new_event_distinguishes_ordinary_and_replacement_constructor_state() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let overlap = Position {
        x: 0x3400,
        y: 0x1200,
        z: 77,
    };
    let mut player = SourceEntityView::imported_record(SourceSlot {
        index: 10,
        active: true,
        class: 3,
        model: 1,
        action: 0,
        phase: 0,
        entity_rng: 10,
        control_flags: 8,
    });
    player.position = overlap;
    player.life = 1;
    let mut seeker = player;
    seeker.source_entity_index = 20;
    seeker.class = 5;
    seeker.model = 0;
    let views = [player, seeker];

    let mut ordinary = template.session(10_000, 2_000);
    ordinary.arena.pool = Level1SourcePool::from_free_stack(&[50]).unwrap();
    ordinary.arena.targeting = Level1MissionState::targeting_source_lists_from_views(&views);
    let heads_before = ordinary.arena.targeting.all_heads();
    ordinary
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: 70,
            active: true,
            x: overlap.x,
            y: overlap.y,
        })
        .unwrap();
    ordinary.arena.ids[50] = 999;
    ordinary.arena.lives[50] = -123;
    ordinary.arena.building_indices[50] = 9;
    ordinary.arena.axes[50] = overlap;
    ordinary.arena.house_links[50] = [11, 12];
    ordinary.arena.class_3_action_states[50] = 7;

    let ordinary_allocation = ordinary
        .allocate_new_event_slot(SourceOccupant::CastleConstruction(1))
        .expect("ordinary NewEvent");
    assert_eq!(
        ordinary_allocation,
        SourceAllocation {
            slot: 50,
            kind: SourceAllocationKind::Ordinary,
        }
    );
    assert_eq!(ordinary.arena.targeting.all_heads(), heads_before);
    assert_eq!(ordinary.arena.map_chains.entity_chain(0x34, 0x12), [70]);
    assert_eq!(
        (
            ordinary.arena.slots[50].active,
            ordinary.arena.slots[50].class,
            ordinary.arena.slots[50].model,
            ordinary.arena.slots[50].action,
            ordinary.arena.slots[50].phase,
            ordinary.arena.slots[50].control_flags,
            ordinary.arena.ids[50],
            ordinary.arena.lives[50],
            ordinary.arena.building_indices[50],
            ordinary.arena.axes[50],
            ordinary.arena.house_links[50],
            ordinary.arena.class_3_action_states[50],
        ),
        (
            true,
            0,
            0,
            0,
            50,
            8,
            50,
            0,
            0,
            Position::default(),
            [0; 2],
            0
        )
    );

    let mut replacement = template.session(10_000, 2_000);
    replacement.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    replacement
        .arena
        .pool
        .replace_occupant(60, SourceOccupant::DeathBurst(7));
    replacement.arena.pool.replaceable[60] = true;
    replacement.arena.pool.replaceable_stack.push(60);
    replacement.arena.pool.raw_replaceable_cursor = 0;
    replacement.arena.targeting = Level1MissionState::targeting_source_lists_from_views(&views);
    replacement
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: 70,
            active: true,
            x: overlap.x,
            y: overlap.y,
        })
        .unwrap();
    replacement
        .arena
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: 60,
            active: true,
            x: overlap.x,
            y: overlap.y,
        })
        .unwrap();
    replacement.death_bursts.push(DeathBurst {
        source_entity_index: 60,
        parent_entity_index: 10,
        position: overlap,
        max_life: 1,
        life_ticks: 1,
        subspell_index: 0,
        control_flags: 8,
        active: true,
    });
    replacement.arena.ids[60] = 999;
    replacement.arena.lives[60] = -123;
    replacement.arena.building_indices[60] = 9;
    replacement.arena.axes[60] = overlap;
    replacement.arena.house_links[60] = [11, 12];
    replacement.arena.class_3_action_states[60] = 7;

    let replacement_allocation = replacement
        .allocate_new_event_slot(SourceOccupant::CastleConstruction(2))
        .expect("fallback NewEvent");
    assert_eq!(
        replacement_allocation,
        SourceAllocation {
            slot: 60,
            kind: SourceAllocationKind::Replacement,
        }
    );
    assert_eq!(replacement.arena.targeting.all_heads(), [0; 34]);
    assert_eq!(replacement.arena.targeting.next[60], 0);
    assert_eq!(replacement.arena.map_chains.entity_chain(0x34, 0x12), [70]);
    assert_eq!(
        (
            replacement.arena.map_chains.old_map_entity(60),
            replacement.arena.map_chains.next_entity(60),
            replacement.arena.map_chains.is_linked(60),
        ),
        (0, 0, false)
    );
    assert!(replacement.death_bursts.is_empty());
    assert_eq!(
        (
            replacement.arena.slots[60].class,
            replacement.arena.slots[60].model,
            replacement.arena.slots[60].action,
            replacement.arena.ids[60],
            replacement.arena.lives[60],
            replacement.arena.building_indices[60],
            replacement.arena.axes[60],
            replacement.arena.house_links[60],
            replacement.arena.class_3_action_states[60],
        ),
        (0, 0, 0, 60, 0, 0, Position::default(), [0; 2], 0)
    );
    bind_dynamic_source_record(
        &mut replacement.arena.slots,
        60,
        SourceOccupant::CastleConstruction(2),
        replacement.global_rng,
    );
    assert_eq!(
        (
            replacement.arena.slots[60].class,
            replacement.arena.slots[60].model,
            replacement.arena.slots[60].action,
            replacement.arena.map_chains.is_linked(60),
        ),
        (10, 42, 44, false),
        "the model-42 subtype overlays constructor fields without reinserting the raw row"
    );
    let exact_hash = replacement.action_51_fallback_state_hash_v1();
    replacement.house_construction_effects.push(
        HouseConstructionSourceEffect::ConstructionAllocationFailed {
            house_entity_index: 77,
            parent_entity_index: 10,
            building_index: 9,
        },
    );
    assert_eq!(
        replacement.action_51_fallback_state_hash_v1(),
        exact_hash,
        "the explanatory effect receipt is outside the exact remc2-state digest"
    );
}

#[test]
fn group_7_activation_arms_one_next_turn_villager_stage_broadcast() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);

    assert!(!mission.take_group_7_villager_release());
    mission.activate_group(7);
    assert!(mission.take_group_7_villager_release());
    assert!(!mission.take_group_7_villager_release());
}

#[test]
fn configured_imported_villager_uses_legacy_request_sink() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-n"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .unwrap();
    let mut session = world.session();
    let slot = session.live_world.villagers()[0].entity_index;
    let before_rng = {
        let row = &mut session.live_world.villager_family_mut().villagers_mut()[0];
        assert_eq!(row.mana, 0);
        // This explicitly supplied positive removal state exercises the
        // legacy imported carrier, not a default mission death producer.
        row.action = crate::villager::VILLAGER_REMOVAL_ACTION;
        row.mana = 731;
        row.owner_entity_index = 152;
        row.rng
    };
    for _ in 0..16 {
        let effects = session
            .live_world
            .step_villager_source_slot(slot, &session.terrain, &[]);
        session.mission.apply_imported_villager_effects(
            &session.terrain,
            session.live_world.villager_family_mut(),
            &effects,
        );
        if !session.live_world.villagers()[0].active {
            break;
        }
    }
    let dead = &session.live_world.villagers()[0];
    assert!(!dead.active);
    assert_eq!(
        (dead.rng, dead.owner_entity_index),
        (crate::villager::next_rng(before_rng), 0)
    );
    let sphere = session.mission.mana_spheres.last().unwrap();
    assert_eq!(
        (
            sphere.mana,
            sphere.owner_entity_index,
            sphere.player_entity_index
        ),
        (731, 152, 152)
    );
    assert_eq!(sphere.position, dead.position);
    assert!(sphere.active && !sphere.pending_delete);
    assert_eq!(
        session
            .mission
            .death_bursts
            .last()
            .unwrap()
            .parent_entity_index,
        slot
    );
    assert!(session.mission.arena.pool.disabled[usize::from(slot)]);
    session.mission.begin_source_turn();
    assert!(!session.mission.imported_source_slot_is_live(slot));
}

#[test]
fn configured_settlement_mana_uses_legacy_death_and_castle_consumers() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    for (model, action, kill) in [(12, 97, 101), (12, 97, 109), (13, 105, 109), (14, 113, 117)] {
        for mana in [-1, 0, 731] {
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
            let slot = mission
                .spawn_house_resident(mission.castle_position, model, action, 0)
                .unwrap()
                .unwrap();
            // Explicit configured-state control, not an ordinary
            // nonzero-mana mission producer: source defaults remain zero.
            let resident = mission.dynamic_residents[usize::from(slot)]
                .as_mut()
                .unwrap();
            assert_eq!(resident.mana, 0);
            resident.mana = mana;
            resident.owner_entity_index = 152;
            resident.action = kill;
            resident.phase = 0;
            let rng = resident.entity_rng;
            let player = FlightState {
                entity_index: 152,
                ..FlightState::default()
            };
            mission.begin_source_turn();
            mission.dispatch_source_slot(&FlatWorld, &player, slot, false, false, None);
            let dead = mission.dynamic_residents[usize::from(slot)].unwrap();
            assert!(!dead.visible && !dead.active);
            assert_eq!(
                dead.entity_rng,
                if mana > 0 { next_rng16(rng) } else { rng },
                "model {model} removal action {kill} mana {mana} draws exactly once iff positive"
            );
            assert_eq!(dead.owner_entity_index, if mana > 0 { 0 } else { 152 });
            assert_eq!(mission.death_bursts.len(), 1);
            assert!(mission.arena.pool.occupant(slot).is_some());
            if mana > 0 {
                let sphere = *mission.mana_spheres.last().unwrap();
                assert_eq!(
                    (
                        sphere.mana,
                        sphere.owner_entity_index,
                        sphere.player_entity_index
                    ),
                    (731, 152, 152)
                );
                assert_eq!(sphere.position, mission.castle_position);
                assert_eq!(
                    sphere.entity_rng,
                    next_rng16(next_rng16(
                        sphere
                            .source_entity_index
                            .wrapping_add(mission.global_rng as u16)
                    ))
                );
                assert!(!sphere.pending_delete);
                mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
                mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
                assert_eq!(mission.castle_mana, 731);
                assert!(
                    mission
                        .mana_spheres
                        .iter()
                        .find(|row| row.id == sphere.id)
                        .unwrap()
                        .pending_delete
                );
            } else {
                assert!(mission.mana_spheres.is_empty());
            }
            mission.begin_source_turn();
            assert!(mission.arena.pool.occupant(slot).is_none());
            assert!(mission.dynamic_residents[usize::from(slot)].is_none());
            assert!(mission.mana_spheres.is_empty());
        }
    }
}

#[test]
fn legacy_settlement_death_preserves_failure_and_current_address_alias() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let request = VillagerDeathRequest {
        source_entity_index: 50,
        position: Position {
            x: 10_000,
            y: 20_000,
            z: 768,
        },
        yaw: 1_000,
        mana: 731,
        owner_entity_index: 152,
        source_rng_after_death: next_rng16(0x1111),
    };
    let mut failure = template.session(10_000, 1_000);
    failure.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    failure.arena.pool.occupants[50] = Some(SourceOccupant::ImportedLive);
    let mut owner = request.owner_entity_index;
    failure.finish_settlement_death(&FlatWorld, request, &mut owner);
    assert_eq!(owner, 0);
    assert_eq!(
        failure.arena.slots[50].entity_rng,
        request.source_rng_after_death
    );
    assert!(failure.mana_spheres.is_empty() && failure.death_bursts.is_empty());
    assert!(failure.arena.pool.disabled[50]);

    let mut alias = template.session(10_000, 1_000);
    alias.arena.pool = Level1SourcePool::from_free_stack(&[51, 50]).unwrap();
    let mut owner = request.owner_entity_index;
    alias.finish_settlement_death(&FlatWorld, request, &mut owner);
    assert_eq!(owner, 0);
    let sphere = alias
        .mana_spheres
        .iter()
        .find(|row| row.source_entity_index == 50)
        .unwrap();
    assert_eq!(
        (
            sphere.position,
            sphere.mana,
            sphere.owner_entity_index,
            sphere.player_entity_index
        ),
        (Position::default(), 512, 0, 0)
    );
    assert!(sphere.pending_delete);
    let burst = alias
        .death_bursts
        .iter()
        .find(|row| row.source_entity_index == 51)
        .unwrap();
    assert_eq!(burst.position, Position::default());
    assert_eq!(alias.arena.ids[51], alias.arena.ids[50]);
    assert_eq!(alias.arena.slots[50].class, MANA_SPHERE_CLASS);
    alias.begin_source_turn();
    assert!(alias.arena.pool.occupant(50).is_none());
    assert!(alias.mana_spheres.is_empty());
}
