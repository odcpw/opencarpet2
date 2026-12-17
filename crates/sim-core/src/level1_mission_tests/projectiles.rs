#[test]
fn definition_bound_fireball_cost_changes_only_affordability_and_mana_debit() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 1_000,
        },
        yaw: 91,
        effective_pitch: -37,
        actual_speed: 12,
        ..FlightState::default()
    };
    let mut classic = template.session(10_000, 1_000);
    let mut authored = template.session_with_fireball_cost(10_000, 1_000, 200);

    assert!(classic.spawn_fireball_with_look(&player, 17, -23));
    assert!(authored.spawn_fireball_with_look(&player, 17, -23));
    assert_eq!(classic.player_mana, 900);
    assert_eq!(authored.player_mana, 800);
    assert_eq!(classic.projectiles(), authored.projectiles());
    assert_eq!(classic.events(), authored.events());
    assert_eq!(classic.global_rng(), authored.global_rng());

    let mut unaffordable = template.session_with_fireball_cost(10_000, 1_000, 1_001);
    assert!(!unaffordable.spawn_fireball_with_look(&player, 17, -23));
    assert_eq!(unaffordable.player_mana, 1_000);
    assert!(unaffordable.projectiles().is_empty());
    assert!(unaffordable.events().is_empty());
    assert_eq!(unaffordable.global_rng(), classic.global_rng());
}

#[test]
fn fireball_uses_source_constructor_constants_and_kills_after_five_hits() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    install_test_player_source(&mut mission, 152);
    mission.arena.ids[152] = 152;
    mission.activate_group(3);
    let target = mission
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Archer)
        .copied()
        .unwrap();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: target.position.x,
            y: target
                .position
                .y
                .wrapping_add(FIREBALL_SPEED.cast_unsigned()),
            z: target.position.z.wrapping_add(100),
        },
        yaw: 0,
        effective_pitch: 0,
        ..FlightState::default()
    };

    for _ in 0..5 {
        assert!(mission.spawn_fireball(&player));
        mission.step(&FlatWorld, &player);
    }
    // Reclaimed lower slots can place a newly created impact behind the
    // current cursor, so its mailbox submission and the target's later
    // consumption may require two following source passes.
    for _ in 0..3 {
        mission.step(&FlatWorld, &player);
        if mission
            .actors()
            .iter()
            .find(|actor| actor.authored_index == target.authored_index)
            .is_some_and(|actor| actor.life < 0)
        {
            break;
        }
    }
    let target = mission
        .actors()
        .iter()
        .find(|actor| actor.authored_index == target.authored_index)
        .unwrap();
    let target_index = target.authored_index;
    assert_eq!(target.life, -250);
    assert_eq!(mission.fireball_experience, 5);
    assert_eq!(mission.fireball_tier, 0);
    assert!(target.active);
    assert_eq!(target.action, 36);
    assert_eq!(mission.player_creature_kills(player.entity_index), 0);

    for _ in 0..9 {
        mission.step(&FlatWorld, &player);
    }
    let target = mission
        .actors()
        .iter()
        .find(|actor| actor.authored_index == target_index)
        .unwrap();
    assert!(!target.active);
    assert_eq!(target.action, 37);
    assert_eq!(mission.player_creature_kills(player.entity_index), 1);
    mission.step(&FlatWorld, &player);
    assert_eq!(
        mission.player_creature_kills(player.entity_index),
        1,
        "only PreKill awards credit, never hide/reclaim or a repeated dead visit"
    );
}

