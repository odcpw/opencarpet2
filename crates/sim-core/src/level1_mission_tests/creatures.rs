#[test]
fn multipart_segment_disposition_accepts_transient_kill_row_but_rejects_unknown_action() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(4);
    let segment_slot = mission.multipart_segments()[0].source_entity_index;

    mission.arena.slots[usize::from(segment_slot)].action = MULTIPART_KILL_ACTION;
    let dispositions = mission
        .source_sprite_legacy_dispositions(&BTreeSet::new())
        .expect("a known multipart kill transition remains typed");
    assert!(dispositions.iter().any(|disposition| {
        matches!(
            disposition,
            SourceSpriteDisposition::Legacy {
                source_entity_index,
                family: SourceSpriteLegacyFamily::Multipart,
            } if *source_entity_index == segment_slot
        )
    }));

    mission.arena.slots[usize::from(segment_slot)].action = MULTIPART_UNSUPPORTED_ACTION;
    let error = mission
        .source_sprite_legacy_dispositions(&BTreeSet::new())
        .expect_err("an unknown multipart action must remain fail-closed");
    assert!(
        error.starts_with(&format!(
            "unknown Level 1 source sprite tuple: slot={segment_slot} class={MISSION_ACTOR_CLASS} model={MULTIPART_MODEL} action={MULTIPART_UNSUPPORTED_ACTION}"
        )),
        "unknown multipart action must retain the typed tuple diagnostic: {error}"
    );
}

#[test]
fn firefly_stage_patrol_moves_before_eight_tick_steering_and_rng() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut actor = template
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Firefly)
        .copied()
        .unwrap();
    actor.active = true;
    actor.source_entity_index = 1;
    actor.position = Position {
        x: 40_000,
        y: 40_000,
        z: 0,
    };
    actor.phase = 0;
    actor.yaw = 0;
    actor.desired_heading = 0;
    actor.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
    actor.entity_rng = next_rng16(1);
    let views = [actor];
    let expected_rng = next_rng16(next_rng16(actor.entity_rng));

    step_firefly_stage_patrol(&mut actor, &FlatWorld, &views);

    assert_eq!(actor.position.z, FIREFLY_CLASS_PROPERTIES.ground_clearance);
    assert_ne!(
        (actor.position.x, actor.position.y),
        (views[0].position.x, views[0].position.y)
    );
    assert_eq!(actor.entity_rng, expected_rng);
    assert_eq!(actor.action, FIREFLY_STAGE_ACTION);
}

fn imported_firefly_views(
    mission: &mut Level1MissionState,
    seeker_position: Position,
) -> Vec<SourceEntityView> {
    let mut extra_views = Vec::new();
    for slot in [140_u16, 141_u16] {
        mission.arena.pool.occupants[usize::from(slot)] = Some(SourceOccupant::ImportedLive);
        mission.arena.pool.disabled[usize::from(slot)] = false;
        let record = SourceSlot {
            index: slot,
            active: true,
            class: 3,
            model: 0,
            action: 0,
            phase: u8::try_from(slot).expect("focused Firefly source slot fits u8"),
            entity_rng: slot,
            control_flags: 8,
        };
        mission.arena.slots[usize::from(slot)] = record;
        let mut view = SourceEntityView::imported_record(record);
        view.source_id = slot;
        view.position = Position {
            x: seeker_position.x,
            y: seeker_position.y.wrapping_sub(512),
            z: seeker_position.z,
        };
        view.life = 100;
        view.max_life = 100;
        extra_views.push(view);
    }
    extra_views.reverse();
    extra_views
}

