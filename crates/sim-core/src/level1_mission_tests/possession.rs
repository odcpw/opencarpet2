#[test]
#[expect(
    clippy::too_many_lines,
    reason = "PLAN-25 strengthens the existing Possession ownership route with action-59 dispatch"
)]
fn possession_claims_neutral_mana_sphere_and_emits_source_sound() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        yaw: 0,
        ..FlightState::default()
    };
    let sphere_id = mission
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
    let sphere = mission.mana_spheres.last_mut().unwrap();
    sphere.velocity_x = 0;
    sphere.velocity_y = 0;
    sphere.vertical_velocity = 0;
    assert!(mission.spawn_possession(&player));
    assert_eq!(mission.player_mana, 900);
    mission.step_projectiles(&FlatWorld, &player);
    let impact_slot = mission
        .impacts
        .iter()
        .find(|impact| impact.active && impact.model == POSSESSION_IMPACT_MODEL)
        .expect("Possession creates its source model-12 ownership pulse")
        .source_entity_index;
    mission.step_impact_slot(&FlatWorld, &player, impact_slot);
    assert_eq!(
        mission.mana_spheres[0].incoming_owner_entity_index,
        player.entity_index
    );
    mission.step_mana_spheres(&FlatWorld, player.entity_index);
    assert_eq!(
        mission.mana_spheres[0].owner_entity_index,
        player.entity_index
    );
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::ManaSphereClaimed {
            sphere_id: id,
            owner_entity_index: 152,
            sound_id: POSSESSION_SOUND,
            ..
        } if *id == sphere_id
    )));

    let mut strong_claim = template.session(10_000, 1_000);
    strong_claim.possession_tier = 2;
    strong_claim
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
    let strong_sphere_slot = strong_claim.mana_spheres[0].source_entity_index;
    strong_claim.mana_spheres[0].velocity_x = 0;
    strong_claim.mana_spheres[0].velocity_y = 0;
    strong_claim.mana_spheres[0].vertical_velocity = 0;
    strong_claim.arena.slots[usize::from(strong_sphere_slot)].control_flags |= 0x4000_0040;
    assert!(strong_claim.spawn_possession(&player));
    strong_claim.step_projectiles(&FlatWorld, &player);
    let strong_impact_slot = strong_claim
        .impacts
        .iter()
        .find(|impact| impact.active && impact.model == POSSESSION_STRONG_IMPACT_MODEL)
        .expect("tier-two Possession creates the model-70 strong ownership pulse")
        .source_entity_index;
    strong_claim.step_impact_slot(&FlatWorld, &player, strong_impact_slot);
    assert_eq!(
        (
            strong_claim.mana_spheres[0].incoming_owner_entity_index,
            strong_claim.mana_spheres[0].incoming_possession_payload,
        ),
        (player.entity_index, 1),
        "sub_112D0 writes owner plus variant one to a mana sphere"
    );
    strong_claim.step_mana_spheres(&FlatWorld, player.entity_index);
    assert_eq!(
        strong_claim.mana_spheres[0].owner_entity_index,
        player.entity_index
    );
    assert_eq!(
        strong_claim.arena.slots[usize::from(strong_sphere_slot)].control_flags & 0x4020_0040,
        0x4020_0000,
        "variant one preserves unrelated flags, clears 0x40, and sets protection"
    );

    let weak_player = FlightState {
        entity_index: 77,
        ..player
    };
    strong_claim.possession_tier = 0;
    assert!(strong_claim.spawn_possession(&weak_player));
    strong_claim.step_projectiles(&FlatWorld, &weak_player);
    let weak_impact_slot = strong_claim
        .impacts
        .iter()
        .rev()
        .find(|impact| {
            impact.active
                && impact.model == POSSESSION_IMPACT_MODEL
                && impact.owner_entity_index == weak_player.entity_index
        })
        .expect("a later weak claimant creates model 12")
        .source_entity_index;
    strong_claim.step_impact_slot(&FlatWorld, &weak_player, weak_impact_slot);
    assert_eq!(
        (
            strong_claim.mana_spheres[0].incoming_owner_entity_index,
            strong_claim.mana_spheres[0].incoming_possession_payload,
        ),
        (weak_player.entity_index, 0)
    );
    let claim_event_count = strong_claim
        .events
        .iter()
        .filter(|event| matches!(event, Level1MissionEvent::ManaSphereClaimed { .. }))
        .count();
    strong_claim.step_mana_spheres(&FlatWorld, weak_player.entity_index);
    assert_eq!(
        (
            strong_claim.mana_spheres[0].owner_entity_index,
            strong_claim.mana_spheres[0].incoming_owner_entity_index,
            strong_claim.mana_spheres[0].incoming_possession_payload,
        ),
        (player.entity_index, 0, 0),
        "variant zero is consumed without replacing a protected strong owner"
    );
    assert_eq!(
        strong_claim
            .events
            .iter()
            .filter(|event| matches!(event, Level1MissionEvent::ManaSphereClaimed { .. }))
            .count(),
        claim_event_count
    );

    let mut attraction = template.session(10_000, 1_000);
    attraction.possession_tier = 1;
    for (source, position) in [
        (
            50,
            Position {
                x: 20_000,
                y: 19_616,
                z: 100,
            },
        ),
        (
            51,
            Position {
                x: 30_000,
                y: 30_000,
                z: 100,
            },
        ),
        (
            52,
            Position {
                x: 31_000,
                y: 31_000,
                z: 100,
            },
        ),
        (
            53,
            Position {
                x: 32_000,
                y: 32_000,
                z: 100,
            },
        ),
    ] {
        attraction
            .spawn_mana_sphere_from_death(&FlatWorld, source, position, 0, source, 300, 0)
            .unwrap();
        let sphere = attraction.mana_spheres.last_mut().unwrap();
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }
    assert!(attraction.spawn_possession(&player));
    attraction.step_projectiles(&FlatWorld, &player);
    let field = attraction
        .impacts
        .iter()
        .copied()
        .find(|impact| impact.model == POSSESSION_ATTRACTION_MODEL)
        .expect("tier-one collision creates action 59");
    let field_position = field.position;
    assert_eq!(
        field_position,
        Position {
            x: 20_000,
            y: 19_616,
            z: 128,
        },
        "source class-10 subtype-54 starts at the collided sphere centre"
    );
    attraction.mana_spheres[0].position = Position {
        x: field_position.x.wrapping_add(100),
        ..field_position
    };
    attraction.mana_spheres[1].position = Position {
        x: field_position.x.wrapping_add(3_840),
        ..field_position
    };
    attraction.mana_spheres[2].position = Position {
        y: field_position.y.wrapping_add(41),
        ..field_position
    };
    attraction.mana_spheres[3].position = Position {
        x: field_position.x.wrapping_add(20),
        ..field_position
    };
    attraction.mana_spheres[3].assigned_carrier_id = 999;
    attraction.begin_source_turn();
    attraction.dispatch_source_slot(
        &FlatWorld,
        &player,
        field.source_entity_index,
        false,
        false,
        None,
    );
    let mut source_order = attraction
        .mana_spheres
        .iter()
        .map(|sphere| sphere.source_entity_index)
        .collect::<Vec<_>>();
    source_order.sort_unstable();
    assert_eq!(
        attraction
            .arena
            .targeting
            .class_10_auxiliary()
            .collect::<Vec<_>>(),
        source_order
    );
    assert_eq!(
        attraction.impacts[1].life_ticks,
        POSSESSION_ATTRACTION_LIFE - 1
    );
    assert_eq!(
        (
            attraction.mana_spheres[0].assigned_carrier_id,
            attraction.mana_spheres[0].velocity_x,
            attraction.mana_spheres[0].velocity_y,
        ),
        (
            u32::from(field.source_entity_index),
            POSSESSION_ATTRACTION_MAX_SPEED,
            0,
        )
    );
    assert_eq!(
        attraction.mana_spheres[1].assigned_carrier_id, 0,
        "squared distance equal to the tier-one radius is excluded"
    );
    assert_eq!(
        (
            attraction.mana_spheres[2].assigned_carrier_id,
            attraction.mana_spheres[2].velocity_x,
            attraction.mana_spheres[2].velocity_y,
        ),
        (u32::from(field.source_entity_index), 41, 0)
    );
    assert_eq!(
        attraction.mana_spheres[3].assigned_carrier_id, 999,
        "a nonempty attraction mailbox is never overwritten"
    );
    let linked_hash = attraction.source_arena_hash_v1();
    let mut changed_link = attraction.clone();
    changed_link.mana_spheres[0].velocity_x -= 1;
    assert_ne!(changed_link.source_arena_hash_v1(), linked_hash);

    let attracted_slot = attraction.mana_spheres[0].source_entity_index;
    let before = attraction.mana_spheres[0];
    assert_eq!(
        before.position,
        Position {
            x: 20_100,
            y: 19_616,
            z: 128,
        }
    );
    attraction.dispatch_source_slot(&FlatWorld, &player, attracted_slot, false, false, None);
    let consumed = attraction
        .mana_spheres
        .iter()
        .find(|sphere| sphere.source_entity_index == attracted_slot)
        .unwrap();
    assert_eq!(consumed.assigned_carrier_id, 0);
    assert_eq!(
        (consumed.yaw, consumed.velocity_x, consumed.velocity_y),
        (1_536, -42, 0),
        "source atan/move vector for 100 units west at speed 42"
    );
    assert_eq!(
        (consumed.position.x, consumed.position.y, consumed.phase),
        (20_058, 19_616, before.phase.wrapping_add(1)),
        "action 41 consumes the field link and continues ordinary motion in the same dispatch"
    );
}