#[test]
fn fireball_spawn_and_guidance_use_source_look_speed_and_turn_limits() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    for actor in &mut mission.actors {
        actor.active = false;
    }
    mission.initial_possession_targets.clear();
    let target = CollisionTarget {
        entity_index: 77,
        position: Position {
            x: 20_000,
            y: 18_000,
            z: 100,
        },
        collision_half_width: 64,
        collision_vertical_offset: 0,
        collision_half_height: 64,
        active: true,
    };
    let collision_only_house = CollisionTarget {
        entity_index: 76,
        position: Position {
            x: 20_200,
            y: 19_000,
            z: 100,
        },
        collision_half_width: 8,
        collision_vertical_offset: 0,
        collision_half_height: 8,
        active: true,
    };
    mission.set_external_collision_targets([collision_only_house, target]);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        yaw: 50,
        effective_pitch: 0,
        actual_speed: 200,
        ..FlightState::default()
    };
    mission.arena.pool.occupants[usize::from(target.entity_index)] =
        Some(SourceOccupant::ImportedLive);
    mission.arena.pool.disabled[usize::from(target.entity_index)] = false;
    let target_record = SourceSlot {
        index: target.entity_index,
        active: true,
        class: 5,
        model: 4,
        action: ARCHER_ACTION,
        phase: 0,
        entity_rng: target.entity_index,
        control_flags: 8,
    };
    mission.arena.slots[usize::from(target.entity_index)] = target_record;
    let mut target_view = SourceEntityView::imported_record(target_record);
    target_view.position = target.position;
    target_view.life = 100;
    target_view.max_life = 100;
    target_view.collision_half_width = target.collision_half_width;
    target_view.collision_half_depth = target.collision_half_width;
    target_view.collision_vertical_offset = target.collision_vertical_offset;
    target_view.collision_half_height = target.collision_half_height;
    mission.begin_source_turn_at(player.position);
    let complete_snapshot = mission.source_entity_views(&player, &[target_view]);
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &player,
        &complete_snapshot,
        0,
        false,
        false,
        None,
        0,
        0,
    );

    assert!(mission.spawn_fireball_with_look(&player, 0, 0));
    let source_slot = mission.projectiles[0].source_entity_index();
    let launch_position = mission.projectiles[0].position();
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            audio_site: crate::MissionAudioSite::FireballLaunch,
            sound_id: FIREBALL_LAUNCH_SOUND,
            source_entity_index,
            position,
            ..
        } if *source_entity_index == source_slot && *position == launch_position
    )));
    mission.step_projectile_slot(&FlatWorld, &player, source_slot);
    let Level1Projectile::PlayerFireball(first) = mission.projectiles[0] else {
        panic!("Fireball constructor must retain its projectile family");
    };
    assert!(first.acquisition_initialized);
    assert_eq!(
        first.target_entity_index, target.entity_index,
        "a nearer external house remains collision-only; typed class/model lists own guidance"
    );
    assert_eq!(first.yaw, 16);
    assert_eq!(first.pitch, 0);
    assert_eq!(first.speed, FIREBALL_SPEED + player.actual_speed);

    mission.step_projectile_slot(&FlatWorld, &player, source_slot);
    let Level1Projectile::PlayerFireball(second) = mission.projectiles[0] else {
        panic!("Fireball remains a Fireball while homing");
    };
    assert_eq!(second.target_entity_index, target.entity_index);
    assert_eq!(second.yaw, 11);

    let mut clamped = template.session(10_000, 1_000);
    let fast_player = FlightState {
        actual_speed: 10_000,
        yaw: 100,
        effective_pitch: 200,
        ..player
    };
    assert!(clamped.spawn_fireball_with_look(&fast_player, 25, -50));
    let Level1Projectile::PlayerFireball(clamped_fireball) = clamped.projectiles[0] else {
        panic!("Fireball constructor");
    };
    assert_eq!(clamped_fireball.yaw, 125);
    assert_eq!(clamped_fireball.pitch, 150);
    assert_eq!(clamped_fireball.speed, 0x2000);
}