fn assert_firefly_rebuilt_candidate_order(
    mission: &mut Level1MissionState,
    actor_index: usize,
    source_slot: u16,
    player: FlightState,
) {
    let seeker_position = mission.actors[actor_index].position;
    let mut extra_views = imported_firefly_views(mission, seeker_position);
    {
        let actor = &mut mission.actors[actor_index];
        actor.action = FIREFLY_ROAM_ACTION;
        actor.target_entity_index = 0;
        actor.linked_entity_index = 0;
        actor.phase = 0;
        actor.actual_speed = 0;
        actor.yaw = 0;
        actor.desired_heading = 0;
    }
    let distant_player = FlightState {
        position: Position {
            x: seeker_position.x,
            y: seeker_position
                .y
                .wrapping_add(FIREFLY_CLASS_PROPERTIES.target_range + 1),
            z: seeker_position.z,
        },
        ..player
    };
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &distant_player,
        &extra_views,
        source_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert!(
        !matches!(mission.actors[actor_index].target_entity_index, 140 | 141),
        "same-turn class-three insertion is absent from the frozen rebuilt list"
    );

    mission.begin_source_turn_at(distant_player.position);
    {
        let actor = &mut mission.actors[actor_index];
        actor.action = FIREFLY_ROAM_ACTION;
        actor.target_entity_index = 0;
        actor.linked_entity_index = 0;
        actor.phase = 0;
        actor.actual_speed = 0;
        actor.yaw = 0;
        actor.desired_heading = 0;
    }
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &distant_player,
        &extra_views,
        source_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        mission.actors[actor_index].target_entity_index, 140,
        "equal distance retains ascending rebuilt-list order, not supplied view order"
    );

    let slot_141 = extra_views
        .iter_mut()
        .find(|view| view.source_entity_index == 141)
        .unwrap();
    slot_141.position.y = seeker_position.y.wrapping_sub(256);
    let slot_141 = *slot_141;
    mission.refresh_source_turn_entity(&distant_player, 141, Some(slot_141));
    {
        let actor = &mut mission.actors[actor_index];
        actor.action = FIREFLY_ROAM_ACTION;
        actor.target_entity_index = 0;
        actor.phase = 0;
    }
    mission.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        &distant_player,
        &extra_views,
        source_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        mission.actors[actor_index].target_entity_index, 141,
        "live candidate relocation may replace the first source row on strict improvement"
    );
}

#[test]
fn firefly_stage_arrival_hands_off_to_roam_before_same_turn_dispatch() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let actor_index = mission
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::Firefly)
        .unwrap();
    let source_slot = mission.actors[actor_index].source_entity_index;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: FIREFLY_STAGE_TARGET.x.wrapping_add(1_000),
            y: FIREFLY_STAGE_TARGET.y,
            z: FIREFLY_STAGE_TARGET.z,
        },
        ..FlightState::default()
    };
    {
        let actor = &mut mission.actors[actor_index];
        actor.position = FIREFLY_STAGE_TARGET;
        actor.phase = FIREFLY_CLASS_PROPERTIES.scan_period;
        actor.yaw = i16::try_from(heading_for_positions(actor.position, player.position)).unwrap();
        actor.desired_heading = actor.yaw;
        actor.action = FIREFLY_STAGE_ACTION;
        actor.stage_var_1 = 8;
        actor.stage_var_2 = 1;
    }

    mission.begin_source_turn();

    let actor = mission.actors[actor_index];
    assert_eq!(actor.action, FIREFLY_ROAM_ACTION);
    assert_eq!(actor.stage_var_1, 0);
    assert_eq!(actor.stage_var_2, 0);
    assert_eq!(actor.linked_entity_index, 0);

    mission.dispatch_source_slot(&FlatWorld, &player, source_slot, false, false, None);

    assert_eq!(
        mission.actors[actor_index].action, FIREFLY_ATTACK_ACTION,
        "the newly selected roam action must acquire the visible player on the same source turn"
    );
    assert_eq!(mission.actors[actor_index].attack_substate, 0);
    assert_eq!(
        mission.arena.slots[usize::from(source_slot)].action,
        FIREFLY_ATTACK_ACTION
    );
    assert_firefly_rebuilt_candidate_order(&mut mission, actor_index, source_slot, player);
}