#[test]
fn possession_collision_skips_owned_sphere_and_reaches_next_map_row() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let owner = 152;
    let position = Position {
        x: 20_000,
        y: 20_000,
        z: 100,
    };
    mission
        .spawn_mana_sphere_from_death(&FlatWorld, 50, position, 0, 1, 300, owner)
        .unwrap();
    let sphere = mission.mana_spheres[0];
    let building = CollisionTarget {
        entity_index: 23,
        position,
        collision_half_width: 128,
        collision_vertical_offset: 0,
        collision_half_height: 128,
        active: true,
    };
    let mut map = RenderableMapChains::empty();
    map.sync_entity(RenderableMapSeed {
        entity_index: building.entity_index,
        active: true,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    map.sync_entity(RenderableMapSeed {
        entity_index: sphere.source_entity_index,
        active: true,
        x: position.x,
        y: position.y,
    })
    .unwrap();
    let projectile = PossessionProjectile {
        id: 1,
        source_entity_index: 200,
        owner_entity_index: owner,
        position,
        yaw: 0,
        pitch: 0,
        speed: 384,
        life_ticks: 21,
        tier: 0,
        output_subtype: POSSESSION_IMPACT_MODEL,
        attraction_radius_squared: 0,
        target_entity_index: 0,
        acquisition_initialized: true,
        active: true,
    };

    let hit = first_possession_source_map_hit(
        &map,
        projectile,
        &[building],
        &[(building.entity_index, building.entity_index)],
        &mission.mana_spheres,
    )
    .unwrap();
    assert_eq!(hit.entity_index, building.entity_index);
    assert_eq!(hit.kind, ProjectileCollisionKind::Building);
}

#[test]
fn possession_striking_building_spawns_exact_short_lived_top_marker() {
    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.initial_possession_targets = vec![
        CollisionTarget {
            entity_index: 23,
            position: Position {
                x: 20_000,
                y: 19_616,
                z: 50,
            },
            collision_half_width: 128,
            collision_vertical_offset: 200,
            collision_half_height: 256,
            active: true,
        },
        CollisionTarget {
            entity_index: 24,
            position: Position {
                x: 24_000,
                y: 19_616,
                z: 50,
            },
            collision_half_width: 128,
            collision_vertical_offset: 200,
            collision_half_height: 256,
            active: true,
        },
    ]
    .into_boxed_slice();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        player_color_index: 3,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        yaw: 0,
        effective_pitch: projectile_guidance_angles(
            Position {
                x: 20_000,
                y: 20_000,
                z: 100,
            },
            Position {
                x: 20_000,
                y: 19_616,
                z: 250,
            },
        )
        .1,
        ..FlightState::default()
    };

    assert!(mission.spawn_possession(&player));
    mission.step_projectiles(&FlatWorld, &player);
    let Level1Projectile::Possession(resolved_projectile) = mission.projectiles[0] else {
        unreachable!()
    };
    assert_eq!(resolved_projectile.target_entity_index, 23);

    assert!(mission.mana_spheres.is_empty());
    assert_eq!(mission.impacts.len(), 1);
    let impact = mission.impacts[0];
    assert_eq!(impact.model, POSSESSION_IMPACT_MODEL);
    assert_eq!(impact.life_ticks, POSSESSION_IMPACT_LIFE);
    assert_eq!(impact.owner_entity_index, player.entity_index);
    assert_eq!(impact.external_target_entity_index, 23);
    assert_eq!(
        impact.position,
        Position {
            x: 20_000,
            y: 19_616,
            z: 250,
        }
    );
    assert_eq!(impact.vertical_velocity, 0);
    assert!(
        mission
            .projectiles
            .iter()
            .all(|projectile| !projectile.active())
    );
    assert!(
        !mission
            .events
            .iter()
            .any(|event| matches!(event, Level1MissionEvent::ManaSphereSpawned { .. }))
    );
    assert_eq!(mission.possession_experience, 1);
    assert_eq!(
        (
            mission.projectile_accuracy_attempts,
            mission.projectile_accuracy_hits,
        ),
        (1, 0),
        "first-dispatch acquisition occurs after sub_65780 snapshots its comparison target"
    );
    let marker_hash = mission.source_arena_hash_v1();
    let mut changed_phase = mission.clone();
    changed_phase.impacts[0].phase = changed_phase.impacts[0].phase.wrapping_add(1);
    assert_ne!(changed_phase.source_arena_hash_v1(), marker_hash);
    let mut changed_accuracy = mission.clone();
    changed_accuracy.projectile_accuracy_hits =
        changed_accuracy.projectile_accuracy_hits.wrapping_sub(1);
    assert_ne!(changed_accuracy.source_arena_hash_v1(), marker_hash);
    assert_eq!(mission.possession_tier, 0);
    assert!(mission.possessed_buildings().is_empty());
    assert!(!mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: POSSESSION_SOUND,
            ..
        }
    )));
    let source_slot = impact.source_entity_index;
    mission.step_impact_slot(&FlatWorld, &player, source_slot);
    assert_eq!(
        (mission.impacts[0].phase, mission.impacts[0].animation_frame,),
        (1, POSSESSION_IMPACT_ANIMATION_LIMIT)
    );
    let first_view = mission
        .current_source_entity_view(
            &player,
            source_slot,
            Some(SourceEntityView::imported_record(
                mission.arena.slots[usize::from(source_slot)],
            )),
        )
        .unwrap();
    assert_eq!(first_view.phase, 1);
    assert!(mission.possessed_buildings().is_empty());
    mission.begin_source_turn();
    mission.dispatch_source_slot(&FlatWorld, &player, 23, false, false, None);
    assert_eq!(
        mission.possessed_buildings(),
        &[Level1PossessedBuilding {
            entity_index: 23,
            position: Position {
                x: 20_000,
                y: 19_616,
                z: 50,
            },
            owner_entity_index: 152,
            player_color_index: 3,
            render_parameter_index: 180,
            base_tmap: 99,
            render_mode: 0,
            logical_height: 400,
            active: true,
        }]
    );
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: POSSESSION_SOUND,
            source_entity_index: 152,
            position,
            ..
        } if *position == player.position
    )));
    for expected_phase in 2..=9 {
        mission.step_impact_slot(&FlatWorld, &player, source_slot);
        assert_eq!(mission.impacts[0].phase, expected_phase);
        assert_eq!(
            mission.impacts[0].animation_frame,
            POSSESSION_IMPACT_ANIMATION_LIMIT
        );
        assert!(mission.impacts[0].active);
    }
    mission.step_impact_slot(&FlatWorld, &player, source_slot);
    assert!(!mission.impacts[0].active);
    assert_eq!(
        (mission.impacts[0].phase, mission.impacts[0].animation_frame,),
        (10, POSSESSION_IMPACT_ANIMATION_LIMIT),
        "PossesHitMana increments its phase before the terminal life test"
    );

    for (tier, primary_model, radius_squared) in [
        (
            1,
            POSSESSION_IMPACT_MODEL,
            POSSESSION_ATTRACTION_TIER_ONE_RADIUS_SQUARED,
        ),
        (
            2,
            POSSESSION_STRONG_IMPACT_MODEL,
            POSSESSION_ATTRACTION_TIER_TWO_RADIUS_SQUARED,
        ),
    ] {
        let mut strong = template.session(10_000, 1_000);
        strong.arena.pool = Level1SourcePool::from_free_stack(&[302, 301, 300]).unwrap();
        strong.possession_tier = tier;
        assert!(strong.spawn_possession(&player));
        let Level1Projectile::Possession(projectile) = strong.projectiles[0] else {
            panic!("tiered Possession projectile");
        };
        assert_eq!(projectile.source_entity_index, 300);
        assert_eq!(
            (
                projectile.tier,
                projectile.output_subtype,
                projectile.attraction_radius_squared,
                strong.arena.slots[300].class,
                strong.arena.slots[300].model,
                strong.arena.slots[300].action,
            ),
            (
                tier.cast_unsigned(),
                if tier == 1 {
                    POSSESSION_ATTRACTION_MODEL
                } else {
                    69
                },
                radius_squared,
                POSSESSION_PROJECTILE_CLASS,
                POSSESSION_STRONG_PROJECTILE_MODEL,
                POSSESSION_STRONG_PROJECTILE_ACTION,
            )
        );
        let projectile_hash = strong.source_arena_hash_v1();
        let mut changed_projectile = strong.clone();
        let Level1Projectile::Possession(projectile) = &mut changed_projectile.projectiles[0]
        else {
            unreachable!()
        };
        projectile.attraction_radius_squared = projectile.attraction_radius_squared.wrapping_add(1);
        assert_ne!(changed_projectile.source_arena_hash_v1(), projectile_hash);

        strong.step_projectiles(&FlatWorld, &player);
        assert_eq!(strong.impacts.len(), 2);
        let primary = strong.impacts[0];
        let attraction = strong.impacts[1];
        assert_eq!(
            (
                primary.source_entity_index,
                primary.model,
                primary.payload,
                primary.life_ticks,
                attraction.source_entity_index,
                attraction.model,
                attraction.payload.cast_unsigned(),
                attraction.life_ticks,
            ),
            (
                301,
                primary_model,
                if tier == 2 {
                    POSSESSION_STRONG_IMPACT_PAYLOAD
                } else {
                    0
                },
                POSSESSION_IMPACT_LIFE,
                302,
                POSSESSION_ATTRACTION_MODEL,
                radius_squared,
                POSSESSION_ATTRACTION_LIFE,
            ),
            "tier {tier} must allocate its primary before action 59"
        );
        assert_eq!(
            (
                strong.arena.slots[usize::from(primary.source_entity_index)].class,
                strong.arena.slots[usize::from(primary.source_entity_index)].model,
                strong.arena.slots[usize::from(primary.source_entity_index)].action,
                strong.arena.slots[usize::from(attraction.source_entity_index)].class,
                strong.arena.slots[usize::from(attraction.source_entity_index)].model,
                strong.arena.slots[usize::from(attraction.source_entity_index)].action,
            ),
            (
                POSSESSION_IMPACT_CLASS,
                primary_model,
                if tier == 2 {
                    POSSESSION_STRONG_IMPACT_ACTION
                } else {
                    POSSESSION_IMPACT_ACTION
                },
                FIREBALL_IMPACT_CLASS,
                POSSESSION_ATTRACTION_MODEL,
                POSSESSION_ATTRACTION_ACTION,
            )
        );
        assert_eq!(
            attraction.entity_rng,
            next_rng16(302_u16.wrapping_add(low_u16(strong.global_rng)))
        );
        assert_eq!(strong.possession_experience, 1);
        assert_eq!(
            (
                strong.projectile_accuracy_attempts,
                strong.projectile_accuracy_hits,
            ),
            (2, 0),
            "each successful allocation records an attempt, but first-dispatch acquisition is not the entry snapshot"
        );
        assert!(!strong.projectiles[0].active());
        let attraction_view = strong
            .current_source_entity_view(
                &player,
                attraction.source_entity_index,
                Some(SourceEntityView::imported_record(
                    strong.arena.slots[usize::from(attraction.source_entity_index)],
                )),
            )
            .unwrap();
        let primary_view = strong
            .current_source_entity_view(
                &player,
                primary.source_entity_index,
                Some(SourceEntityView::imported_record(
                    strong.arena.slots[usize::from(primary.source_entity_index)],
                )),
            )
            .unwrap();
        assert_eq!(
            (
                primary_view.visible,
                attraction_view.visible,
                attraction_view.position,
                attraction_view.life,
                attraction_view.collision_half_width,
                attraction_view.collision_half_depth,
                attraction_view.collision_vertical_offset,
                attraction_view.collision_half_height,
            ),
            (
                false,
                false,
                attraction.position,
                i32::from(POSSESSION_ATTRACTION_LIFE),
                POSSESSION_ATTRACTION_COLLISION_HALF_WIDTH,
                POSSESSION_ATTRACTION_COLLISION_HALF_WIDTH,
                POSSESSION_ATTRACTION_COLLISION_VERTICAL_OFFSET,
                POSSESSION_ATTRACTION_COLLISION_HALF_HEIGHT,
            ),
            "models 12/70 and model54 remain gameplay-live but set the source no-draw bit"
        );
        if tier == 2 {
            strong.begin_source_turn();
            strong.dispatch_source_slot(
                &FlatWorld,
                &player,
                primary.source_entity_index,
                false,
                false,
                None,
            );
            let dispatched = strong
                .impacts
                .iter()
                .find(|impact| impact.id == primary.id)
                .unwrap();
            assert_eq!(
                (
                    dispatched.life_ticks,
                    dispatched.phase,
                    dispatched.animation_frame,
                    dispatched.payload,
                ),
                (
                    POSSESSION_IMPACT_LIFE - 1,
                    1,
                    POSSESSION_IMPACT_ANIMATION_LIMIT,
                    POSSESSION_STRONG_IMPACT_PAYLOAD,
                )
            );
            let mailbox = strong.take_building_possession_mailbox(23);
            assert_eq!(
                mailbox,
                Some((player.entity_index, 1)),
                "action 77 writes the caster plus variant one through sub_112D0"
            );
            let (owner_entity_index, payload) = mailbox.unwrap();
            strong.apply_building_possession(&player, 23, owner_entity_index, payload);
            assert_eq!(
                strong
                    .possessed_buildings()
                    .iter()
                    .find(|building| building.entity_index == 23)
                    .map(|building| building.owner_entity_index),
                Some(player.entity_index)
            );
            assert_ne!(strong.arena.slots[23].control_flags & 0x0020_0000, 0);
            let claimed_building = strong.possessed_buildings().to_vec();
            let claimed_flags = strong.arena.slots[23].control_flags;
            let claimed_event_count = strong.events.len();
            strong.apply_building_possession(
                &player,
                23,
                player.entity_index,
                POSSESSION_STRONG_IMPACT_PAYLOAD.cast_unsigned(),
            );
            assert_eq!(strong.possessed_buildings(), claimed_building);
            assert_eq!(strong.arena.slots[23].control_flags, claimed_flags);
            assert_eq!(
                strong.events.len(),
                claimed_event_count,
                "a same-owner strong mailbox is idempotent"
            );
            strong.apply_building_possession(&player, 23, 77, 0);
            assert_eq!(strong.possessed_buildings(), claimed_building);
            assert_eq!(strong.arena.slots[23].control_flags, claimed_flags);
            assert_eq!(
                strong.events.len(),
                claimed_event_count,
                "a weak mailbox cannot replace a variant-one protected owner"
            );

            let strong_index = strong
                .impacts
                .iter()
                .position(|impact| impact.id == primary.id)
                .unwrap();
            strong.impacts[strong_index].life_ticks = -1;
            strong.impacts[strong_index].phase = 9;
            strong.impacts[strong_index].animation_frame = POSSESSION_IMPACT_ANIMATION_LIMIT;
            strong.dispatch_source_slot(
                &FlatWorld,
                &player,
                primary.source_entity_index,
                false,
                false,
                None,
            );
            assert_eq!(
                (
                    strong.impacts[strong_index].life_ticks,
                    strong.impacts[strong_index].phase,
                    strong.impacts[strong_index].animation_frame,
                    strong.impacts[strong_index].active,
                ),
                (-2, 10, POSSESSION_IMPACT_ANIMATION_LIMIT, false),
                "sub_32120 increments phase before its terminal signed post-decrement"
            );
            assert_eq!(strong.take_building_possession_mailbox(23), None);
        }
    }

    let mut secondary_exhausted = template.session(10_000, 1_000);
    secondary_exhausted.arena.pool = Level1SourcePool::from_free_stack(&[301, 300]).unwrap();
    secondary_exhausted.possession_tier = 2;
    assert!(secondary_exhausted.spawn_possession(&player));
    secondary_exhausted.step_projectiles(&FlatWorld, &player);
    assert_eq!(
        secondary_exhausted
            .impacts
            .iter()
            .map(|impact| (impact.source_entity_index, impact.model))
            .collect::<Vec<_>>(),
        [(301, POSSESSION_STRONG_IMPACT_MODEL)]
    );
    assert_eq!(secondary_exhausted.possession_experience, 0);
    assert_eq!(
        (
            secondary_exhausted.projectile_accuracy_attempts,
            secondary_exhausted.projectile_accuracy_hits,
        ),
        (1, 0),
        "primary success records an attempt even when the entry target is empty and secondary allocation fails"
    );
    assert!(!secondary_exhausted.projectiles[0].active());

    let mut tier_zero_exhausted = template.session(10_000, 1_000);
    tier_zero_exhausted.arena.pool = Level1SourcePool::from_free_stack(&[300]).unwrap();
    assert!(tier_zero_exhausted.spawn_possession(&player));
    tier_zero_exhausted.step_projectiles(&FlatWorld, &player);
    assert!(tier_zero_exhausted.impacts.is_empty());
    assert_eq!(tier_zero_exhausted.possession_experience, 0);
    assert_eq!(
        (
            tier_zero_exhausted.projectile_accuracy_attempts,
            tier_zero_exhausted.projectile_accuracy_hits,
        ),
        (0, 0)
    );
    assert!(
        tier_zero_exhausted.projectiles[0].active(),
        "tier-zero CastPosses disables only after its output allocation succeeds"
    );

    let mut preseeded_target = template.session(10_000, 1_000);
    assert!(preseeded_target.spawn_possession(&player));
    let Level1Projectile::Possession(projectile) = &mut preseeded_target.projectiles[0] else {
        unreachable!()
    };
    projectile.acquisition_initialized = true;
    projectile.target_entity_index = 23;
    preseeded_target.step_projectiles(&FlatWorld, &player);
    assert_eq!(
        (
            preseeded_target.projectile_accuracy_attempts,
            preseeded_target.projectile_accuracy_hits,
            preseeded_target.possession_experience,
        ),
        (1, 1, 1),
        "a matching target present at dispatch entry increments both sub_65780 counters"
    );

    let mut mismatched_target = template.session(10_000, 1_000);
    assert!(mismatched_target.spawn_possession(&player));
    let Level1Projectile::Possession(projectile) = &mut mismatched_target.projectiles[0] else {
        unreachable!()
    };
    projectile.acquisition_initialized = true;
    projectile.target_entity_index = 24;
    mismatched_target.step_projectiles(&FlatWorld, &player);
    assert_eq!(
        (
            mismatched_target.projectile_accuracy_attempts,
            mismatched_target.projectile_accuracy_hits,
            mismatched_target.possession_experience,
        ),
        (1, 0, 1),
        "a successful output increments attempts, but a different live source id misses"
    );
}