#[test]
fn fireball_acquisition_rejects_targets_outside_source_cone_and_range() {
    let origin = Position {
        x: 20_000,
        y: 20_000,
        z: 100,
    };
    let side = ProjectileGuidanceTarget {
        entity_index: 1,
        source_id: 1,
        top_position: Position {
            x: 21_000,
            ..origin
        },
    };
    let distant = ProjectileGuidanceTarget {
        entity_index: 2,
        source_id: 2,
        top_position: Position {
            y: 14_000,
            ..origin
        },
    };
    assert_eq!(
        projectile_target_score(origin, 0, 0, side.top_position),
        None
    );
    assert_eq!(
        projectile_target_score(origin, 0, 0, distant.top_position),
        None
    );
    assert_eq!(
        best_projectile_guidance_target(origin, 0, 0, [side, distant]),
        None
    );
    let on_range = ProjectileGuidanceTarget {
        entity_index: 3,
        source_id: 3,
        top_position: Position {
            y: origin.y.wrapping_sub(
                u16::try_from(PROJECTILE_ACQUISITION_RANGE)
                    .expect("Fireball acquisition range fits u16"),
            ),
            ..origin
        },
    };
    let beyond_range = ProjectileGuidanceTarget {
        entity_index: 4,
        source_id: 4,
        top_position: Position {
            y: origin.y.wrapping_sub(
                u16::try_from(PROJECTILE_ACQUISITION_RANGE)
                    .expect("Fireball acquisition range fits u16")
                    + 1,
            ),
            ..origin
        },
    };
    assert!(projectile_target_score(origin, 0, 0, on_range.top_position).is_some());
    assert_eq!(
        projectile_target_score(origin, 0, 0, beyond_range.top_position),
        None
    );
    let position_for_yaw = |wanted: i16| {
        (0_i16..=0x07ff)
            .find_map(|input_yaw| {
                let mut position = origin;
                move_entity(&mut position, input_yaw, 0, 4_000);
                (projectile_guidance_angles(origin, position).0 == wanted).then_some(position)
            })
            .expect("legacy angle table exposes the requested boundary")
    };
    let on_angle_position = position_for_yaw(PROJECTILE_ACQUISITION_ANGLE);
    let beyond_angle_position = position_for_yaw(PROJECTILE_ACQUISITION_ANGLE + 1);
    assert!(projectile_target_score(origin, 0, 0, on_angle_position).is_some());
    assert_eq!(
        projectile_target_score(origin, 0, 0, beyond_angle_position),
        None
    );
}

fn source_guidance_fixture() -> (
    Level1MissionState,
    Vec<usize>,
    Position,
    FlightState,
    Vec<SourceEntityView>,
) {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    for actor in &mut mission.actors {
        actor.active = false;
    }
    let archer_indices = mission
        .actors
        .iter()
        .enumerate()
        .filter_map(|(index, actor)| (actor.kind == Level1ActorKind::Archer).then_some(index))
        .take(3)
        .collect::<Vec<_>>();
    let origin = Position {
        x: 20_000,
        y: 20_000,
        z: 100,
    };
    for (actor_index, source_entity_index, model) in [
        (archer_indices[0], 20_u16, 1_u8),
        (archer_indices[1], 10_u16, 4_u8),
        (archer_indices[2], 30_u16, 4_u8),
    ] {
        let actor = &mut mission.actors[actor_index];
        actor.active = true;
        actor.source_entity_index = source_entity_index;
        actor.model = model;
        actor.position = Position {
            y: origin.y.wrapping_sub(1_000),
            ..origin
        };
        mission.arena.pool.occupants[usize::from(source_entity_index)] =
            Some(SourceOccupant::Authored(actor.authored_index));
        mission.arena.pool.disabled[usize::from(source_entity_index)] = false;
        mission.arena.slots[usize::from(source_entity_index)] = SourceSlot {
            index: source_entity_index,
            active: true,
            class: 5,
            model,
            action: ARCHER_ACTION,
            phase: u8::try_from(source_entity_index).expect("focused Fireball source slot fits u8"),
            entity_rng: source_entity_index,
            control_flags: 8,
        };
    }
    let tree = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::Tree)
        .unwrap();
    tree.active = true;
    tree.source_entity_index = 2;
    let stone = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::Stone)
        .unwrap();
    stone.active = true;
    stone.source_entity_index = 3;
    let player = FlightState::default();
    mission.begin_source_turn();
    let mut host_snapshot = mission.source_entity_views(&player, &[]);
    host_snapshot.reverse();
    (mission, archer_indices, origin, player, host_snapshot)
}