fn assert_firefly_linked_hit_propagates(template: &Level1MissionTemplate, player: FlightState) {
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let mut firefly_indices = mission
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.kind == Level1ActorKind::Firefly && actor.active)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    firefly_indices.sort_unstable_by_key(|index| mission.actors[*index].source_entity_index);
    let peer_index = firefly_indices[0];
    let struck_index = *firefly_indices.last().unwrap();
    let peer_slot = mission.actors[peer_index].source_entity_index;
    {
        let peer = &mut mission.actors[peer_index];
        peer.action = FIREFLY_ROAM_ACTION;
        peer.target_entity_index = 0;
        peer.linked_entity_index = 0;
        peer.attack_substate = 0;
        peer.stage_var_1 = 0;
        peer.stage_var_2 = 0;
    }
    {
        let struck = &mut mission.actors[struck_index];
        struck.position = Position {
            x: 40_000,
            y: 40_000,
            z: 0,
        };
        struck.action = FIREFLY_LINKED_ACTION;
        struck.target_entity_index = 0;
        struck.linked_entity_index = peer_slot;
        struck.attack_substate = 0;
        struck.stage_var_1 = 0;
        struck.stage_var_2 = 0;
        struck.pending_damage = 50;
        struck.pending_attacker = 35;
    }

    mission.step(&FlatWorld, &player);

    let peer = mission.actors[peer_index];
    let struck = mission.actors[struck_index];
    assert_eq!(
        (
            peer.target_entity_index,
            peer.linked_entity_index,
            peer.action
        ),
        (35, 0, FIREFLY_ATTACK_ACTION),
        "action-155 alerts the valid linked peer before rewriting the struck Firefly"
    );
    assert_eq!(struck.life, FIREFLY_CLASS_PROPERTIES.max_life - 50);
    assert_eq!(
        (
            struck.target_entity_index,
            struck.linked_entity_index,
            struck.action,
            struck.attack_substate,
        ),
        (35, 0, FIREFLY_ATTACK_ACTION, 0)
    );
}

fn configure_firefly_stage_hit(actor: &mut Level1Actor, attacker: u16) {
    actor.position = Position {
        x: 40_000,
        y: 40_000,
        z: 0,
    };
    actor.action = FIREFLY_STAGE_ACTION;
    actor.target_entity_index = 0;
    actor.stage_var_1 = 8;
    actor.stage_var_2 = 1;
    actor.pending_damage = 50;
    actor.pending_attacker = attacker;
}

fn assert_firefly_stage_hit_filters_same_family_and_player(
    template: &Level1MissionTemplate,
    player: FlightState,
) {
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let mut firefly_indices = mission
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.kind == Level1ActorKind::Firefly && actor.active)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    firefly_indices.sort_unstable_by_key(|index| mission.actors[*index].source_entity_index);
    let same_family_index = firefly_indices[0];
    let struck_index = *firefly_indices.last().unwrap();
    let same_family_slot = mission.actors[same_family_index].source_entity_index;
    configure_firefly_stage_hit(&mut mission.actors[struck_index], same_family_slot);

    mission.step(&FlatWorld, &player);

    let struck = mission.actors[struck_index];
    assert_eq!(struck.life, FIREFLY_CLASS_PROPERTIES.max_life - 50);
    assert_eq!(
        (
            struck.target_entity_index,
            struck.action,
            struck.stage_var_1,
            struck.stage_var_2,
        ),
        (0, FIREFLY_STAGE_ACTION, 8, 1),
        "same-class/model damage remains in stage behavior"
    );

    configure_firefly_stage_hit(&mut mission.actors[struck_index], player.entity_index);
    mission.step(&FlatWorld, &player);
    let struck = mission.actors[struck_index];
    assert_eq!(struck.life, FIREFLY_CLASS_PROPERTIES.max_life - 100);
    assert_eq!(
        (
            struck.target_entity_index,
            struck.action,
            struck.stage_var_2,
            struck.attack_substate,
        ),
        (player.entity_index, FIREFLY_ATTACK_ACTION, 10, 0),
        "a player is a different class/model and enters Firefly attack"
    );
}

fn assert_firefly_stage_hit_accepts_non_family(
    template: &Level1MissionTemplate,
    player: FlightState,
) {
    let mut non_family = template.session(10_000, 1_000);
    non_family.activate_group(3);
    non_family.activate_group(6);
    let attacker = non_family
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Archer && actor.active)
        .map(|actor| actor.source_entity_index)
        .expect("group 3 activates a non-family Archer");
    let struck_index = non_family
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.kind == Level1ActorKind::Firefly && actor.active)
        .max_by_key(|(_, actor)| actor.source_entity_index)
        .map(|(index, _)| index)
        .unwrap();
    configure_firefly_stage_hit(&mut non_family.actors[struck_index], attacker);
    non_family.step(&FlatWorld, &player);
    let struck = non_family.actors[struck_index];
    assert_eq!(
        (
            struck.target_entity_index,
            struck.action,
            struck.attack_substate,
        ),
        (attacker, FIREFLY_ATTACK_ACTION, 0),
        "a different class/model source enters Firefly attack"
    );
}

