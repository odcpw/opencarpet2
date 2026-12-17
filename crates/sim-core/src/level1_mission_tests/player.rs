fn install_test_player_source(mission: &mut Level1MissionState, source_entity_index: u16) {
    let global_rng_low =
        u16::try_from(mission.global_rng & u32::from(u16::MAX)).expect("masked source RNG");
    mission.arena.pool.occupants[usize::from(source_entity_index)] =
        Some(SourceOccupant::ImportedLive);
    mission.arena.pool.disabled[usize::from(source_entity_index)] = false;
    mission.arena.pool.replaceable[usize::from(source_entity_index)] = false;
    mission
        .arena
        .pool
        .free_stack
        .retain(|slot| *slot != source_entity_index);
    mission.arena.slots[usize::from(source_entity_index)] = SourceSlot {
        index: source_entity_index,
        active: true,
        class: 3,
        model: 0,
        action: 0,
        phase: 0,
        entity_rng: source_entity_index.wrapping_add(global_rng_low),
        control_flags: 8,
    };
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one named source-order lifecycle discriminator must remain atomic"
)]
fn lethal_hostile_mailbox_skips_regeneration_and_session_reset_restores_player() {
    let template = Level1MissionTemplate::decode_with_runtime_context(
        &authored_bytes(),
        &FlatWorld,
        19_577,
        0,
        &[105, 104, 103, 102, 101, 100],
    )
    .unwrap();
    let mut mission = template.session(499, 1_000);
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
    let impact_id = 80;
    let impact_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireballImpact(impact_id))
        .expect("lower hostile impact source slot");
    assert_eq!(impact_slot, 100);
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

    mission.step(&FlatWorld, &player);

    assert_eq!(mission.player_life, -1);
    assert!(mission.player_dead());
    assert_eq!(mission.player_action, PLAYER_ACTION_DYING);
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::PlayerDamaged {
            damage,
            life: -1,
        } if *damage == i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    )));
    assert!(mission.events.contains(&Level1MissionEvent::PlayerDied));

    let dead_turn_rng = mission.global_rng;
    mission.source_turn_counter = 5;
    mission.begin_source_turn();
    assert_eq!(
        mission.global_rng,
        next_rng32(dead_turn_rng),
        "UpdateEntities stores its turn-start draw before the live action-2 dispatcher"
    );
    assert!(mission.source_turn_active);

    let castle_holder = enable_castle_holder_source(&mut mission);
    let speed_actor_index = mission
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .unwrap();
    if mission.actors[speed_actor_index].source_entity_index == 0 {
        let authored_index = mission.actors[speed_actor_index].authored_index;
        let source_entity_index = mission
            .allocate_source_slot(SourceOccupant::Authored(authored_index))
            .unwrap();
        bind_dynamic_source_record(
            &mut mission.arena.slots,
            source_entity_index,
            SourceOccupant::Authored(authored_index),
            mission.global_rng,
        );
        mission.actors[speed_actor_index].source_entity_index = source_entity_index;
    }
    let speed_holder = mission.actors[speed_actor_index].source_entity_index;
    mission.actors[speed_actor_index].active = true;
    mission.actors[speed_actor_index].collected = true;
    mission.actors[speed_actor_index].action =
        SPELL_HOLDER_ACTIONS[usize::from(SPEED_SPELL_FAMILY)];
    mission.actors[speed_actor_index].state_value = 0;
    let owned_sphere = mission
        .spawn_mana_sphere_from_death(
            &FlatWorld,
            10,
            player.position,
            0,
            0,
            500,
            player.entity_index,
        )
        .unwrap();
    let mut retired_sphere = *mission
        .mana_spheres
        .iter()
        .find(|sphere| sphere.id == owned_sphere)
        .unwrap();
    retired_sphere.id = retired_sphere.id.wrapping_add(10_000);
    retired_sphere.source_entity_index = 998;
    retired_sphere.active = false;
    retired_sphere.pending_delete = true;
    mission.mana_spheres.push(retired_sphere);
    let mut context = FlightContext {
        spell_fire: Some(crate::SpellFireContext::default()),
        ..FlightContext::default()
    };
    mission.sync_collected_spell_holders(&mut context);
    mission.capture_spell_holder_active_values(&context);
    mission.set_player_menu_state(5);
    let fire = context.spell_fire.as_ref().unwrap();
    assert_eq!(
        (
            fire.enabled_holder_indices[usize::from(CASTLE_SPELL_FAMILY)],
            fire.enabled_holder_indices[usize::from(SPEED_SPELL_FAMILY)],
        ),
        (castle_holder, speed_holder)
    );
    assert_eq!(
        mission
            .mana_spheres()
            .iter()
            .find(|sphere| sphere.id == retired_sphere.id)
            .unwrap()
            .owner_entity_index,
        player.entity_index,
        "the live class-10/model-39 walk does not rewrite a retired typed row"
    );
    mission.arena.slots[usize::from(player.entity_index)].entity_rng = 0x1234;
    let hash_before_contact = mission.source_arena_hash_v1();
    let mut dying_player = FlightState {
        position: Position {
            z: PLAYER_COLLISION_VERTICAL_OFFSET,
            ..player.position
        },
        tick: 6,
        ..player
    };
    let burst_position = Position {
        x: dying_player.position.x.wrapping_add(17),
        y: dying_player.position.y.wrapping_sub(19),
        z: dying_player.position.z.wrapping_add(23),
    };
    mission.advance_player_lifecycle_after_flight_with_proposed(
        &FlatWorld,
        &mut dying_player,
        &mut context,
        burst_position,
    );
    assert_eq!(mission.player_action, PLAYER_ACTION_BANISHED);
    assert_eq!(mission.player_action_timer, PLAYER_BANISHED_ACTION_TIMER);
    assert_eq!(mission.player_fall_velocity, -2);
    assert!(mission.player_menu_close_requested);
    assert!(mission.player_notification_active);
    assert_eq!(
        (
            mission.player_notification_id,
            mission.player_notification_state,
        ),
        (PLAYER_DIED_NOTIFICATION_ID, PLAYER_DIED_NOTIFICATION_STATE)
    );
    assert_eq!(
        mission.player_notification_timer,
        PLAYER_DIED_NOTIFICATION_TIMER
    );
    assert_eq!(mission.player_killer_score_awards(), 0);
    assert_eq!(mission.source_pool_replaceable_cursor(), -1);
    let burst = *mission.death_bursts().last().unwrap();
    assert_eq!(
        burst.position, burst_position,
        "action 2 constructs its burst from the direct flight body's proposed axis"
    );
    assert_eq!(
        (
            burst.max_life,
            burst.life_ticks,
            burst.subspell_index,
            burst.control_flags & (SOURCE_REPLACEABLE_FLAG | SOURCE_DYNAMIC_LIGHT_FLAG),
        ),
        (
            PLAYER_DEATH_BURST_MAX_LIFE,
            1,
            PLAYER_DEATH_BURST_SUBSPELL_INDEX,
            SOURCE_REPLACEABLE_FLAG | SOURCE_DYNAMIC_LIGHT_FLAG,
        ),
        "NewAdd0A01 installs exact action-1 burst lifetime, subspell, replacement, and light flags"
    );
    let burst_source = mission.arena.slots[usize::from(burst.source_entity_index)];
    assert_eq!(
        (
            burst_source.class,
            burst_source.model,
            burst_source.action,
            burst_source.control_flags,
        ),
        (
            DEATH_BURST_CLASS,
            DEATH_BURST_MODEL,
            DEATH_BURST_ACTION,
            burst.control_flags,
        )
    );
    assert!(mission.dynamic_lights().iter().any(|light| {
        light.active
            && light.source_entity_index == burst.source_entity_index
            && light.position == burst.position
            && light.intensity == PLAYER_DEATH_BURST_DYNAMIC_LIGHT_RADIUS
            && light.jitter_range == PLAYER_DEATH_BURST_DYNAMIC_LIGHT_KIND
            && light.linked
    }));
    assert!(
        mission
            .arena
            .map_chains
            .entity_chain(
                burst.position.x.to_be_bytes()[0],
                burst.position.y.to_be_bytes()[0],
            )
            .contains(&burst.source_entity_index),
        "NewAdd0A01 inserts the burst into the live source map chain"
    );
    assert_eq!(
        mission.arena.slots[usize::from(player.entity_index)].entity_rng,
        0x810e
    );
    let released = |source_entity_index| {
        mission
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == source_entity_index)
            .unwrap()
    };
    let castle = released(castle_holder);
    assert_eq!(
        (
            castle.action,
            castle.position,
            castle.life,
            castle.collected
        ),
        (
            SPELL_WORLD_PICKUP_ACTIONS[usize::from(CASTLE_SPELL_FAMILY)],
            Position {
                x: dying_player.position.x.wrapping_add_signed(147),
                y: dying_player.position.y.wrapping_add_signed(-174),
                z: dying_player.position.z,
            },
            225,
            false,
        )
    );
    let speed = released(speed_holder);
    assert_eq!(
        (speed.action, speed.position, speed.life, speed.collected),
        (
            SPELL_WORLD_PICKUP_ACTIONS[usize::from(SPEED_SPELL_FAMILY)],
            Position {
                x: dying_player.position.x.wrapping_add_signed(240),
                y: dying_player.position.y.wrapping_add_signed(-49),
                z: dying_player.position.z,
            },
            208,
            false,
        )
    );
    let moved_castle_position = Position {
        x: castle.position.x.wrapping_add(512),
        ..castle.position
    };
    mission
        .actors
        .iter_mut()
        .find(|actor| actor.source_entity_index == castle_holder)
        .unwrap()
        .position = moved_castle_position;
    assert_eq!(
        mission
            .current_source_entity_view(&dying_player, castle_holder, None)
            .unwrap()
            .position,
        moved_castle_position,
        "released-holder history must not shadow later live actor movement"
    );
    let fire = context.spell_fire.as_ref().unwrap();
    assert_eq!(
        (
            fire.enabled_holder_indices[usize::from(CASTLE_SPELL_FAMILY)],
            fire.enabled_holder_indices[usize::from(SPEED_SPELL_FAMILY)],
        ),
        (1, 1),
        "valid holder rows are rewritten to the source literal one"
    );
    let marker = mission.player_death_marker().unwrap();
    assert_eq!(marker.trigger_player_entity_index, player.entity_index);
    assert_eq!(
        (
            marker.dispatch_phase,
            marker.constructor_phase,
            marker.byte_38,
            marker.max_life,
            marker.life,
            marker.particle_parameter_index,
        ),
        (
            marker.source_entity_index.to_le_bytes()[0],
            u32::from(marker.source_entity_index % 11),
            PLAYER_DEATH_MARKER_BYTE_38,
            PLAYER_DEATH_MARKER_LIFE,
            PLAYER_DEATH_MARKER_LIFE,
            PLAYER_DEATH_MARKER_PARTICLE_PARAMETER,
        )
    );
    let marker_source = mission.arena.slots[usize::from(marker.source_entity_index)];
    assert_eq!(
        (
            marker_source.class,
            marker_source.model,
            marker_source.action,
        ),
        (
            PLAYER_DEATH_MARKER_CLASS,
            PLAYER_DEATH_MARKER_MODEL,
            PLAYER_DEATH_MARKER_ACTION,
        )
    );
    assert!(
        mission
            .arena
            .map_chains
            .entity_chain(
                marker.position.x.to_be_bytes()[0],
                marker.position.y.to_be_bytes()[0],
            )
            .contains(&marker.source_entity_index),
        "sub_501D0 inserts the action-42 marker into the source map chain"
    );
    let marker_view = mission
        .current_source_entity_view(&dying_player, marker.source_entity_index, None)
        .unwrap();
    assert_eq!(
        (
            marker_view.position,
            marker_view.phase,
            marker_view.max_life,
            marker_view.life,
            marker_view.owner_entity_index,
        ),
        (
            marker.position,
            marker.dispatch_phase,
            PLAYER_DEATH_MARKER_LIFE,
            PLAYER_DEATH_MARKER_LIFE,
            0,
        ),
        "the source view projects the live marker rather than a default fallback"
    );
    assert_eq!(
        mission
            .mana_spheres()
            .iter()
            .find(|sphere| sphere.id == owned_sphere)
            .unwrap()
            .owner_entity_index,
        marker.source_entity_index,
        "model-39 owner relation redirects only after marker allocation"
    );
    let source_sprites = mission
        .source_sprite_dispositions(&dying_player)
        .expect("typed dying-player source sprites");
    let redirected_sphere = source_sprites
        .iter()
        .find_map(|disposition| match disposition {
            SourceSpriteDisposition::Render(submission)
                if submission.source_entity_index
                    == mission
                        .mana_spheres()
                        .iter()
                        .find(|sphere| sphere.id == owned_sphere)
                        .unwrap()
                        .source_entity_index =>
            {
                Some(*submission)
            }
            _ => None,
        })
        .expect("redirected sphere has a typed compositor submission");
    assert_eq!(
        (
            redirected_sphere.render_parameter_index,
            redirected_sphere.base_tmap,
            redirected_sphere.palette_owner,
        ),
        (
            MANA_SPHERE_NEUTRAL_RENDER_BASE
                + u16::from(mana_sphere_size_ordinal(
                    mission
                        .mana_spheres()
                        .iter()
                        .find(|sphere| sphere.id == owned_sphere)
                        .unwrap()
                        .mana,
                )),
            MANA_SPHERE_NEUTRAL_BASE_TMAP,
            SourceSpritePaletteOwner::NightLevel,
        ),
        "a class-10 death-marker owner relation remains visually neutral"
    );
    let marker_submission = source_sprites
        .iter()
        .find_map(|disposition| match disposition {
            SourceSpriteDisposition::Render(submission)
                if submission.source_entity_index == marker.source_entity_index =>
            {
                Some(*submission)
            }
            _ => None,
        })
        .expect("death marker reaches the production compositor");
    assert_eq!(
        (
            marker_submission.class,
            marker_submission.model,
            marker_submission.action,
            marker_submission.render_parameter_index,
            marker_submission.base_tmap,
            marker_submission.render_mode,
            marker_submission.logical_height,
        ),
        (10, 40, 42, 65, 81, 0, 200)
    );
    assert_eq!(
        mission.arena.slots[usize::from(player.entity_index)].control_flags & 0x20,
        0x20
    );
    assert_ne!(mission.source_arena_hash_v1(), hash_before_contact);
    let trace = mission
        .player_lifecycle_trace()
        .iter()
        .map(|entry| entry.step)
        .collect::<Vec<_>>();
    assert_eq!(
        &trace[..6],
        &[
            PLAYER_LIFECYCLE_TRACE_PALETTE_REQUEST,
            PLAYER_LIFECYCLE_TRACE_MENU_CLOSE,
            PLAYER_LIFECYCLE_TRACE_REBUILD,
            PLAYER_LIFECYCLE_TRACE_SCORE_CHECK,
            PLAYER_LIFECYCLE_TRACE_MAILBOX_CLEAR,
            PLAYER_LIFECYCLE_TRACE_NOTIFICATION,
        ]
    );
    assert_eq!(
        (
            mission.player_lifecycle_trace()[0].detail,
            mission.player_lifecycle_trace()[1].detail,
        ),
        (i32::from(PLAYER_BANISHED_PALETTE_REQUEST), 5),
        "action 2 requests the phase palette before conditionally closing menu state 5"
    );
    assert_eq!(
        &trace[6..32],
        &[PLAYER_LIFECYCLE_TRACE_HOLDER_FAMILY; 26],
        "all 26 source holder families are visited in table order"
    );
    assert_eq!(
        &trace[32..],
        &[
            PLAYER_LIFECYCLE_TRACE_MARKER_RESULT,
            PLAYER_LIFECYCLE_TRACE_REDIRECT,
            PLAYER_LIFECYCLE_TRACE_HIDE,
            PLAYER_LIFECYCLE_TRACE_ALLOCATOR_DECREMENT,
        ],
        "contact order remains observable after the holder loop"
    );
    assert_eq!(
        mission.player_lifecycle_trace()[3].detail,
        -i32::from(mission.player_killer_entity_index()),
        "the reachable non-player killer does not receive player score"
    );

    mission.advance_exit_palette_frame();
    assert_eq!(mission.exit_palette_effect, PLAYER_BANISHED_PALETTE_EFFECT);
    let mut palette = [0_u8; 768];
    palette[3..6].copy_from_slice(&[9, 30, 60]);
    assert_eq!(
        &mission.effective_palette_rgb6(&palette)[3..6],
        &[33, 33, 33],
        "palette request seven is consumed into exact RGB6 grayscale"
    );
    let action_timer = mission.player_action_timer;
    dying_player.recoil_speed = 123;
    dying_player.effective_pitch = 321;
    let expected_entity_roll = i16::try_from(heading_for_positions(
        dying_player.position,
        Position {
            x: 19_000,
            ..player.position
        },
    ))
    .unwrap();
    let yaw_before = dying_player.yaw;
    mission.advance_player_lifecycle_after_flight(&FlatWorld, &mut dying_player, &mut context);
    assert_eq!(mission.player_action_timer, action_timer);
    assert!(mission.player_banished_camera_active);
    assert_eq!(mission.player_entity_roll, expected_entity_roll);
    assert!(
        angle_distance(i32::from(dying_player.yaw), i32::from(yaw_before)).unsigned_abs() <= 22
    );
    assert_eq!(dying_player.recoil_speed, 0);
    assert_eq!(dying_player.position.z, 0);
    assert_eq!(
        (
            dying_player.display_pitch,
            dying_player.effective_pitch,
            dying_player.pitch_accumulator,
            dying_player.roll_accumulator,
        ),
        (0, 321, 0, 0),
        "action 3 clears controller pitch without erasing the distinct effective pitch"
    );
    let mut no_killer = mission.clone();
    no_killer.player_killer_entity_index = 0;
    let mut no_killer_player = FlightState {
        yaw: 2_046,
        effective_pitch: -222,
        position: Position {
            x: 12_000,
            y: 13_000,
            z: 777,
        },
        ..dying_player
    };
    no_killer.advance_player_lifecycle_after_flight(
        &FlatWorld,
        &mut no_killer_player,
        &mut context,
    );
    assert_eq!(
        (
            no_killer_player.yaw,
            no_killer_player.position.z,
            no_killer_player.effective_pitch,
            no_killer_player.pitch_accumulator,
            no_killer_player.roll_accumulator,
        ),
        (3, 256, -222, 0, 0),
        "the no-killer action-3 branch adds yaw five and one terrain high byte"
    );
    let lifecycle_hash = mission.player_lifecycle_hash_v2(&dying_player, &context);
    let mut changed_mission = mission.clone();
    changed_mission.player_killer_entity_index ^= 1;
    assert_ne!(
        changed_mission.player_lifecycle_hash_v2(&dying_player, &context),
        lifecycle_hash
    );
    let mut changed_player = dying_player;
    changed_player.recoil_speed = 1;
    assert_ne!(
        mission.player_lifecycle_hash_v2(&changed_player, &context),
        lifecycle_hash
    );
    let mut changed_context = context.clone();
    changed_context
        .spell_fire
        .as_mut()
        .unwrap()
        .left_holder_index = 77;
    assert_ne!(
        mission.player_lifecycle_hash_v2(&dying_player, &changed_context),
        lifecycle_hash
    );

    let reset = template.session(499, 1_000);
    assert_eq!(reset.player_life, 499);
    assert_eq!(reset.player_pending_damage, 0);
    assert_eq!(reset.player_pending_attacker, 0);
    assert_eq!(reset.player_life_regen_cooldown, 0);
    assert!(!reset.player_dead());
    assert_eq!(reset.player_action, PLAYER_ACTION_ACTIVE);
    assert!(reset.player_death_marker().is_none());

    let mut qualifying = template.session(499, 1_000);
    qualifying.player_action = PLAYER_ACTION_DYING;
    qualifying.player_killer_entity_index = player.entity_index;
    qualifying.arena.slots[usize::from(player.entity_index)].active = false;
    qualifying.arena.slots[usize::from(player.entity_index)].class = 3;
    qualifying.arena.slots[usize::from(player.entity_index)].model = 0;
    let mut scored_player = FlightState {
        player_color_index: 6,
        position: Position {
            z: PLAYER_COLLISION_VERTICAL_OFFSET,
            ..player.position
        },
        ..player
    };
    qualifying.begin_source_turn();
    qualifying.advance_player_lifecycle_after_flight(
        &FlatWorld,
        &mut scored_player,
        &mut FlightContext::default(),
    );
    assert_eq!(
        (
            qualifying.player_score_for(player.entity_index, 6),
            qualifying.player_score_for(player.entity_index, 0),
            qualifying.player_score_for(10, 6),
        ),
        (1, 0, 0),
        "the nonzero class-3/model-0 pointer qualifies even after its source row deactivates"
    );
}