fn assert_source_guidance_initial_and_live_relocation(
    mission: &mut Level1MissionState,
    archer_indices: &[usize],
    origin: Position,
    player: &FlightState,
    host_snapshot: &mut [SourceEntityView],
) {
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        host_snapshot,
        0,
        false,
        false,
        None,
        0,
        0,
    );

    let targets = mission.fireball_guidance_targets(0);
    assert_eq!(
        targets
            .iter()
            .map(|target| target.entity_index)
            .collect::<Vec<_>>(),
        vec![20, 10, 30],
        "model-major list order must disagree with global numeric-slot order"
    );
    assert_eq!(
        best_projectile_guidance_target(origin, 0, 0, targets.iter().copied())
            .unwrap()
            .entity_index,
        20,
        "equal score retains the first model-list candidate"
    );
    let slot_10 = host_snapshot
        .iter_mut()
        .find(|view| view.source_entity_index == 10)
        .unwrap();
    slot_10.position.y = origin.y.wrapping_sub(512);
    mission.actors[archer_indices[1]].position = slot_10.position;
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        host_snapshot,
        0,
        false,
        false,
        None,
        0,
        0,
    );
    let targets = mission.fireball_guidance_targets(0);
    assert_eq!(
        best_projectile_guidance_target(origin, 0, 0, targets)
            .unwrap()
            .entity_index,
        10,
        "same-turn relocation is live and a strict improvement replaces the first list row"
    );
}

fn assert_source_guidance_frozen_insertion(
    mission: &mut Level1MissionState,
    origin: Position,
    player: &FlightState,
    host_snapshot: &mut Vec<SourceEntityView>,
) {
    let inserted_record = SourceSlot {
        index: 5,
        active: true,
        class: 5,
        model: 0,
        action: ARCHER_ACTION,
        phase: 5,
        entity_rng: 5,
        control_flags: 8,
    };
    mission.arena.pool.occupants[5] = Some(SourceOccupant::ImportedLive);
    mission.arena.pool.disabled[5] = false;
    mission.arena.slots[5] = inserted_record;
    let mut inserted_view = SourceEntityView::imported_record(inserted_record);
    inserted_view.position = Position {
        y: origin.y.wrapping_sub(256),
        ..origin
    };
    inserted_view.life = 100;
    inserted_view.max_life = 100;
    host_snapshot.push(inserted_view);
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        host_snapshot,
        0,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        best_projectile_guidance_target(origin, 0, 0, mission.fireball_guidance_targets(0))
            .unwrap()
            .entity_index,
        10,
        "a nearer same-turn insertion is absent from the frozen source lists"
    );

    mission.begin_source_turn();
    let mut next_turn_snapshot = mission.source_entity_views(player, &[inserted_view]);
    next_turn_snapshot.reverse();
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        &next_turn_snapshot,
        0,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        best_projectile_guidance_target(origin, 0, 0, mission.fireball_guidance_targets(0))
            .unwrap()
            .entity_index,
        5,
        "the next complete snapshot admits the lower-slot model-zero insertion despite reversed host order"
    );
}

#[test]
fn source_guidance_lists_use_model_then_ascending_slot_and_exclude_class_two() {
    let (mut mission, archer_indices, origin, player, mut host_snapshot) =
        source_guidance_fixture();
    assert_source_guidance_initial_and_live_relocation(
        &mut mission,
        &archer_indices,
        origin,
        &player,
        &mut host_snapshot,
    );
    assert_source_guidance_frozen_insertion(&mut mission, origin, &player, &mut host_snapshot);
}