#[test]
fn hostile_hit_enters_firefly_attack_and_death_waits_for_phase_gate() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let actor_index = mission
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::Firefly)
        .unwrap();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 60_000,
            y: 47_000,
            z: 1_000,
        },
        ..FlightState::default()
    };
    let authored_index = mission.actors[actor_index].authored_index;
    mission.actors[actor_index].action = FIREFLY_ROAM_ACTION;
    mission.actors[actor_index].pending_damage = 250;
    mission.actors[actor_index].pending_attacker = 33;
    mission.step(&FlatWorld, &player);
    assert_eq!(mission.actors[actor_index].life, 350);
    assert_eq!(mission.actors[actor_index].action, FIREFLY_ATTACK_ACTION);
    assert_eq!(mission.actors[actor_index].target_entity_index, 33);
    assert_eq!(mission.actors[actor_index].attack_substate, 0);
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::ActorDamaged {
            authored_index: event_authored_index,
            attacker_entity_index: 33,
            damage: 250,
            life: 350,
        } if *event_authored_index == authored_index
    )));

    mission.actors[actor_index].action = FIREFLY_ATTACK_ACTION;
    mission.actors[actor_index].pending_damage = 100;
    mission.actors[actor_index].pending_attacker = 34;
    mission.step(&FlatWorld, &player);
    assert_eq!(mission.actors[actor_index].life, 250);
    assert_eq!(mission.actors[actor_index].target_entity_index, 34);
    assert_eq!(
        mission.actors[actor_index].attack_substate, 7,
        "an already-attacking Firefly resumes at HitFirebug's charge substate"
    );
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::ActorDamaged {
            authored_index: event_authored_index,
            attacker_entity_index: 34,
            damage: 100,
            life: 250,
        } if *event_authored_index == authored_index
    )));

    mission.actors[actor_index].pending_damage = 500;
    mission.actors[actor_index].pending_attacker = player.entity_index;
    mission.step(&FlatWorld, &player);
    assert!(mission.actors[actor_index].life < 0);
    assert_eq!(mission.actors[actor_index].action, FIREFLY_PRE_KILL_ACTION);
    mission.step(&FlatWorld, &player);
    assert_eq!(mission.actors[actor_index].action, FIREFLY_KILL_ACTION);
    for _ in 0..8 {
        if !mission.actors[actor_index].active {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    assert!(!mission.actors[actor_index].active);

    assert_firefly_linked_hit_propagates(&template, player);
    assert_firefly_stage_hit_filters_same_family_and_player(&template, player);
    assert_firefly_stage_hit_accepts_non_family(&template, player);
}

#[test]
fn firefly_ranged_and_charge_attacks_use_distinct_source_constants() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut actor = template
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Firefly)
        .copied()
        .unwrap();
    actor.active = true;
    actor.source_entity_index = 10;
    actor.position = Position {
        x: 20_000,
        y: 20_000,
        z: 1_000,
    };
    actor.target_entity_index = 152;
    actor.action = FIREFLY_ATTACK_ACTION;
    actor.attack_substate = 5;
    actor.phase = FIREFLY_CLASS_PROPERTIES.scan_period;
    actor.actual_speed = 0;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 18_000,
            z: 1_000,
        },
        ..FlightState::default()
    };
    let views = [actor];
    let (projectile, sound, damage) =
        step_firefly_attack(&mut actor, &FlatWorld, &player, &views, 77);
    let projectile = projectile.expect("state 5 must fire in range on cadence");
    assert_eq!(sound, None);
    assert_eq!(damage, 0);
    assert_eq!(projectile.id, 77);
    assert_eq!(projectile.speed, FIREFLY_FIREBALL_SPEED);
    assert_eq!(projectile.life_ticks, FIREFLY_FIREBALL_LIFETIME_TICKS);
    assert_eq!(
        projectile.payload,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(projectile.position.z, actor.position.z + 51);
    assert_eq!(projectile.target_entity_index, player.entity_index);
    assert_eq!(
        projectile.pitch,
        pitch_for_delta(
            i32::try_from(legacy_sqrt(squared_wrapping_xy_distance(
                actor.position,
                player.position,
            )))
            .unwrap(),
            i32::from(player.position.z.wrapping_sub(actor.position.z)),
        ),
        "source calculates aim from the Firefly origin before raising the projectile by 51"
    );

    actor.position = player.position;
    actor.actual_speed = 0;
    actor.attack_substate = 7;
    actor.state_value = 0;
    let rng_before = actor.entity_rng;
    let (_, sound, damage) = step_firefly_attack(&mut actor, &FlatWorld, &player, &views, 78);
    assert_eq!(sound, Some(43 + (next_rng16(rng_before) & 1)));
    assert_eq!(damage, i32::from(FIREFLY_CLASS_PROPERTIES.contact_damage));
    assert_eq!(actor.attack_substate, 9);
    let (_, _, repeated_damage) = step_firefly_attack(&mut actor, &FlatWorld, &player, &views, 79);
    assert_eq!(repeated_damage, 0);
}