#[test]
fn possession_climbs_rising_terrain_without_terminating() {
    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.initial_possession_targets = Vec::new().into_boxed_slice();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        yaw: 0,
        ..FlightState::default()
    };
    assert!(mission.spawn_possession(&player));
    let source_slot = mission.projectiles[0].source_entity_index();

    mission.step_projectile_slot(
        &RaisedMaterialWorld {
            ground_height: 500,
            material_mask: 0,
        },
        &player,
        source_slot,
    );

    let Level1Projectile::Possession(projectile) = mission.projectiles[0] else {
        panic!("Possession remains a possession projectile");
    };
    assert!(projectile.active);
    assert!(projectile.acquisition_initialized);
    assert_eq!(projectile.target_entity_index, 0);
    assert_eq!(projectile.position.z, 500);
    assert_eq!(
        projectile.life_ticks,
        POSSESSION_PROJECTILE_LIFETIME_TICKS - 1
    );
    assert!(mission.impacts.is_empty());
}

#[test]
fn expired_possession_spawns_model_twelve_without_mailbox_or_experience() {
    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.initial_possession_targets = Vec::new().into_boxed_slice();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 500,
        },
        yaw: 0,
        ..FlightState::default()
    };

    assert!(mission.spawn_possession(&player));
    let Level1Projectile::Possession(projectile) = mission.projectiles.last_mut().unwrap() else {
        panic!("spawned possession projectile");
    };
    projectile.life_ticks = 0;
    mission.step_projectiles(&FlatWorld, &player);

    assert_eq!(mission.possession_experience, 0);
    assert_eq!(mission.possession_tier, 0);
    // The name is matrix-bound until PLAN-29. The source terminal branch
    // disables an expired projectile without allocating any class-10 row.
    assert!(mission.impacts.is_empty());
    assert!(!mission.projectiles.last().unwrap().active());
    assert!(mission.building_mailboxes.is_empty());
    assert!(mission.possessed_buildings().is_empty());
}