#[test]
fn targeting_source_lists_cover_every_pinned_class_10_and_11_route_in_source_order() {
    let record = |source_entity_index: u16, class: u8, model: u8| {
        let mut view = SourceEntityView::imported_record(SourceSlot {
            index: source_entity_index,
            active: true,
            class,
            model,
            action: model,
            phase: source_entity_index as u8,
            entity_rng: source_entity_index,
            control_flags: 0,
        });
        view.life = 100;
        view
    };
    let mut views = vec![
        record(18, 10, 78),
        record(17, 11, 32),
        record(16, 10, 57),
        record(15, 10, 77),
        record(14, 11, 30),
        record(13, 10, 45),
        record(12, 11, 31),
        record(11, 10, 46),
        record(10, 10, 66),
        record(9, 10, 40),
        record(8, 10, 67),
        record(7, 11, 12),
        record(6, 11, 11),
        record(5, 10, 44),
        record(4, 10, 45),
        record(3, 10, 42),
        record(2, 10, 39),
        record(1, 10, 41),
        record(20, 10, 43),
    ];
    views.push(record(0, 10, 39));
    let mut inactive = record(21, 10, 67);
    inactive.active = false;
    views.push(inactive);

    let lists = Level1MissionState::targeting_source_lists_from_views(&views);
    assert_eq!(lists.class_10_auxiliary().collect::<Vec<_>>(), [2, 9, 16]);
    assert_eq!(lists.class_10_buildings().collect::<Vec<_>>(), [4, 13]);
    assert_eq!(
        lists.class_10_11_collision().collect::<Vec<_>>(),
        [3, 7, 8, 12, 18, 21]
    );

    let mut routed = views;
    let house = {
        let house = routed
            .iter_mut()
            .find(|view| view.source_entity_index == 4)
            .unwrap();
        house.position = Position {
            x: 1_000,
            y: 2_000,
            z: 0,
        };
        house.collision_half_width = 100;
        house.collision_half_depth = 100;
        *house
    };
    let model_42 = routed
        .iter_mut()
        .find(|view| view.source_entity_index == 3)
        .unwrap();
    model_42.position = Position {
        x: 1_199,
        y: 2_000,
        z: 0,
    };
    model_42.collision_half_width = 100;
    model_42.collision_half_depth = 100;
    assert!(Level1MissionState::house_action_51_blocked(&routed, 4));
    routed
        .iter_mut()
        .find(|view| view.source_entity_index == 3)
        .unwrap()
        .position
        .x = 1_200;
    assert!(
        !Level1MissionState::house_action_51_blocked(&routed, 4),
        "CompareAxisWithShift uses strict less-than and ignores other collision-list models"
    );

    for (class, model) in [(10, 67), (10, 78), (11, 12), (11, 31)] {
        let mut candidate = record(99, class, model);
        candidate.position = house.position;
        candidate.collision_half_width = 100;
        candidate.collision_half_depth = 100;
        assert!(
            !Level1MissionState::house_action_51_blocked(&[house, candidate], 4),
            "collision-list class/model {class}/{model} must not satisfy IsNextEvent0A_2A"
        );
    }
}

fn generic_fireball_collision_fixture() -> (
    Position,
    RenderableMapChains,
    Vec<ProjectileCollisionCandidate>,
) {
    let position = Position {
        x: 20_000,
        y: 20_000,
        z: 100,
    };
    let mut map = RenderableMapChains::empty();
    // Head insertion means the second sync is examined first.
    map.sync_entity(RenderableMapSeed {
        entity_index: 22,
        active: true,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    map.sync_entity(RenderableMapSeed {
        entity_index: 11,
        active: true,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    let candidates = vec![
        ProjectileCollisionCandidate {
            entity_index: 11,
            source_id: 11,
            position,
            collision_half_width: 64,
            collision_vertical_offset: 0,
            collision_half_height: 64,
            kind: ProjectileCollisionKind::ManaSphere,
        },
        ProjectileCollisionCandidate {
            entity_index: 22,
            source_id: 22,
            position,
            collision_half_width: 64,
            collision_vertical_offset: 0,
            collision_half_height: 64,
            kind: ProjectileCollisionKind::Reset,
        },
    ];
    (position, map, candidates)
}

#[test]
fn generic_fireball_collision_uses_map_chain_order_and_source_id_skip() {
    let (position, mut map, mut candidates) = generic_fireball_collision_fixture();
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        11
    );
    candidates[0].source_id = 99;
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        22
    );
    map.sync_entity(RenderableMapSeed {
        entity_index: 11,
        active: true,
        x: position.x.wrapping_add(256),
        y: position.y,
    })
    .unwrap();
    candidates[0].source_id = 11;
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        22,
        "same-turn relocation unlinks the former map-chain head"
    );
    map.sync_entity(RenderableMapSeed {
        entity_index: 11,
        active: true,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        11,
        "relinking into the source cell inserts at its head"
    );
    map.sync_entity(RenderableMapSeed {
        entity_index: 11,
        active: false,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        22,
        "same-turn removal exposes the next map-chain row"
    );
    candidates[1].position.x = position.x.wrapping_add(
        (FIREBALL_COLLISION_HALF_WIDTH + candidates[1].collision_half_width).cast_unsigned(),
    );
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates),
        None,
        "source overlap is strict at the summed half-width boundary"
    );
    candidates[1].position.x = candidates[1].position.x.wrapping_sub(1);
    assert_eq!(
        first_fireball_source_map_hit(&map, position, 99, &candidates)
            .unwrap()
            .entity_index,
        22
    );
}

#[test]
fn hostile_fireball_impact_damages_player_and_emits_sound_once() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let impact_id = 80;
    let impact_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireballImpact(impact_id))
        .expect("Fireball impact source slot");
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

    mission.begin_source_turn();
    mission.dispatch_source_slot(&FlatWorld, &player, impact_slot, false, false, None);
    mission.dispatch_source_slot(&FlatWorld, &player, player.entity_index, false, false, None);

    assert_eq!(mission.player_life, 9_500);
    assert_eq!(mission.player_life_regen_cooldown, 15);
    assert_eq!(mission.impacts[0].life_ticks, 7);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(
                event,
                Level1MissionEvent::FireballImpacted {
                    projectile_id: 79,
                    impact_id: 80,
                    sound_id: 3,
                    ..
                }
            ))
            .count(),
        1
    );
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(
                event,
                Level1MissionEvent::PlayerDamaged {
                    damage,
                    life: 9_500,
                } if *damage == i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
            ))
            .count(),
        1
    );

    mission.clear_events();
    mission.dispatch_source_slot(&FlatWorld, &player, impact_slot, false, false, None);
    assert_eq!(mission.player_life, 9_500);
    assert!(mission.events.is_empty());
    for _ in 0..8 {
        mission.dispatch_source_slot(&FlatWorld, &player, impact_slot, false, false, None);
    }
    assert!(!mission.impacts[0].active);
    assert_eq!(
        mission.arena.pool.occupant(impact_slot),
        Some(SourceOccupant::FireballImpact(80))
    );
    assert!(mission.arena.pool.disabled[usize::from(impact_slot)]);
    mission.cleanup_pending_allocations();
    assert_eq!(mission.arena.pool.occupant(impact_slot), None);
}