#[test]
fn firefly_fireball_uses_row_340_radius_and_strict_source_collision_boundaries() {
    let projectile = Position {
        x: 20_000,
        y: 20_000,
        z: 1_050,
    };
    let touching_player = Position {
        x: projectile.x.wrapping_add(
            FIREBALL_COLLISION_HALF_WIDTH
                .wrapping_add(PLAYER_COLLISION_HALF_WIDTH)
                .cast_unsigned(),
        ),
        y: projectile.y,
        z: 1_000,
    };
    assert!(!source_entities_overlap(
        projectile,
        FIREBALL_COLLISION_HALF_WIDTH,
        FIREBALL_COLLISION_VERTICAL_OFFSET,
        FIREBALL_COLLISION_HALF_HEIGHT,
        touching_player,
        PLAYER_COLLISION_HALF_WIDTH,
        PLAYER_COLLISION_VERTICAL_OFFSET,
        PLAYER_COLLISION_HALF_HEIGHT,
    ));
    assert!(source_entities_overlap(
        projectile,
        FIREBALL_COLLISION_HALF_WIDTH,
        FIREBALL_COLLISION_VERTICAL_OFFSET,
        FIREBALL_COLLISION_HALF_HEIGHT,
        Position {
            x: touching_player.x.wrapping_sub(1),
            ..touching_player
        },
        PLAYER_COLLISION_HALF_WIDTH,
        PLAYER_COLLISION_VERTICAL_OFFSET,
        PLAYER_COLLISION_HALF_HEIGHT,
    ));
}

#[test]
fn firefly_fireball_water_hit_is_silent_until_the_first_splash_update() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let projectile_id = 77;
    let projectile_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireflyFireball(projectile_id))
        .expect("Firefly projectile source slot");
    mission.projectiles.push(Level1Projectile::FireflyFireball(
        FireflyFireballProjectile {
            id: projectile_id,
            source_entity_index: projectile_slot,
            owner_entity_index: 10,
            target_entity_index: 152,
            position: Position {
                x: 20_000,
                y: 20_000,
                z: 50,
            },
            yaw: 0,
            pitch: 0,
            speed: 0,
            life_ticks: FIREFLY_FIREBALL_LIFETIME_TICKS,
            payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
            active: true,
        },
    ));
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 1_000,
        },
        ..FlightState::default()
    };

    mission.step_projectiles(
        &RaisedMaterialWorld {
            ground_height: 100,
            material_mask: 1,
        },
        &player,
    );

    assert!(!mission.projectiles[0].active());
    assert_eq!(mission.impacts.len(), 1);
    let splash_slot = mission.impacts[0].source_entity_index;
    let splash_id = mission.impacts[0].id;
    assert_eq!(mission.impacts[0].model, WATER_SPLASH_MODEL);
    assert_eq!(mission.impacts[0].position.z, 100);
    assert_eq!(mission.impacts[0].payload, 0);
    assert_eq!(
        mission.arena.pool.occupant(splash_slot),
        Some(SourceOccupant::WaterSplash(splash_id))
    );
    assert!(
        mission
            .events
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::FireballImpacted { .. }))
    );
    assert_eq!(
        mission.arena.pool.occupant(projectile_slot),
        Some(SourceOccupant::FireflyFireball(projectile_id))
    );
    assert!(mission.arena.pool.disabled[usize::from(projectile_slot)]);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::WaterSplashed { .. }))
            .count(),
        0,
        "selected-profile projectile water creation is structural and silent"
    );

    mission.step_impact_slot(
        &RaisedMaterialWorld {
            ground_height: 100,
            material_mask: 1,
        },
        &player,
        splash_slot,
    );
    assert_eq!(mission.impacts[0].life_ticks, 7);
    assert_eq!(mission.impacts[0].animation_frame, 1);
    assert_eq!(mission.player_pending_damage, 0);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(
                event,
                Level1MissionEvent::WaterSplashed {
                    projectile_id: 77,
                    sound_id: WATER_SPLASH_SOUND,
                    ..
                }
            ))
            .count(),
        1
    );
    for _ in 0..8 {
        mission.step_impact_slot(&FlatWorld, &player, splash_slot);
    }
    assert_eq!(mission.impacts[0].life_ticks, -1);
    assert_eq!(mission.impacts[0].animation_frame, 9);
    assert!(mission.impacts[0].active);
    mission.step_impact_slot(&FlatWorld, &player, splash_slot);
    assert!(!mission.impacts[0].active);
    assert!(mission.arena.pool.disabled[usize::from(splash_slot)]);
    assert_eq!(
        mission
            .events
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::WaterSplashed { .. }))
            .count(),
        1
    );

    mission.cleanup_pending_allocations();
    assert_eq!(mission.arena.pool.occupant(projectile_slot), None);
    assert_eq!(mission.arena.pool.occupant(splash_slot), None);
}