#[test]
fn player_hit_reaction_matches_source_rng_recoil_timers_and_mailbox_clear() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 1_000,
        },
        ..FlightState::default()
    };
    let attacker_position = Position {
        x: 19_000,
        y: 20_000,
        z: 500,
    };
    mission.set_external_collision_targets([CollisionTarget {
        entity_index: 10,
        position: attacker_position,
        collision_half_width: 85,
        collision_vertical_offset: 100,
        collision_half_height: 51,
        active: true,
    }]);
    let seed = 0x1234;
    mission.arena.slots[usize::from(player.entity_index)].entity_rng = seed;
    mission.submit_player_damage(i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage), 10);

    mission.begin_source_turn();
    mission.dispatch_source_slot(&FlatWorld, &player, player.entity_index, false, false, None);

    let expected_rng = next_rng16(seed);
    let reaction = mission
        .take_player_hit_reaction()
        .expect("player source dispatch installs one reaction");
    assert_eq!(
        reaction,
        PlayerHitReaction {
            attacker_entity_index: 10,
            raw_damage: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
            applied_damage: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
            recoil_yaw: i16::try_from(heading_for_positions(attacker_position, player.position))
                .unwrap(),
            recoil_pitch: pitch_for_delta(
                i32::try_from(wrapping_xy_distance(attacker_position, player.position)).unwrap(),
                i32::from(player.position.z.wrapping_sub(attacker_position.z)),
            ),
            recoil_speed: 50,
            pain_sound_id: PLAYER_PAIN_SOUND_BASE + (expected_rng & 3),
            hit_frame_ticks: PLAYER_HIT_FRAME_TICKS,
            regen_block_ticks: PLAYER_REGEN_BLOCK_TICKS,
            hit_aux_ticks: PLAYER_HIT_AUX_TICKS,
            survived_feedback: PLAYER_SURVIVED_FEEDBACK,
            killer_entity_index: 0,
            lethal: false,
        }
    );
    assert_eq!(
        mission.arena.slots[usize::from(player.entity_index)].entity_rng,
        expected_rng
    );
    assert_eq!(mission.player_life, 9_500);
    assert_eq!(
        mission.player_pending_damage, 500,
        "nonlethal source hits retain their payload"
    );
    assert_eq!(mission.player_pending_attacker, 0);
    assert_eq!(mission.player_life_regen_cooldown, 15);
    assert_eq!(mission.player_hit_frame_ticks, 4);
    assert_eq!(mission.player_hit_aux_ticks, 63);
    assert_eq!(mission.player_survived_feedback, PLAYER_SURVIVED_FEEDBACK);
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id,
            source_entity_index,
            position,
            ..
        } if *sound_id == reaction.pain_sound_id
            && *source_entity_index == player.entity_index
            && *position == player.position
    )));

    assert!(mission.take_player_hit_reaction().is_none());
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one named mailbox-entry discriminator covers every retained field"
)]
fn lethal_player_hit_retains_source_mailbox_and_records_killer_and_death_sound() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(499, 1_000);
    let mut player = FlightState {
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
    mission.submit_player_damage(i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage), 10);

    mission.begin_source_turn();
    let position_before_flight = player.position;
    let mana_before_flight = mission.player_mana;
    mission.prepare_player_action_before_flight(&mut player);
    assert_eq!(mission.player_action, PLAYER_ACTION_ACTIVE);
    assert_eq!(mission.player_life, -1);
    assert_eq!(player.recoil_speed, 50);
    let mut flight_context = FlightContext::default();
    let flight = crate::step_outer_turn_with_context(
        &mut player,
        crate::PlayerCommand::default(),
        0,
        FlightProfile {
            passive_vertical_step: 0,
            ..FlightProfile::OUTDOOR
        },
        &FlatWorld,
        &mut flight_context,
    );
    assert_ne!(
        player.position, position_before_flight,
        "the pre-flight mailbox recoil moves the player in the same action-0 turn"
    );
    let flight_proposed = flight.last().map_or(player.position, |pass| pass.proposed);
    mission.advance_player_lifecycle_after_flight_with_proposed(
        &FlatWorld,
        &mut player,
        &mut flight_context,
        flight_proposed,
    );
    assert_eq!(mission.player_action, PLAYER_ACTION_DYING);
    mission.dispatch_source_slot(&FlatWorld, &player, player.entity_index, true, true, None);
    assert_eq!(mission.player_mana, mana_before_flight);
    assert!(
        mission.projectiles.is_empty(),
        "lethal action-0 skips regeneration and spell dispatch after the flight body"
    );

    let reaction = mission.take_player_hit_reaction().unwrap();
    assert!(reaction.lethal);
    assert_eq!(reaction.killer_entity_index, 10);
    assert_eq!(mission.player_killer_entity_index(), 10);
    assert_eq!(
        mission.player_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(mission.player_pending_attacker, 10);
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: PLAYER_DEATH_SOUND,
            source_entity_index,
            position,
            ..
        } if *source_entity_index == player.entity_index && *position == player.position
    )));

    mission.player_spell_holder_registry[0] = 1;
    mission.arena.slots[1].action = 12;
    mission.arena.slots[1].control_flags |= 1;
    mission.arena.slots[usize::from(player.entity_index)].entity_rng = 0x1234;
    let mut retry = mission.clone();
    retry.player_fall_velocity = 0;
    retry.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    let mut retry_player = FlightState {
        position: Position {
            z: PLAYER_COLLISION_VERTICAL_OFFSET,
            ..player.position
        },
        ..player
    };
    let mut context = FlightContext::default();
    let rebuilds_before = retry.source_pool_rebuild_count;
    retry.advance_player_lifecycle_after_flight(&FlatWorld, &mut retry_player, &mut context);
    assert_eq!(retry.player_action, PLAYER_ACTION_DYING);
    assert!(retry.player_death_marker().is_none());
    assert_eq!(retry.source_pool_rebuild_count, rebuilds_before + 1);
    assert_eq!(retry.source_pool_replaceable_cursor(), -2);
    assert_eq!(
        retry.player_notification_timer,
        PLAYER_DIED_NOTIFICATION_TIMER
    );
    let first_literal_holder = retry.released_spell_holders()[0]
        .expect("literal source pointer one is a valid holder row");
    let expected_x_rng = next_rng16(0x1234);
    let expected_second_rng = next_rng16(expected_x_rng);
    let expected_life_rng = next_rng16(expected_second_rng);
    assert_eq!(
        (
            first_literal_holder.position,
            first_literal_holder.action,
            first_literal_holder.life,
            retry.player_source_entity_rng(player.entity_index),
        ),
        (
            Position {
                x: retry_player.position.x.wrapping_add_signed(
                    i16::try_from(i32::from(expected_x_rng & 0x01ff) - 256).unwrap(),
                ),
                y: retry_player.position.y.wrapping_add_signed(
                    i16::try_from(i32::from(expected_second_rng & 0x01ff) - 256).unwrap(),
                ),
                z: retry_player.position.z,
            },
            13,
            i32::from(expected_life_rng % 90) + 200,
            expected_life_rng,
        ),
        "holder release consumes x, y, CopyPosition, then the third life draw"
    );
    assert!(
        retry
            .arena
            .map_chains
            .entity_chain(
                first_literal_holder.position.x.to_be_bytes()[0],
                first_literal_holder.position.y.to_be_bytes()[0],
            )
            .contains(&1),
        "CopyPosition unlinks and relinks the literal holder source row"
    );
    retry.player_notification_timer = 37;
    assert!(retry.arena.pool.reclaim_slot_immediately(900));
    assert!(retry.arena.pool.reclaim_slot_immediately(901));
    retry.death_bursts.clear();
    retry.advance_player_lifecycle_after_flight(&FlatWorld, &mut retry_player, &mut context);
    assert_eq!(retry.source_pool_rebuild_count, rebuilds_before + 2);
    assert_eq!(retry.player_action, PLAYER_ACTION_BANISHED);
    assert_eq!(retry.player_action_timer, PLAYER_BANISHED_ACTION_TIMER);
    assert!(retry.player_death_marker().is_some());
    assert_eq!(
        retry.player_notification_timer, PLAYER_DIED_NOTIFICATION_TIMER,
        "marker-allocation retry repeats the literal contact notification"
    );
    let second_literal_holder = retry.released_spell_holders()[0].unwrap();
    assert_ne!(
        second_literal_holder.position, first_literal_holder.position,
        "literal pointer one is reprocessed rather than cleared on a contact retry"
    );
    assert_eq!(second_literal_holder.action, 14);
    let old_tile = (
        first_literal_holder.position.x.to_be_bytes()[0],
        first_literal_holder.position.y.to_be_bytes()[0],
    );
    let new_tile = (
        second_literal_holder.position.x.to_be_bytes()[0],
        second_literal_holder.position.y.to_be_bytes()[0],
    );
    if old_tile != new_tile {
        assert!(
            !retry
                .arena
                .map_chains
                .entity_chain(old_tile.0, old_tile.1)
                .contains(&1),
            "the retry removes the holder from its prior map cell"
        );
    }

    let mut replacement_only = mission.clone();
    replacement_only.player_fall_velocity = 0;
    replacement_only.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    for slot in 900..=902 {
        replacement_only.arena.pool.replaceable[slot] = true;
        replacement_only.arena.slots[slot].active = true;
    }
    replacement_only.arena.pool.rebuild_free_stack();
    assert_eq!(replacement_only.source_pool_replaceable_cursor(), 2);
    replacement_only.advance_player_lifecycle_after_flight(
        &FlatWorld,
        &mut retry_player,
        &mut context,
    );
    assert_eq!(replacement_only.player_action, PLAYER_ACTION_BANISHED);
    assert_eq!(
        replacement_only
            .player_death_marker()
            .unwrap()
            .source_entity_index,
        900,
        "the replaceable action-1 burst rejoins sub_49F90 and is reused by the marker"
    );
    assert!(replacement_only.death_bursts().is_empty());
    assert!(
        replacement_only.dynamic_lights().iter().any(|light| {
            light.active
                && light.source_entity_index == 900
                && light.intensity == PLAYER_DEATH_BURST_DYNAMIC_LIGHT_RADIUS
                && light.jitter_range == PLAYER_DEATH_BURST_DYNAMIC_LIGHT_KIND
        }),
        "same-slot burst-to-marker replacement preserves the separate AddEvent2 light record"
    );
    assert_eq!(replacement_only.source_pool_replaceable_cursor(), 0);
    assert_eq!(
        replacement_only.arena.pool.occupant(901),
        Some(SourceOccupant::ImportedLive),
        "the unconditional tail discards replacement 901 without replacing its live row"
    );
    assert_eq!(
        replacement_only
            .arena
            .pool
            .allocate(SourceOccupant::CheckpointSmoke(999)),
        Some(902),
        "only the row beyond the literal cursor decrement remains allocatable"
    );
    assert!(
        replacement_only
            .arena
            .pool
            .allocate(SourceOccupant::CheckpointSmoke(1_000))
            .is_none()
    );
}