#[test]
fn fireball_impact_advances_rng_motion_animation_and_exact_lifetime() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let impact_id = 80;
    let impact_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireballImpact(impact_id))
        .expect("Fireball impact source slot");
    let seed = 123;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 40_000,
            y: 40_000,
            z: 1_000,
        },
        ..FlightState::default()
    };
    mission.impacts.push(FireballImpact {
        id: impact_id,
        source_entity_index: impact_slot,
        source_projectile_id: 79,
        owner_entity_index: 10,
        external_target_entity_index: 0,
        model: FIREBALL_IMPACT_MODEL,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 1_000,
        },
        payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
        life_ticks: 8,
        entity_rng: seed,
        vertical_velocity: 0,
        phase: 0,
        animation_frame: 0,
        damage_submitted: false,
        active: true,
    });

    mission.step_impact_slot(&FlatWorld, &player, impact_slot);

    let expected_rng = next_rng16(seed);
    let expected_velocity =
        i16::try_from(expected_rng % 65).expect("impact velocity fits i16") - 32;
    assert_eq!(mission.impacts[0].life_ticks, 7);
    assert_eq!(mission.impacts[0].entity_rng, expected_rng);
    assert_eq!(mission.impacts[0].vertical_velocity, expected_velocity);
    assert_eq!(
        mission.impacts[0].position.z,
        1_000i16.wrapping_add(expected_velocity)
    );
    assert_eq!(mission.impacts[0].animation_frame, 1);
    assert_eq!(
        mission.arena.slots[usize::from(impact_slot)].entity_rng,
        expected_rng
    );
    assert!(mission.impacts[0].damage_submitted);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::FireballImpacted { .. }))
            .count(),
        1
    );

    for _ in 0..8 {
        mission.step_impact_slot(&FlatWorld, &player, impact_slot);
    }
    assert_eq!(mission.impacts[0].life_ticks, -1);
    assert_eq!(mission.impacts[0].animation_frame, 9);
    assert!(mission.impacts[0].active);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::FireballImpacted { .. }))
            .count(),
        1
    );

    mission.step_impact_slot(&FlatWorld, &player, impact_slot);
    assert_eq!(mission.impacts[0].life_ticks, -2);
    assert_eq!(mission.impacts[0].animation_frame, 9);
    assert!(!mission.impacts[0].active);
    assert!(mission.arena.pool.disabled[usize::from(impact_slot)]);
}