#[test]
fn firefly_fireball_retries_impact_when_source_pool_is_exhausted() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let projectile_id = 78;
    let projectile_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireflyFireball(projectile_id))
        .expect("Firefly projectile source slot");
    mission.arena.pool.free_stack.clear();
    mission.projectiles.push(Level1Projectile::FireflyFireball(
        FireflyFireballProjectile {
            id: projectile_id,
            source_entity_index: projectile_slot,
            owner_entity_index: 10,
            target_entity_index: 152,
            position: Position {
                x: 20_000,
                y: 20_000,
                z: 50,
            },
            yaw: 0,
            pitch: 0,
            speed: 0,
            life_ticks: FIREFLY_FIREBALL_LIFETIME_TICKS,
            payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
            active: true,
        },
    ));
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 1_000,
        },
        ..FlightState::default()
    };

    mission.step_projectiles(
        &RaisedMaterialWorld {
            ground_height: 100,
            material_mask: 0,
        },
        &player,
    );

    assert!(mission.projectiles[0].active());
    assert!(mission.impacts.is_empty());
}

#[test]
fn firefly_contact_mailbox_overwrites_an_existing_payload() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);

    mission.submit_player_contact_damage(100, 20);
    assert_eq!(mission.player_pending_damage, 100);
    mission.submit_player_contact_damage(i32::from(FIREFLY_CLASS_PROPERTIES.contact_damage), 10);

    assert_eq!(
        mission.player_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.contact_damage)
    );
    assert_eq!(mission.player_pending_attacker, 10);
}

#[test]
fn group_four_constructs_scroll_switches_and_complete_multipart_chain_in_source_order() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(4);

    assert_eq!(mission.allocation_slot(304), Some(9));
    assert_eq!(mission.allocation_slot(305), Some(10));
    assert_eq!(mission.allocation_slot(307), Some(11));
    assert_eq!(mission.allocation_slot(308), Some(28));
    let head = mission
        .actors()
        .iter()
        .find(|actor| actor.authored_index == 307)
        .copied()
        .unwrap();
    assert_eq!(head.kind, Level1ActorKind::MultipartHead);
    assert_eq!(head.source_entity_index, 11);
    assert_eq!(head.owner_id, 11);
    assert_eq!(head.action, MULTIPART_ROAM_ACTION);
    assert_eq!(head.actual_speed, MULTIPART_INITIAL_SPEED);
    assert_eq!(head.multipart_first_segment_index, 12);
    assert_eq!(mission.multipart_segments().len(), MULTIPART_SEGMENT_COUNT);
    for (ordinal, segment) in mission.multipart_segments().iter().enumerate() {
        assert_eq!(segment.source_entity_index, 12 + ordinal as u16);
        assert_eq!(segment.ordinal, ordinal as u8);
        assert_eq!(
            segment.predecessor_source_entity_index,
            if ordinal == 0 {
                head.source_entity_index
            } else {
                segment.source_entity_index - 1
            }
        );
        assert_eq!(
            segment.successor_source_entity_index,
            if ordinal + 1 == MULTIPART_SEGMENT_COUNT {
                0
            } else {
                segment.source_entity_index + 1
            }
        );
        assert_eq!(segment.action, MULTIPART_SEGMENT_ACTION);
        assert_eq!(segment.owner_id, head.source_entity_index.cast_signed());
        assert_eq!(
            segment.render_parameter_index,
            89 + u16::try_from(ordinal).unwrap()
        );
        assert_eq!(
            segment.collision_half_width,
            MULTIPART_SEGMENT_COLLISION_HALF_WIDTHS[ordinal]
        );
        assert_eq!(
            segment.trailing_distance,
            MULTIPART_SEGMENT_TRAILING_DISTANCES[ordinal]
        );
        assert_eq!(
            mission.arena.pool.occupant(segment.source_entity_index),
            Some(SourceOccupant::MultipartSegment(
                segment.source_entity_index
            ))
        );
    }
}

#[test]
fn multipart_head_consumes_its_mailbox_before_linked_life_sync() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(4);
    let head_index = mission
        .actors
        .iter()
        .position(|actor| actor.authored_index == 307)
        .unwrap();
    let head_slot = mission.actors[head_index].source_entity_index;
    mission.actors[head_index].life = 9_000;
    mission.actors[head_index].pending_damage = 3_000;
    mission.actors[head_index].pending_attacker = 777;
    mission.multipart_segments[0].life = 8_000;
    mission.multipart_segments[0].pending_attacker = 111;
    mission.multipart_segments[1].life = 7_000;
    mission.multipart_segments[1].pending_attacker = 222;

    let source_views = mission.source_entity_views(&FlightState::default(), &[]);
    mission.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        head_slot,
    );

    let head = mission.actors[head_index];
    assert_eq!(
        head.life, 6_000,
        "the direct mailbox lowers the head before either linked child is compared"
    );
    assert_eq!(head.target_entity_index, 777);
    assert_eq!(head.action, MULTIPART_ATTACK_ACTION);
    assert_eq!(
        head.pending_damage, 3_000,
        "source retains the payload after clearing its owner"
    );
    assert_eq!(head.pending_attacker, 0);
}

#[test]
fn multipart_head_uses_the_first_lower_linked_child_not_the_global_minimum() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(4);
    let head_index = mission
        .actors
        .iter()
        .position(|actor| actor.authored_index == 307)
        .unwrap();
    let head_slot = mission.actors[head_index].source_entity_index;
    mission.actors[head_index].life = 9_000;
    mission.multipart_segments[0].life = 8_000;
    mission.multipart_segments[0].pending_attacker = 111;
    mission.multipart_segments[1].life = 7_000;
    mission.multipart_segments[1].pending_attacker = 222;

    // Linked callbacks read word26 (last consumed attacker), not a new
    // unconsumed mailbox owner.
    mission.arena.house_links[usize::from(mission.multipart_segments[0].source_entity_index)][1] =
        111;
    mission.arena.house_links[usize::from(mission.multipart_segments[1].source_entity_index)][1] =
        222;

    let source_views = mission.source_entity_views(&FlightState::default(), &[]);
    mission.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        head_slot,
    );

    let head = mission.actors[head_index];
    assert_eq!(head.life, 8_000);
    assert_eq!(head.target_entity_index, 111);
    assert_eq!(head.action, MULTIPART_ATTACK_ACTION);
}

#[test]
fn multipart_constructor_keeps_head_and_allocated_prefix_when_the_arena_exhausts() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let free_stack = (1_u16..=14).rev().collect::<Vec<_>>();
    mission.arena.pool = Level1SourcePool::from_free_stack(&free_stack).unwrap();
    mission.activate_group(4);

    assert_eq!(mission.allocation_slot(307), Some(11));
    assert_eq!(mission.multipart_segments().len(), 3);
    assert_eq!(
        mission
            .multipart_segments()
            .iter()
            .map(|segment| segment.source_entity_index)
            .collect::<Vec<_>>(),
        vec![12, 13, 14]
    );
    assert_eq!(mission.allocation_slot(308), Some(0));
    assert!(
        mission
            .actors()
            .iter()
            .find(|actor| actor.authored_index == 307)
            .is_some_and(|head| head.active),
        "the remc2 constructor does not roll back a partially built body"
    );
}
