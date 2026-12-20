

    #[test]
    fn campaign_backend_player_fireball_hits_and_reclaims_real_level_one_objective_firefly() {
        const FIREFLY_RECORD: u16 = 108;

        fn firefly(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> Option<crate::native_world::ImportedCreature> {
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .copied()
        }

        fn aim_player_at_firefly(session: &mut GameSession<Mc2CampaignBackend>, source_slot: u16) {
            let (target, player_slot, player_fov, aim_yaw_offset) = {
                let compatibility = session.backend().campaign.simulation();
                (
                    compatibility
                        .world_objects()
                        .authored_class5()
                        .iter()
                        .find(|source| source.source_entity_index == source_slot)
                        .copied()
                        .expect("real package Firefly remains live before the cast"),
                    compatibility.state.entity_index,
                    compatibility.state.entity_fov,
                    compatibility
                        .shared_spells()
                        .beyond_sight_auxiliary()
                        .next_entity,
                )
            };
            let mut player_position = target.position;
            crate::move_entity(
                &mut player_position,
                target.yaw.wrapping_add(1_024) & 0x07ff,
                0,
                384_i16.saturating_sub(target.actual_speed.max(0)),
            );
            // Declared player-only incoming geometry: the source Fireball's
            // first endpoint must enter the low Firefly's vertical AABB.
            player_position.z = crate::FlightWorld::ground_height(
                session.backend().campaign.simulation().canonical_terrain(),
                player_position,
            )
            .wrapping_add(200);

            // Predict the ordinary scheduler's stage/attack callback, rather
            // than moving the pre-callback heading directly. The positioned
            // incoming-combat boundary skips only the player's flight once.
            let mut forecast = session.backend().campaign.clone();
            let compatibility = forecast.simulation_mut();
            compatibility
                .set_entity_position(player_slot, player_position)
                .expect("forecast retains the real player map carrier");
            compatibility.set_level2_player_aim_for_test(0, 0);
            forecast.step_with_tuning(
                campaign_player_command(&GameCommand::default()),
                CAMPAIGN_SPEED_INDEX,
                session.backend().flight_binding.tuning(),
            );
            let mut target_top = forecast
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .expect("ordinary forecast retains the living Firefly")
                .position;
            target_top.z = target_top
                .z
                .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET);
            let mut launch_position = player_position;
            launch_position.z = launch_position.z.wrapping_add(player_fov);
            let (yaw, pitch) =
                crate::combat::projectile::projectile_guidance_angles(launch_position, target_top);

            // cast_left publishes direction 0x0100 at the player callback;
            // the holder then launches 256 units at player yaw - 512. Invert
            // that displacement so its real launch starts at the aimed point.
            // The auxiliary changes projectile aim, not the parent hand yaw.
            let hand_yaw = yaw.wrapping_sub(aim_yaw_offset).wrapping_sub(512);
            crate::move_entity(&mut player_position, hand_yaw.wrapping_add(1_024), 0, 256);
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .set_entity_position(player_slot, player_position)
                .expect("position the real player at the proven incoming-combat boundary");
            compatibility.set_level2_player_aim_for_test(yaw, pitch);
        }

        fn cast_until_damage(
            session: &mut GameSession<Mc2CampaignBackend>,
            target_slot: u16,
            expected_life: i32,
        ) -> (u16, u16) {
            aim_player_at_firefly(session, target_slot);
            let aimed_player = session.backend().campaign.simulation().state;
            let player_slot = aimed_player.entity_index;
            let target_handle = session.backend().campaign.simulation().source_arena()
                .handle(target_slot)
                .expect("original Firefly generation before cast");
            let event_start = session.backend().campaign.simulation().world_objects().events().len();
            crate::native_world::area_damage::start_fireball_launch_trace();
            crate::native_world::start_fireball_terminal_trace();
            session
                .step(
                    guard(session),
                    GameCommand {
                        cast_left: true,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
            let mut terminals = crate::native_world::take_fireball_terminal_trace();
            let launches = crate::native_world::area_damage::take_fireball_launch_trace();
            let player_launches: Vec<_> = launches.iter().copied()
                .filter(|(_, _, owner)| *owner == player_slot)
                .collect();
            assert_eq!(player_launches.len(), 1,
                "actual player Fireball launches: {launches:?}");
            let (projectile_slot, projectile_generation, _) = player_launches[0];
            let mut flight = Vec::new();

            for _ in 0..12 {
                if let Some(current) = firefly(session, target_slot)
                    && current.life == expected_life
                {
                    break;
                }
                let simulation = session.backend().campaign.simulation();
                let projectile = simulation.world_objects().fireball_projectiles().iter()
                    .find(|row| row.source_entity_index == projectile_slot).copied();
                let target = firefly(session, target_slot);
                flight.push((projectile, target,
                    projectile.map(|row| simulation.canonical_terrain().ground_height(row.position)),
                    target.map(|row| simulation.canonical_terrain().ground_height(row.position))));
                crate::native_world::start_fireball_terminal_trace();
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                terminals.extend(crate::native_world::take_fireball_terminal_trace());
            }
            let impact_births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
            let terminal = terminals.iter().find(|row| {
                row.projectile.source_slot == projectile_slot
                    && row.projectile.generation == projectile_generation
                    && row.owner == player_slot
                    && row.collision_target == Some(target_slot)
                    && row.target_handle == Some(target_handle)
            });
            let current = firefly(session, target_slot).expect("damaged Firefly is retained");
            assert_eq!(
                current.life,
                expected_life,
                "projectile={:?} impacts={:?} target={current:?} launched={:?} player={aimed_player:?} flight={flight:?} terminals={terminals:?} impact_births={impact_births:?}",
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|projectile| projectile.source_entity_index == projectile_slot),
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .model17_spawned_children(),
                player_launches[0]
            );
            let impact = terminal.and_then(|row| row.impact).unwrap_or_else(|| {
                panic!("the actual Fireball must contact the original Firefly generation and produce an impact: launches={launches:?} terminals={terminals:?} impact_births={impact_births:?}")
            });
            assert!(impact_births.iter().any(|&(child, child_generation, parent, parent_generation, owner)|
                (child, child_generation, parent, parent_generation, owner)
                    == (impact.source_slot, impact.generation, projectile_slot, projectile_generation, player_slot)),
                "the actual impact must belong to this launch generation: terminals={terminals:?} impact_births={impact_births:?}");
            let simulation = session.backend().campaign.simulation();
            if simulation.source_arena().handle(projectile_slot).is_some_and(|handle| handle.generation == projectile_generation) {
                assert!(!simulation.campaign_entity_presentations(0).unwrap().iter()
                    .any(|row| row.entity_index == projectile_slot),
                    "the terminal Fireball is no longer admitted before its slot is reclaimed");
            }
            assert!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .events()[event_start..]
                    .iter()
                    .any(|event| matches!(
                        event,
                        crate::native_world::EconomyEvent::DamageApplied {
                            target_entity_index,
                            attacker_entity_index,
                            damage: 250,
                            ..
                        } if *target_entity_index == target_slot
                            && *attacker_entity_index == player_slot
                    )),
                "the class-10 pulse writes the exact holder subspell payload"
            );
            (projectile_slot, impact.source_slot)
        }

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = generated.join("mc-bhq8-level1-collision-v5-night");
        let cache = generated.join("mc-oi62-environment-level1-v2");
        let assets = crate::day_indexed_frame::DayIndexedFrameAssets::load(&cache)
            .expect("qualified complete Night source materials");
        let base = load_mc2_campaign_with_owner_cache(&root, &cache, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base),
            91,
            Mc2CampaignInputs::with_owner_cache(&root, &cache),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(6)
            .unwrap();
        let target = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.authored_index == FIREFLY_RECORD)
            .copied()
            .expect("real Level 1 objective Firefly record 108 is constructed");
        let target_slot = target.source_entity_index;
        assert_eq!((target.max_life, target.life), (600, 600));
        let (target_handle, living_before, other_roots) = {
            let simulation = session.backend().campaign.simulation();
            let arena = simulation.source_arena();
            let handle = arena.handle(target_slot).expect("authored Firefly generation");
            let census = simulation.creature_runtime_census();
            assert!(census.roots_of_kind(CreatureKind::Firefly).any(|identity|
                identity.handle == handle && identity.living));
            let living = arena.rebuilt_class5_model_slots()[19].clone();
            assert!(living.contains(&target_slot));
            let others: Vec<_> = census.roots_of_kind(CreatureKind::Firefly).filter_map(|identity| {
                match identity.origin {
                    crate::campaign::source_arena::CreatureRootOrigin::AuthoredRecord { authored_record }
                        if [134, 135, 189, 193].contains(&authored_record) && identity.living =>
                            Some((authored_record, identity.handle)),
                    _ => None,
                }
            }).collect();
            assert_eq!(others.len(), 4, "all four other original group6 roots are live");
            (handle, living, others)
        };
        // Declare the preceding objective stages as a prerequisite so the
        // actual Firefly-absence consumer runs while the five real group-6
        // roots remain. This does not claim the earlier mission objectives.
        session.backend_mut().campaign.simulation_mut()
            .stage_level_one_final_objective_prerequisite_for_test()
            .expect("qualified final objective prerequisite");
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .map_chains()
                .is_linked(target_slot)
        );

        assert!(
            !session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_world_objects_mut()
                .submit_authored_firefly_damage(target_slot, 500, target_slot),
            "the source/self owner is rejected before the mailbox is changed"
        );
        assert_eq!(firefly(&session, target_slot).unwrap().life, 600);

        let player_slot = session.backend().campaign.simulation().state.entity_index;
        // This separate trial starts from the same ready authored scenario but
        // gives the ordinary cast room to survive a published outer frame.
        // Only player position/aim and the observation camera are controlled;
        // the source holder allocates and schedules the projectile itself.
        let mut saw_live = false;
        let mut saw_admitted = false;
        let mut rendered = false;
        'casts: for yaw in [0_i16, 512, 1024, 1536] {
            let mut trial = session.backend().campaign.clone();
            let mut position = target.position;
            crate::move_entity(&mut position, yaw, 0, 2048);
            position.z = trial.simulation().canonical_terrain().ground_height(position).wrapping_add(512);
            trial.simulation_mut().set_entity_position(player_slot, position).unwrap();
            trial.simulation_mut().set_level2_player_aim_for_test(yaw, 0);
            trial.step_with_tuning(
                campaign_player_command(&GameCommand { cast_left: true, ..GameCommand::default() }),
                CAMPAIGN_SPEED_INDEX,
                session.backend().flight_binding.tuning(),
            );
            let Some(projectile) = trial.simulation().world_objects().fireball_projectiles().iter()
                .find(|row| row.owner_entity_index == player_slot && row.active && !row.drawing_disabled)
                .copied() else { continue; };
            saw_live = true;
            let handle = trial.simulation().source_arena().handle(projectile.source_entity_index)
                .expect("ordinary cast published a current projectile generation");
            for depth in [1024_u16, 2048, 4096] {
                for pitch in [-64_i16, 0, 64] {
                    for height in [-128_i16, 128, 512] {
                        let mut view = trial.clone();
                        view.simulation_mut().session.state.scratch.source_camera_pose = Some(
                            sim_session::CameraPose {
                                x: projectile.position.x,
                                y: projectile.position.y.wrapping_add(depth),
                                z: projectile.position.z.wrapping_add(height),
                                yaw: 0, pitch, roll: 0,
                            },
                        );
                        let generation = view.generation();
                        let mut carrier = crate::day_indexed_frame::DayIndexedFrameState::new(generation);
                        let frame = carrier.render_current(view.inspection(), view.simulation(), &assets, generation)
                            .expect("real Night projectile view renders");
                        if !frame.animation_sources().iter().any(|row| row.entity_index == handle.source_slot) {
                            continue;
                        }
                        saw_admitted = true;
                        let mut without = view.clone();
                        without.simulation_mut().session.state.live.arena.objects.map_chains
                            .sync_entity(crate::renderable_map_chain::RenderableMapSeed {
                                entity_index: handle.source_slot, active: false,
                                x: projectile.position.x, y: projectile.position.y,
                            }).expect("ablate only the projectile's draw-chain link");
                        let mut comparison = crate::day_indexed_frame::DayIndexedFrameState::new(generation);
                        let absent = comparison.render_current(without.inspection(), without.simulation(), &assets, generation)
                            .expect("same real view without the projectile link renders");
                        if frame.scene_indices != absent.scene_indices {
                            assert!(frame.source_sprites_composited);
                            assert!(!absent.animation_sources().iter().any(|row| row.entity_index == handle.source_slot));
                            rendered = true;
                            break 'casts;
                        }
                    }
                }
            }
        }
        assert!(rendered, "ordinary cast indexed projectile missing: live={saw_live}, admitted={saw_admitted}");
        let (_first_projectile, _first_impact) = cast_until_damage(&mut session, target_slot, 350);
        assert_eq!(session.backend().campaign.simulation().source_arena().handle(target_slot),
            Some(target_handle), "the hit belongs to authored record108's original generation");
        assert_eq!(session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[4], 1,
            "the actual absence consumer must not advance while Fireflies are living");
        let after_hit = firefly(&session, target_slot).unwrap();
        assert_eq!(after_hit.word_0x26, player_slot);
        assert_eq!(
            after_hit.action,
            crate::native_world::creatures::firefly::FIREFLY_ATTACK_ACTION
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let (_second_projectile, _second_impact) =
            cast_until_damage(&mut session, target_slot, 100);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let (_third_projectile, _third_impact) = cast_until_damage(&mut session, target_slot, -150);
        let pre_kill = firefly(&session, target_slot).unwrap();
        let simulation = session.backend().campaign.simulation();
        let arena = simulation.source_arena();
        assert_eq!(arena.handle(target_slot), Some(target_handle));
        let living_after = &arena.rebuilt_class5_model_slots()[19];
        assert!(!living_after.contains(&target_slot),
            "negative-life original is excluded from the next model19 source list");
        assert_eq!(living_after.len() + 1, living_before.len(),
            "the actual source model count loses exactly the original Firefly");
        assert!(!living_after.is_empty(), "other ordinary group6 Fireflies still block absence");
        for (_, handle) in &other_roots {
            assert_eq!(arena.handle(handle.source_slot), Some(*handle));
            assert!(living_after.contains(&handle.source_slot),
                "each other original group6 generation remains in the source list");
        }
        assert!(simulation.creature_runtime_census().roots_of_kind(CreatureKind::Firefly)
            .all(|identity| identity.handle != target_handle || !identity.living));
        assert_eq!(pre_kill.word_0x24, player_slot);
        assert_eq!(
            pre_kill.action,
            crate::native_world::creatures::firefly::FIREFLY_PRE_KILL_ACTION
        );

        let mut saw_kill = false;
        let mut saw_hidden = false;
        for _ in 0..16 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            match firefly(&session, target_slot) {
                Some(source) => {
                    assert_eq!(session.backend().campaign.simulation().source_arena().handle(target_slot),
                        Some(target_handle), "death callbacks must retain the original generation");
                    saw_kill |= source.action
                        == crate::native_world::creatures::firefly::FIREFLY_KILL_ACTION;
                    if !source.drawing_enabled {
                        assert!(source.active,
                            "the hidden original remains active through its source-pass tail");
                        saw_hidden = true;
                        assert!(!session.backend().campaign.simulation()
                            .campaign_entity_presentations(0).unwrap().iter()
                            .any(|view| view.entity_index == target_slot),
                            "the original hidden Firefly is absent from presentation");
                    }
                }
                None => break,
            }
        }
        assert!(
            saw_kill,
            "the ordinary Firefly pre-kill callback reaches action 157"
        );
        assert!(
            saw_hidden,
            "the cadence-gated death callback hides the Firefly"
        );
        assert!(firefly(&session, target_slot).is_none());
        let simulation = session.backend().campaign.simulation();
        assert!(simulation.source_arena().resolve(target_handle).is_none(),
            "the original authored generation was reclaimed even if its slot is reused");
        assert_eq!(simulation.runtime().objectives[0].stage_selectors[4], 1,
            "the real Firefly-absence objective remains pending while other model19 roots live");
        assert!(!simulation.source_arena().rebuilt_class5_model_slots()[19].is_empty());
        let arena = simulation.source_arena();
        let map = simulation.world_objects().map_chains();
        match arena.handle(target_slot) {
            None => assert!(!map.is_linked(target_slot),
                "the reclaimed empty address is unlinked"),
            Some(replacement) => {
                assert_ne!(replacement.generation, target_handle.generation,
                    "a current occupant must be a different generation");
                let current = crate::native_world::source_target::read(
                    arena, crate::native_world::source_target::Context::default(), target_slot,
                ).expect("read the current replacement").expect("replacement has a current carrier");
                let x = (current.position.x >> 8) as u8;
                let y = (current.position.y >> 8) as u8;
                assert!(map.is_linked(target_slot));
                assert_eq!(map.tile_of(target_slot), u16::from_le_bytes([x, y]));
                assert!(map.entity_chain(x, y).contains(&target_slot),
                    "the current replacement belongs to its actual map tile");
            }
        }

        // The only staged state is the already-proven group-6 incoming combat
        // boundary plus real player position/aim. Both projectiles are created
        // by ordinary casts and travel through the production scheduler.
    }

    fn level_one_firefly_intercept_position_for_test(
        from: crate::Position,
        target: crate::Position,
        velocity: (i16, i16),
        cruise_speed: u32,
    ) -> crate::Position {
        // Reconsider the nearest toroidal image at each future turn. A lead
        // across 65535 -> 0 must not become an unwrapped long-way pursuit.
        for turns in 1_i32..=640 {
            let future = crate::Position {
                x: target
                    .x
                    .wrapping_add_signed((i32::from(velocity.0) * turns) as i16),
                y: target
                    .y
                    .wrapping_add_signed((i32::from(velocity.1) * turns) as i16),
                z: target.z,
            };
            let dx = i32::from(future.x.wrapping_sub(from.x).cast_signed());
            let dy = i32::from(future.y.wrapping_sub(from.y).cast_signed());
            let distance = crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            );
            if distance <= cruise_speed.saturating_mul(turns as u32) {
                return future;
            }
        }
        target
    }

    fn level_one_firefly_pursuit_command_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        tuning: crate::FlightTuning,
        target: crate::native_world::ImportedCreature,
        previous_target_position: Option<crate::Position>,
    ) -> GameCommand {
        let state = compatibility.state;
        let terrain = compatibility.canonical_terrain();
        let profile = compatibility.profile();
        let ground = i32::from(terrain.ground_height(state.position));
        let desired_height = (ground + i32::from(profile.ground_clearance))
            .max(i32::from(target.position.z) + i32::from(profile.ground_clearance));
        let mut motion = state;
        // This is exactly the ordinary Accelerate + Positive strafe decoder.
        crate::decode_movement_with_tuning(0b1001, &mut motion, tuning);
        motion.actual_speed = crate::step_speed_without_target_clamp(
            motion.actual_speed,
            motion.target_speed,
            tuning.forward_acceleration,
        );
        let mut best_pitch = None;
        for axis in -127_i16..=127 {
            let mut candidate = motion;
            candidate.pitch_accumulator =
                candidate
                    .pitch_accumulator
                    .wrapping_add(crate::modified_control_delta(
                        &candidate,
                        crate::derive_input_delta(axis as i8, candidate.pitch_accumulator),
                    ));
            // Use the source's terrain-relative pitch, including its retained
            // effective pitch when the signed accumulator is zero.
            crate::update_terrain_relative_pitch(&mut candidate, profile, terrain);
            let mut vertical = crate::Position {
                x: 0,
                y: 0,
                z: state.position.z,
            };
            crate::move_entity(
                &mut vertical,
                0,
                candidate.effective_pitch,
                crate::modified_translation_speed(&candidate, candidate.actual_speed),
            );
            let mut height = i32::from(vertical.z);
            let floor = ground + i32::from(profile.ground_clearance);
            if height > floor {
                height += i32::from(profile.passive_vertical_step);
            }
            height = height.max(floor);
            let score = (
                (height - desired_height).unsigned_abs(),
                candidate.pitch_accumulator.unsigned_abs(),
                axis.unsigned_abs(),
            );
            if best_pitch
                .as_ref()
                .is_none_or(|(best_score, _, _)| score < *best_score)
            {
                best_pitch = Some((score, axis as i8, candidate));
            }
        }
        let (_, pitch_axis, motion) = best_pitch.expect("bounded source pitch-axis forecast");
        let origin = crate::Position { x: 0, y: 0, z: 0 };
        let mut velocity_vector = origin;
        crate::move_entity(
            &mut velocity_vector,
            0,
            motion.effective_pitch,
            crate::modified_translation_speed(&motion, motion.actual_speed),
        );
        crate::move_entity(
            &mut velocity_vector,
            512,
            0,
            crate::modified_translation_speed(&motion, motion.strafe_speed),
        );
        let drift = crate::heading_for_positions(origin, velocity_vector) as i16;
        let velocity = if let Some(previous) = previous_target_position {
            (
                target.position.x.wrapping_sub(previous.x).cast_signed(),
                target.position.y.wrapping_sub(previous.y).cast_signed(),
            )
        } else {
            let mut next = target.position;
            crate::move_entity(&mut next, target.yaw, 0, target.actual_speed);
            (
                next.x.wrapping_sub(target.position.x).cast_signed(),
                next.y.wrapping_sub(target.position.y).cast_signed(),
            )
        };
        let cruise_speed = crate::legacy_sqrt(
            (i32::from(tuning.max_forward_speed).pow(2)
                + i32::from(crate::SOURCE_STRAFE_MAXIMUM).pow(2)) as u32,
        );
        let lead = level_one_firefly_intercept_position_for_test(
            state.position,
            target.position,
            velocity,
            cruise_speed,
        );
        let desired = (crate::heading_for_positions(state.position, lead) as i16)
            .wrapping_sub(drift)
            & 0x07ff;
        let turn = i32::from(crate::turn_toward(state.yaw, desired, 24));
        GameCommand {
            longitudinal: LongitudinalControl::Accelerate,
            lateral: LateralControl::Positive,
            roll_axis: ((32 * turn - 3 * i32::from(state.roll_accumulator)) / 2).clamp(-127, 127)
                as i8,
            pitch_axis,
            ..GameCommand::default()
        }
    }

    #[test]
    fn campaign_backend_firefly_lead_uses_wrapped_future_position() {
        let from = crate::Position {
            x: 65_000,
            y: 10_000,
            z: 256,
        };
        let target = crate::Position {
            x: 65_500,
            y: 10_000,
            z: 51,
        };
        let lead = level_one_firefly_intercept_position_for_test(from, target, (84, 0), 113);
        assert_eq!(lead, crate::Position { x: 1_476, ..target });
        assert_eq!(lead.x.wrapping_sub(from.x).cast_signed(), 2_012);
        assert_eq!(crate::heading_for_positions(from, lead), 512);
        assert_eq!(
            level_one_firefly_intercept_position_for_test(from, target, (0, 0), 113),
            target
        );
    }

    pub(crate) fn complete_real_level_one_firefly_objective_to_exit_group(
        mut session: &mut GameSession<Mc2CampaignBackend>,
        stage_earlier_objectives_after_kills: bool,
    ) {
        const GROUP_SIX_ROWS: &[u16] = &[108, 134, 135, 154, 189, 193];
        const FIREFLY_ROWS: &[u16] = &[108, 134, 135, 189, 193];
        const GROUP_FOUR_ROWS: &[u16] =
            &[21, 132, 137, 138, 139, 140, 141, 233, 304, 305, 307, 308];

        fn firefly(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> Option<crate::native_world::ImportedCreature> {
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .copied()
        }

        fn public_firefly_roll_axis(state: crate::FlightState, heading: i16) -> i8 {
            // Flight derives delta=(2*axis-accumulator)/4, then turns by
            // the new accumulator/8. Invert that response; passing a small
            // angle error directly as an axis takes too long to escape.
            let turn = i32::from(crate::turn_toward(state.yaw, heading, 24));
            ((32 * turn - 3 * i32::from(state.roll_accumulator)) / 2).clamp(-127, 127) as i8
        }

        fn public_firefly_wait_command(
            compatibility: &crate::native_world::Mc2Simulation,
        ) -> GameCommand {
            let state = compatibility.state;
            let nearest = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .filter(|source| FIREFLY_ROWS.contains(&source.authored_index) && source.life >= 0)
                .min_by_key(|source| {
                    (
                        crate::distance_3d_wrapped(state.position, source.position),
                        source.source_entity_index,
                    )
                });
            let Some(target) = nearest else {
                return GameCommand::default();
            };
            let away = (crate::heading_for_positions(state.position, target.position) as i16)
                .wrapping_add(1_024)
                & 0x07ff;
            // Positive strafe contributes at parent yaw+512. Compensate its
            // heading so the combined velocity escapes, rather than sliding
            // sideways around an incoming charge.
            let mut forward = crate::Position { x: 0, y: 0, z: 0 };
            crate::move_entity(
                &mut forward,
                0,
                state.effective_pitch,
                state.actual_speed.max(1),
            );
            let drift = crate::legacy_atan(state.strafe_speed, forward.y.cast_signed());
            let heading = away.wrapping_sub(drift) & 0x07ff;
            GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                lateral: LateralControl::Positive,
                roll_axis: public_firefly_roll_axis(state, heading),
                pitch_axis: -127,
                ..GameCommand::default()
            }
        }

        fn public_firefly_cast_command(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> Option<GameCommand> {
            let compatibility = session.backend().campaign.simulation();
            let mut command = public_firefly_wait_command(compatibility);
            command.select_spell = Some(SemanticId::parse("spell.fireball").unwrap());
            command.cast_selected = true;
            let tuning = session.backend().flight_binding.tuning();
            let mut forecast = session.backend().campaign.clone();
            // Look words offset spell aim; the flight axes determine the
            // parent's post-body pose. Forecast the same evasive movement.
            forecast.step_with_tuning(
                campaign_player_command(&public_firefly_wait_command(compatibility)),
                CAMPAIGN_SPEED_INDEX,
                tuning,
            );
            let state = forecast.simulation().state;
            let mut launch = state.position;
            // cast_selected always sets the left direction bit, regardless of
            // the incoming player's retained direction flags.
            crate::move_entity(&mut launch, state.yaw.wrapping_sub(512), 0, 256);
            if crate::FlightWorld::ground_height(compatibility.canonical_terrain(), launch)
                > launch.z
            {
                launch = state.position;
            }
            launch.z = launch.z.wrapping_add(state.entity_fov);
            let speed = crate::spells::fireball::FIREBALL_SPEED
                .wrapping_add(state.actual_speed)
                .clamp(crate::spells::fireball::FIREBALL_SPEED, 0x2000);
            let mut best = None;
            for turn in 1..=8 {
                let target = forecast
                    .simulation()
                    .world_objects()
                    .authored_class5()
                    .iter()
                    .find(|source| source.source_entity_index == source_slot)?;
                let mut aim = target.position;
                aim.z = aim
                    .z
                    .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET);
                let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, aim);
                let mut projectile = launch;
                let mut blocked = false;
                for _ in 0..turn {
                    crate::move_entity(&mut projectile, yaw, pitch, speed);
                    blocked |= crate::FlightWorld::ground_height(
                        compatibility.canonical_terrain(),
                        projectile,
                    ) > projectile.z;
                }
                let score = crate::distance_3d_wrapped(projectile, aim);
                if !blocked && best.is_none_or(|(best_score, _, _)| score < best_score) {
                    best = Some((score, yaw, pitch));
                }
                let wait = public_firefly_wait_command(forecast.simulation());
                forecast.step_with_tuning(
                    campaign_player_command(&wait),
                    CAMPAIGN_SPEED_INDEX,
                    tuning,
                );
            }
            let (_, yaw, pitch) = best?;
            command.look_yaw = yaw.wrapping_sub(state.yaw);
            command.look_pitch = pitch.wrapping_sub(state.display_pitch);

            // Admit a shot only when the unchanged public cast and source
            // scheduler actually predict a living objective Firefly hit.
            // This exercises homing, map-order collision and the damage
            // mailbox rather than treating geometric proximity as success.
            let before = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .filter(|source| FIREFLY_ROWS.contains(&source.authored_index) && source.life >= 0)
                .map(|source| (source.source_entity_index, source.life))
                .collect::<Vec<_>>();
            let mut shot = session.backend().campaign.clone();
            shot.step_with_tuning(
                session.backend().campaign_player_command(&command).unwrap(),
                CAMPAIGN_SPEED_INDEX,
                tuning,
            );
            for _ in 0..12 {
                if before.iter().any(|(slot, life)| {
                    shot.simulation()
                        .world_objects()
                        .authored_class5()
                        .iter()
                        .any(|source| {
                            source.source_entity_index == *slot && source.life == *life - 250
                        })
                }) {
                    return Some(command);
                }
                let wait = public_firefly_wait_command(shot.simulation());
                shot.step_with_tuning(campaign_player_command(&wait), CAMPAIGN_SPEED_INDEX, tuning);
            }
            None
        }

        fn observe_lifecycle(
            session: &GameSession<Mc2CampaignBackend>,
            targets: &[(u16, u16)],
            saw_pre_kill: &mut BTreeSet<u16>,
            saw_kill: &mut BTreeSet<u16>,
            saw_hidden: &mut BTreeSet<u16>,
            saw_death_callback: &mut BTreeSet<u16>,
            saw_reclaimed: &mut BTreeSet<u16>,
        ) {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            assert!(player.life >= 0, "Firefly driver died at tick {}: flight={:?}; damage={:?}",
                session.identity().tick, compatibility.state,
                compatibility.world_objects().events().iter().rev().filter(|event| matches!(event,
                    crate::native_world::EconomyEvent::DamageApplied { target_entity_index, .. }
                    if *target_entity_index == player.index)).take(8).collect::<Vec<_>>());
            for event in session.backend().campaign.simulation().world_objects().events() {
                if let crate::native_world::EconomyEvent::DeathBurstSpawned {
                    parent_entity_index,
                    ..
                } = event
                    && let Some((row, _)) = targets
                        .iter()
                        .find(|(_, source_slot)| source_slot == parent_entity_index)
                {
                    saw_death_callback.insert(*row);
                }
            }
            for (row, source_slot) in targets {
                match firefly(session, *source_slot) {
                    Some(source) => {
                        if source.action
                            == crate::native_world::creatures::firefly::FIREFLY_PRE_KILL_ACTION
                        {
                            saw_pre_kill.insert(*row);
                        }
                        if source.action
                            == crate::native_world::creatures::firefly::FIREFLY_KILL_ACTION
                        {
                            saw_kill.insert(*row);
                        }
                        if !source.active && !source.drawing_enabled {
                            saw_hidden.insert(*row);
                        }
                    }
                    None if saw_death_callback.contains(row) => {
                        saw_reclaimed.insert(*row);
                    }
                    None => {}
                }
            }
        }

        fn public_firefly_firing_state(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> String {
            let compatibility = session.backend().campaign.simulation();
            let shared = compatibility.shared_spells();
            let player = shared.player_entity();
            let local = shared.local_player();
            let economy = compatibility.world_objects();
            let holder_slot = local.enabled_spell_holders[0];
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_slot)
                .map(|holder| {
                    (
                        (
                            holder.index,
                            holder.active,
                            holder.class,
                            holder.model,
                            holder.action,
                            holder.life,
                        ),
                        (
                            holder.active_value,
                            holder.activation_value,
                            holder.level_gate,
                            holder.subspell_index,
                        ),
                        (
                            holder.mana,
                            holder.max_mana,
                            holder.mana_regen,
                            holder.mana_cost,
                            holder.source_spell_parent_entity_index(),
                        ),
                        i16::from_le_bytes(holder.record_bytes()[164..166].try_into().unwrap()),
                    )
                });
            let target = firefly(session, source_slot);
            let target_state = target.map(|row| {
                (
                    row.authored_index,
                    row.source_entity_index,
                    economy.slot_generation(source_slot),
                    5_u8,
                    row.model,
                    row.action,
                    row.life,
                    row.position,
                    row.phase,
                    row.active,
                    row.drawing_enabled,
                )
            });
            let raw_target = compatibility
                .entities()
                .get(usize::from(source_slot))
                .map(|row| {
                    (
                        row.index,
                        row.active,
                        row.class,
                        row.model,
                        row.action,
                        row.life,
                        row.position,
                    )
                });
            let raw_player = compatibility
                .entities()
                .get(usize::from(player.index))
                .map(|row| {
                    (
                        row.index,
                        row.active,
                        row.class,
                        row.action,
                        row.life,
                        row.mana,
                        row.max_mana,
                        row.mana_regen,
                        row.control_flags,
                    )
                });
            let distance = target
                .map(|row| crate::distance_3d_wrapped(compatibility.state.position, row.position));
            let auxiliary = shared.beyond_sight_auxiliary();
            let castle = economy.castle().map(|row| {
                (
                    row.source_entity_index,
                    row.active,
                    row.action,
                    row.build_state,
                    row.level,
                    row.mana,
                    row.owner_entity_index,
                    row.position,
                )
            });
            format!(
                "tick={}; target={target_state:?}; raw_target={raw_target:?}; distance3d={distance:?}; player=(slot {},action {},life {},mana {},max {},regen {},flags {:#x}); raw_player={raw_player:?}; enabled_fireball_holder={holder_slot},holder={holder:?}; selected_ui={},selected_tier={}; hands=({},{},{},{}); a4=({},{},{}); flight={:?}; owned_castle={}; castle={castle:?}; castle_overlap={}; owned_fireball_count={}; player_impact_count={}",
                session.identity().tick,
                player.index,
                player.action,
                player.life,
                player.mana,
                player.max_mana,
                player.mana_regen,
                player.control_flags,
                local.selected_spell_ui_index,
                local.selected_subspell_index,
                local.left_spell_slot_raw,
                local.left_subspell_index,
                local.right_spell_slot_raw,
                local.right_subspell_index,
                auxiliary.next_entity,
                auxiliary.entity_index2,
                local
                    .type_str_164_auxiliary()
                    .map_or(0, |carrier| carrier.byte_0x154_340),
                compatibility.state,
                economy.player_castle_entity_index(),
                economy.player_castle_shift_aabb_overlap(player),
                economy
                    .fireball_projectiles()
                    .iter()
                    .filter(|row| row.owner_entity_index == player.index)
                    .count(),
                economy
                    .model17_spawned_children()
                    .iter()
                    .filter(|row| row.source_class == 10
                        && row.model == 0
                        && row.parent_entity_id == player.index)
                    .count(),
            )
        }

        fn cast_once(
            session: &mut GameSession<Mc2CampaignBackend>,
            target_slot: u16,
            targets: &[(u16, u16)],
            saw_pre_kill: &mut BTreeSet<u16>,
            saw_kill: &mut BTreeSet<u16>,
            saw_hidden: &mut BTreeSet<u16>,
            saw_death_callback: &mut BTreeSet<u16>,
            saw_reclaimed: &mut BTreeSet<u16>,
        ) -> Vec<(u16, i32, i32)> {
            for _ in 0..=24 {
                let compatibility = session.backend().campaign.simulation();
                let player = compatibility.state.entity_index;
                let economy = compatibility.world_objects();
                if !economy
                    .fireball_projectiles()
                    .iter()
                    .any(|projectile| projectile.owner_entity_index == player)
                    && !economy.model17_spawned_children().iter().any(|impact| {
                        impact.source_class == 10
                            && impact.model == 0
                            && impact.parent_entity_id == player
                    })
                {
                    break;
                }
                let wait = public_firefly_wait_command(session.backend().campaign.simulation());
                session.step(guard(session), wait).unwrap();
                observe_lifecycle(
                    session,
                    targets,
                    saw_pre_kill,
                    saw_kill,
                    saw_hidden,
                    saw_death_callback,
                    saw_reclaimed,
                );
            }
            let firing_start = public_firefly_firing_state(session, target_slot);
            let mut closest_planar_distance = u32::MAX;
            let mut firing_envelope_turns = 0_usize;
            let mut public_forecast_rejections = 0_usize;
            let mut aimed_command = None;
            let mut previous_target_position = None;
            for _ in 0..640 {
                let Some(target) = firefly(session, target_slot).filter(|source| source.life >= 0)
                else {
                    return Vec::new();
                };
                let state = session.backend().campaign.simulation().state;
                let dx = i32::from(
                    target
                        .position
                        .x
                        .wrapping_sub(state.position.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    target
                        .position
                        .y
                        .wrapping_sub(state.position.y)
                        .cast_signed(),
                );
                let distance = crate::legacy_sqrt(
                    dx.wrapping_mul(dx)
                        .wrapping_add(dy.wrapping_mul(dy))
                        .cast_unsigned(),
                );
                // Firefly charges contact below 768 units and move 228
                // units per pass. Keep the public firing envelope outside
                // that close-range approach; the ordinary forecast must still
                // prove an exact hit before the driver fires.
                closest_planar_distance = closest_planar_distance.min(distance);
                if distance <= 3_072 {
                    firing_envelope_turns += 1;
                    if let Some(command) = public_firefly_cast_command(session, target_slot) {
                        aimed_command = Some(command);
                        break;
                    }
                    public_forecast_rejections += 1;
                }
                let flight = if distance <= 3_072 {
                    // Preserve the verified-shot gate and its existing evasive
                    // fallback while the ordinary source forecast is blocked.
                    public_firefly_wait_command(session.backend().campaign.simulation())
                } else {
                    level_one_firefly_pursuit_command_for_test(
                        session.backend().campaign.simulation(),
                        session.backend().flight_binding.tuning(),
                        target,
                        previous_target_position,
                    )
                };
                previous_target_position = Some(target.position);
                session.step(guard(session), flight).unwrap();
                observe_lifecycle(
                    session,
                    targets,
                    saw_pre_kill,
                    saw_kill,
                    saw_hidden,
                    saw_death_callback,
                    saw_reclaimed,
                );
            }
            let command = aimed_command.unwrap_or_else(|| {
                let firing_end = public_firefly_firing_state(session, target_slot);
                panic!(
                    "ordinary flight reaches a verified public Firefly firing solution within 640 turns; target_slot={target_slot}; closest_planar_distance={closest_planar_distance}; firing_envelope_turns={firing_envelope_turns}; public_forecast_rejections={public_forecast_rejections}; start=[{firing_start}]; end=[{firing_end}]"
                );
            });
            let before = targets
                .iter()
                .filter_map(|(_, source_slot)| {
                    firefly(session, *source_slot)
                        .filter(|source| source.life >= 0)
                        .map(|source| (*source_slot, source.life))
                })
                .collect::<Vec<_>>();
            session.step(guard(session), command).unwrap_or_else(|error| {
                let state = session.backend().campaign.simulation();
                panic!("Firefly cast rejected at tick {}: {error:?}; flight={:?}; life={}; holders={:?}",
                    session.identity().tick, state.state, state.shared_spells().player_entity().life,
                    state.shared_spells().local_player().enabled_spell_holders);
            });
            observe_lifecycle(
                session,
                targets,
                saw_pre_kill,
                saw_kill,
                saw_hidden,
                saw_death_callback,
                saw_reclaimed,
            );
            for _ in 0..24 {
                let changed = before
                    .iter()
                    .filter_map(|(source_slot, life)| {
                        firefly(session, *source_slot)
                            .filter(|source| source.life != *life)
                            .map(|source| (*source_slot, *life, source.life))
                    })
                    .collect::<Vec<_>>();
                if !changed.is_empty() {
                    // The projectile collides once, but its model-0 impact
                    // submits damage to every overlapping Firefly. Retain
                    // each exact recipient rather than dropping all but one.
                    return changed;
                }
                let wait = public_firefly_wait_command(session.backend().campaign.simulation());
                session.step(guard(session), wait).unwrap();
                observe_lifecycle(
                    session,
                    targets,
                    saw_pre_kill,
                    saw_kill,
                    saw_hidden,
                    saw_death_callback,
                    saw_reclaimed,
                );
            }
            Vec::new()
        }

        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                group: 6,
                authored_indices,
                ..
            } if authored_indices.as_ref() == GROUP_SIX_ROWS
        )));
        let targets = compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|source| FIREFLY_ROWS.contains(&source.authored_index))
            .map(|source| (source.authored_index, source.source_entity_index))
            .collect::<Vec<_>>();
        assert_eq!(
            targets.iter().map(|(row, _)| *row).collect::<Vec<_>>(),
            FIREFLY_ROWS
        );
        let mut saw_pre_kill = BTreeSet::new();
        let mut saw_kill = BTreeSet::new();
        let mut saw_hidden = BTreeSet::new();
        let mut saw_death_callback = BTreeSet::new();
        let mut saw_reclaimed = BTreeSet::new();
        let mut exact_impacts = 0;
        for attempt in 0..64 {
            let player_position = session.backend().campaign.simulation().state.position;
            let Some(target_slot) = targets
                .iter()
                .filter_map(|(_, source_slot)| {
                    firefly(&session, *source_slot)
                        .filter(|source| source.life >= 0)
                        .map(|source| {
                            (
                                *source_slot,
                                crate::distance_3d_wrapped(player_position, source.position),
                            )
                        })
                })
                .min_by_key(|(slot, distance)| (*distance, *slot))
                .map(|(slot, _)| slot)
            else {
                break;
            };
            for (damaged_slot, before, after) in cast_once(
                &mut session,
                target_slot,
                &targets,
                &mut saw_pre_kill,
                &mut saw_kill,
                &mut saw_hidden,
                &mut saw_death_callback,
                &mut saw_reclaimed,
            ) {
                assert_eq!(
                    after,
                    before - 250,
                    "attempt {attempt}: actual map-order collision target {damaged_slot} receives the exact authoritative payload"
                );
                exact_impacts += 1;
                eprintln!(
                    "Firefly public impact {exact_impacts}: tick={} source={damaged_slot} life={after}",
                    session.identity().tick
                );
                let wait = public_firefly_wait_command(session.backend().campaign.simulation());
                session.step(guard(&session), wait).unwrap();
                observe_lifecycle(
                    &session,
                    &targets,
                    &mut saw_pre_kill,
                    &mut saw_kill,
                    &mut saw_hidden,
                    &mut saw_death_callback,
                    &mut saw_reclaimed,
                );
            }
        }
        assert_eq!(exact_impacts, 15);
        assert!(targets.iter().all(|(_, source_slot)| {
            firefly(&session, *source_slot).is_none_or(|source| source.life < 0)
        }));
        for _ in 0..32 {
            if saw_reclaimed.len() == FIREFLY_ROWS.len() {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            observe_lifecycle(
                &session,
                &targets,
                &mut saw_pre_kill,
                &mut saw_kill,
                &mut saw_hidden,
                &mut saw_death_callback,
                &mut saw_reclaimed,
            );
        }
        assert_eq!(
            saw_pre_kill.iter().copied().collect::<Vec<_>>(),
            FIREFLY_ROWS
        );
        assert_eq!(saw_kill.iter().copied().collect::<Vec<_>>(), FIREFLY_ROWS);
        assert_eq!(
            saw_death_callback.iter().copied().collect::<Vec<_>>(),
            FIREFLY_ROWS,
            "every cadence-gated Firefly death callback emits its ordinary death burst"
        );
        assert!(saw_hidden.is_subset(&saw_death_callback));
        assert_eq!(
            saw_reclaimed.iter().copied().collect::<Vec<_>>(),
            FIREFLY_ROWS
        );
        let player_slot = session.backend().campaign.simulation().state.entity_index;
        assert!(
            session.backend().campaign.simulation().entities()[usize::from(player_slot)].life >= 0,
            "public-command Firefly combat must leave the objective owner alive"
        );

        if stage_earlier_objectives_after_kills {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .stage_level_one_final_objective_prerequisite_for_test()
                .expect("stage only the separately proved earlier objective boundary");
        }

        let group_four_is_live = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .any(|source| source.active && source.authored_index == 137)
        };
        let exit_gate = (!group_four_is_live(&session)).then(|| {
            let compatibility = session.backend().campaign.simulation();
            assert_eq!(compatibility.runtime().objectives[0].stage_selectors[4], 1);
            assert_eq!(compatibility.runtime().objectives[0].is_level_end, 0);
            compatibility
                .entities()
                .iter()
                .find(|source| {
                    source.active
                        && source.class == 11
                        && source.model == 4
                        && source.action == 4
                        && source.source_id == 4
                })
                .map(|source| source.index)
                .expect("Level 1 reset retains its production level-end gate")
        });

        for _ in 0..6 {
            if group_four_is_live(&session) {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(compatibility.runtime().objectives[0].stage_selectors[4], 2);
        assert_eq!(compatibility.runtime().objectives[0].is_level_end, 1);
        if let Some(exit_gate) = exit_gate {
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot,
                    group: 4,
                    authored_indices,
                    ..
                } if *source_slot == exit_gate && authored_indices.as_ref() == GROUP_FOUR_ROWS
            )));
        }
        let portal = compatibility
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == 132)
            .expect("group 4 constructs the exact package exit portal");
        assert_eq!((portal.model, portal.action), (3, 8));
        let trigger = compatibility
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.authored_index == 137)
            .expect("group 4 constructs the exact package exit-sequence trigger");
        assert_eq!((trigger.model, trigger.action), (12, 12));
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
    }

    #[test]
    fn campaign_backend_real_player_fireballs_complete_level_one_firefly_objective_and_materialize_exit_group()
     {
        let root = level_one_descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            91,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let reset_hash = session.backend().campaign.state_hash();
        // Group6 is reached after the real Archer/Castle objective. Materializing
        // only its creatures into the reset player omits the earned player and
        // Castle state which the ordinary full-route Firefly consumer receives.
        complete_real_level_one_castle_route_to_group_six(&mut session);
        {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("the real incoming Firefly boundary retains its owned Castle");
            assert!(castle.active && castle.life >= 0 && player.life >= 0);
            assert_eq!(castle.owner_entity_index, player.index);
            assert_eq!(
                compatibility.world_objects().player_castle_entity_index(),
                castle.source_entity_index
            );
            assert_eq!(
                &compatibility.runtime().objectives[0].stage_selectors[..4],
                &[2; 4]
            );
        }
        complete_real_level_one_firefly_objective_to_exit_group(&mut session, false);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), reset_hash);
        // This chain retains all five real Firefly combat/death/reclaim,
        // absence and group4 gates after the actual earned incoming boundary;
        // it does not enter the exit trigger or LevelExitSequence.
    }

    #[test]
    fn campaign_backend_reopens_real_level_one_with_package_retained_fireball_presentation_asset() {
        const SLOT: &str = "presentation.spell.fireball.projectile_asset";
        const BASE: &str = "presentation.fireball.projectile.base";
        const FADE: &str = "presentation.fireball.projectile.fade";
        const BASE_SHA: &str =
            "sha256:331df08c5fa8483d5dd75dc10abd9dd76cc26918d6447403b3f3199bc31f521d";
        const FADE_SHA: &str =
            "sha256:61059124cba22dd3086baab36bb7d12a9ab28ebf37d394827a49bea4f6c96784";

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let slot = SemanticId::parse(SLOT).unwrap();
        let descriptor = base.semantic_descriptor(&catalog, &slot).unwrap();
        assert_eq!(descriptor.access, sim_definition::Access::Writable);
        let compatible = base.compatible_presentation_artifacts(&slot).unwrap();
        assert_eq!(
            compatible
                .iter()
                .map(|artifact| (
                    artifact.artifact_id.as_str(),
                    artifact.content_address.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![(BASE, BASE_SHA), (FADE, FADE_SHA)]
        );
        let base_asset = base.presentation_asset(&slot).unwrap();
        assert_eq!(base_asset.content_address, BASE_SHA);
        assert_eq!((base_asset.asset.width, base_asset.asset.height), (34, 35));
        assert_eq!(base_asset.asset.frame_count, 1);

        let workspace_root = temporary_workspace_path("campaign-fireball-presentation");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-fireball-presentation-authoring",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            63,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let frame_zero = session.snapshot().value;
        let published = publish_fireball_projectile_asset(&store, &catalog, &base, FADE);
        assert_eq!(published.package_graph_hash(), base.package_graph_hash());
        assert_eq!(published.artifact_graph_hash(), base.artifact_graph_hash());
        assert_ne!(published.definition_hash(), base.definition_hash());

        let old_observation = session.presentation_asset(guard(&session), &slot).unwrap();
        assert_eq!(old_observation.value.content_address, BASE_SHA);
        assert_eq!(session.snapshot().value, frame_zero);

        let reopened = session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        assert_eq!(
            (reopened.identity.generation, reopened.identity.tick),
            (2, 0)
        );
        assert_eq!(reopened.value, frame_zero);
        let authored = session.presentation_asset(guard(&session), &slot).unwrap();
        assert_eq!(authored.value.content_address, FADE_SHA);
        assert_eq!(authored.value.asset.indices, base_asset.asset.indices);
        assert_ne!(
            authored.value.asset.palette_rgba8,
            base_asset.asset.palette_rgba8
        );
        assert_eq!(session.snapshot().value, frame_zero);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, frame_zero);
        let reset_asset = session.presentation_asset(guard(&session), &slot).unwrap();
        assert_eq!(reset_asset.value, authored.value);

        let restored = reissue_at_revision(&base, 3).unwrap();
        session.reopen(guard(&session), Arc::new(restored)).unwrap();
        assert_eq!(
            session
                .presentation_asset(guard(&session), &slot)
                .unwrap()
                .value
                .content_address,
            BASE_SHA
        );
        assert_eq!(session.snapshot().value, frame_zero);
        std::fs::remove_dir_all(workspace_root).unwrap();
        // No-Claim: this proves one qualified Level 1 one-frame Fireball
        // presentation slot, one package-retained palette alternative,
        // package-reload publication, explicit reopen, observational query,
        // reset retention, and base-definition restoration. It does not prove
        // animation, rendering, projectile gameplay changes, artifact import,
        // Level 2/3 presentation, Unity consumption, saves, or distribution.
    }

    #[test]
    fn campaign_backend_authors_real_owner_fireball_launch_sound_through_reopen_and_reset() {
        const CLASSIC: &str = "audio.fireball.launch.classic";
        const ALTERNATE: &str = "audio.fireball.launch.alternate";
        let root = level_one_descriptor_fixture_path();
        let owner_cache = level_one_owner_cache_path();
        let inputs = Mc2CampaignInputs::with_owner_cache(&root, &owner_cache);
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign_inputs(&inputs, &catalog).unwrap();
        let slot = SemanticId::parse(sim_definition::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID).unwrap();
        let descriptor = base.semantic_descriptor(&catalog, &slot).unwrap();
        assert_eq!(descriptor.access, sim_definition::Access::Writable);
        let compatible = base.compatible_presentation_artifacts(&slot).unwrap();
        assert_eq!(
            compatible
                .iter()
                .map(|artifact| artifact.artifact_id.as_str())
                .collect::<Vec<_>>(),
            vec![ALTERNATE, CLASSIC]
        );
        assert!(
            compatible
                .iter()
                .all(|artifact| artifact.kind == "audio_asset")
        );

        let workspace_root = temporary_workspace_path("campaign-fireball-launch-sound");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-fireball-launch-sound",
            base.clone(),
        )
        .unwrap();
        let incompatible = ChangeSetBuilder::new(
            "campaign-fireball-launch-sound",
            &base,
            "reject-projectile-as-sound",
            RequestedTiming::PackageReload,
        )
        .bind_asset(
            PresentationAssetSlot::FireballLaunchSound,
            ArtifactId::parse("presentation.fireball.projectile.base").unwrap(),
        )
        .build()
        .unwrap();
        let rejection = store.validate(&catalog, incompatible).unwrap();
        assert!(!rejection.accepted);
        assert!(
            rejection.diagnostics.iter().any(|diagnostic| {
                diagnostic.code == DefinitionErrorCode::TypeMismatch.as_str()
            })
        );

        let change_set = ChangeSetBuilder::new(
            "campaign-fireball-launch-sound",
            &base,
            "bind-alternate-fireball-launch-sound",
            RequestedTiming::PackageReload,
        )
        .bind_asset(
            PresentationAssetSlot::FireballLaunchSound,
            ArtifactId::parse(ALTERNATE).unwrap(),
        )
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change_set.clone()).unwrap();
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let authored = store.active_definition().unwrap();
        let alternate_value = sim_definition::SemanticValue::Reference(
            compatible
                .iter()
                .find(|artifact| artifact.artifact_id == ALTERNATE)
                .unwrap()
                .content_address
                .clone(),
        );
        assert_eq!(authored.value(&slot), Some(&alternate_value));

        let mut session =
            GameSession::open(&Mc2CampaignAdapter, Arc::new(base), 105, inputs).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .fireball_launch_sound_id,
            9,
            "publishing a package-reload edit cannot mutate an already-open session"
        );
        session.reopen(guard(&session), Arc::new(authored)).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .fireball_launch_sound_id,
            15
        );
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_left: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .effect_journal()
                .records()
                .iter()
                .any(|record| matches!(
                    record.effect,
                    CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::FireballLaunch,
                        sound_id: 15,
                        ..
                    })
                ))
        );
        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .fireball_launch_sound_id,
            15
        );
        std::fs::remove_dir_all(workspace_root).unwrap();
    }

    #[test]
    fn campaign_snapshot_projects_live_fireball_through_the_bound_semantic_asset() {
        const SLOT: &str = "presentation.spell.fireball.projectile_asset";
        const BASE_SHA: &str =
            "sha256:331df08c5fa8483d5dd75dc10abd9dd76cc26918d6447403b3f3199bc31f521d";
        const FADE_SHA: &str =
            "sha256:61059124cba22dd3086baab36bb7d12a9ab28ebf37d394827a49bea4f6c96784";

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let workspace_root = temporary_workspace_path("campaign-fireball-presentation-entity");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-fireball-presentation-authoring",
            base.clone(),
        )
        .unwrap();
        let authored = publish_fireball_projectile_asset(
            &store,
            &catalog,
            &base,
            "presentation.fireball.projectile.fade",
        );
        let mut baseline = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base),
            64,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let mut variant = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(authored),
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        assert!(baseline.snapshot().value.presentation_entities.is_empty());
        assert!(variant.snapshot().value.presentation_entities.is_empty());

        let command = GameCommand {
            cast_left: true,
            ..GameCommand::default()
        };
        let baseline_snapshot = baseline
            .step(guard(&baseline), command.clone())
            .unwrap()
            .value;
        let variant_snapshot = variant.step(guard(&variant), command).unwrap().value;
        assert_eq!(baseline_snapshot.state_hash, variant_snapshot.state_hash);
        assert_eq!(
            baseline_snapshot.terrain_hash,
            variant_snapshot.terrain_hash
        );
        assert_eq!(
            baseline_snapshot.effect_journal_sha256,
            variant_snapshot.effect_journal_sha256
        );
        let baseline_entity = baseline_snapshot
            .presentation_entities
            .first()
            .expect("ordinary cast projects one live Fireball");
        let variant_entity = variant_snapshot
            .presentation_entities
            .first()
            .expect("authored asset retains the same live Fireball");
        assert_eq!(baseline_snapshot.presentation_entities.len(), 1);
        assert_eq!(variant_snapshot.presentation_entities.len(), 1);
        assert_eq!(baseline_entity.kind.as_str(), "spell.fireball.projectile");
        assert_eq!(baseline_entity.logical_height, FIREBALL_LOGICAL_HEIGHT);
        assert_eq!(baseline_entity.asset.id, SLOT);
        assert_eq!(baseline_entity.asset.content_address, BASE_SHA);
        assert_eq!(variant_entity.asset.content_address, FADE_SHA);
        let source = &baseline
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .fireball_projectiles()[0];
        assert_eq!(
            baseline_entity.pose,
            PresentationPose {
                x: source.position.x,
                y: source.position.y,
                z: source.position.z,
                yaw: source.yaw,
                pitch: source.pitch,
            }
        );
        assert_eq!(baseline_entity.actor, variant_entity.actor);
        assert_eq!(baseline_entity.pose, variant_entity.pose);
        assert_eq!(baseline_entity.kind, variant_entity.kind);
        assert_eq!(
            baseline_entity.logical_height,
            variant_entity.logical_height
        );

        variant.reset(guard(&variant)).unwrap();
        assert!(variant.snapshot().value.presentation_entities.is_empty());
        assert_eq!(
            variant
                .presentation_asset(guard(&variant), &SemanticId::parse(SLOT).unwrap())
                .unwrap()
                .value
                .content_address,
            FADE_SHA
        );
        std::fs::remove_dir_all(workspace_root).unwrap();
        // No-Claim: this proves the real Level-1 ordinary Fireball is projected
        // as one opaque semantic presentation entity whose asset follows the
        // immutable definition binding. It does not render Unity pixels,
        // animate frames, project impacts, or support Level 2/3 assets.
    }

    #[test]
    fn campaign_snapshot_projects_authoritative_player_vitals_through_fireball_and_reset() {
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign(&root, &catalog).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            66,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();

        let initial = session.snapshot().value.player_vitals;
        let shared = session.backend().campaign.simulation().shared_spells();
        assert_eq!(
            initial,
            PlayerVitals {
                life: shared.player_entity().life,
                max_life: shared.player_entity().max_life,
                mana: shared.player_mana(),
                max_mana: shared.player_entity().max_mana,
            }
        );
        assert!(initial.life > 0);
        assert_eq!(initial.life, initial.max_life);
        assert_eq!(initial.mana, initial.max_mana);

        session
            .step(
                guard(&session),
                GameCommand {
                    cast_left: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let charged = session.snapshot().value.player_vitals;
        assert_eq!(charged.life, initial.life);
        assert_eq!(charged.max_life, initial.max_life);
        assert_eq!(charged.max_mana, initial.max_mana);
        assert_eq!(charged.mana, initial.mana - 100);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value.player_vitals, initial);
    }

    #[test]
    fn campaign_castle_charge_survives_following_player_movement_and_upkeep() {
        let root = level_one_descriptor_fixture_path();
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            67,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        // This focused charge boundary supplies the already-acquired spell;
        // the command, holder callback and following player visit are real.
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0, 2], Some(2))
            .unwrap();
        let shared = session.backend().campaign.simulation().shared_spells();
        let holder_slot = shared.local_player().enabled_spell_holders[2];
        let holder = shared
            .pickups()
            .iter()
            .chain(shared.holders())
            .chain(shared.dynamic_pickups())
            .find(|holder| holder.index == holder_slot)
            .unwrap();
        let cost = holder.max_mana;
        let before = shared.player_mana();
        assert!(cost > 0 && cost <= before);
        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.castle").unwrap()),
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .mana_regen,
            -cost
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(session.snapshot().value.player_vitals.mana, before - cost);
    }

    #[test]
    fn campaign_held_objective_input_keeps_source_text_visible_and_releases_for_opening_missions() {
        let catalog = default_catalog().unwrap();
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let cases = [
            "mc-bhq8-level1-collision-v5-night",
            "level2-day-block32-campaign-v2",
            "level3-day-block32-campaign-recipe-v2",
            "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
        ];
        for (index, path) in cases.into_iter().enumerate() {
            let root = generated.join(path);
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let mut session = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(definition),
                7_600 + index as u64,
                Mc2CampaignInputs::new(root),
            )
            .unwrap();
            for _ in 0..2 {
                let frame = session
                    .step(
                        guard(&session),
                        GameCommand {
                            show_objective: true,
                            ..Default::default()
                        },
                    )
                    .unwrap();
                assert_eq!(frame.value.objective_textbox_ticks, 1, "{path}");
                assert_eq!(
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .runtime()
                        .objective_textbox_ticks,
                    1,
                    "{path}: snapshot reads the canonical presentation carrier"
                );
            }
            let released = session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            assert_eq!(released.value.objective_textbox_ticks, 0, "{path}");
            assert!(matches!(
                session.backend().replay_operations.last(),
                Some(crate::game_runtime::ReplayOperation::Step { command })
                    if !command.show_objective
            ));
            let held = &session.backend().replay_operations[0];
            assert!(matches!(
                held,
                crate::game_runtime::ReplayOperation::Step { command }
                    if command.show_objective
            ));
            let tick = session.identity().tick;
            let paused_held = session
                .paused_frame_timed(guard(&session), 0, true)
                .unwrap();
            assert_eq!(paused_held.identity.tick, tick, "{path}");
            assert_eq!(paused_held.value.objective_textbox_ticks, 1, "{path}");
            assert!(matches!(
                session.backend().replay_operations.last(),
                Some(crate::game_runtime::ReplayOperation::PausedFrame {
                    show_objective: true,
                    ..
                })
            ));
            let paused_released = session
                .paused_frame_timed(guard(&session), 0, false)
                .unwrap();
            assert_eq!(paused_released.identity.tick, tick, "{path}");
            assert_eq!(paused_released.value.objective_textbox_ticks, 0, "{path}");
        }
    }

    #[test]
    fn campaign_snapshot_projects_semantic_objective_progress_for_real_levels_one_two_and_three() {
        let catalog = default_catalog().unwrap();
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let cases = [
            (
                generated.join("mc-bhq8-level1-collision-v5-night"),
                "objective.reach.my_beacon",
            ),
            (
                generated.join("level2-day-block32-campaign-v2"),
                "objective.reach.payahandra_ruins",
            ),
            (
                generated.join("level3-day-block32-campaign-recipe-v2"),
                "objective.clear.undead_horde",
            ),
        ];
        for (index, (root, current_objective)) in cases.into_iter().enumerate() {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let session = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(definition),
                70 + index as u64,
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            let snapshot = session.snapshot().value;
            assert_eq!(
                snapshot.objective_textbox_ticks,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .runtime()
                    .objective_textbox_ticks
            );
            assert_eq!(
                snapshot.exit_sequence_active,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .level_exit_sequence()
                    .active
            );
            let progress = snapshot.objective_progress;
            assert_eq!(
                progress.current_objective.as_ref().map(SemanticId::as_str),
                Some(current_objective)
            );
            assert_eq!(progress.completed_count, 0);
            assert_eq!(progress.total_count, 5);
            assert!(!progress.all_objectives_satisfied);
        }
    }

    #[test]
    fn campaign_snapshot_projects_completed_waypoint() {
        let catalog = default_catalog().unwrap();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night");
        let definition = load_mc2_campaign(&root, &catalog).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            73,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let first_waypoint = {
            let compatibility = session.backend().campaign.simulation();
            let stage = &compatibility.runtime().stages[0];
            crate::Position {
                x: stage.axis_x.cast_unsigned(),
                y: stage.axis_y.cast_unsigned(),
                z: compatibility.state.position.z,
            }
        };
        for _ in 0..512 {
            if session.snapshot().value.objective_progress.completed_count == 1 {
                break;
            }
            let state = session.backend().campaign.simulation().state;
            let desired =
                i16::try_from(crate::heading_for_positions(state.position, first_waypoint))
                    .expect("source heading is 11-bit");
            let correction = crate::turn_toward(state.yaw, desired, 127);
            session
                .step(
                    guard(&session),
                    GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        roll_axis: correction.clamp(-24, 24) as i8,
                        pitch_axis: -127,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let progressed = session.snapshot().value.objective_progress;
        assert_eq!(progressed.completed_count, 1);
        assert_eq!(progressed.total_count, 5);
        assert_eq!(
            progressed
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.reach.foot_of_spire")
        );
        assert!(!progressed.all_objectives_satisfied);
        // No-Claim: this proves initial objective IDs/counts from the real
        // package-bound L1/L2/L3 carriers and ordinary commanded L1 waypoint
        // advancement through the neutral snapshot. It does not complete a
        // level, stage combat, localize objective text, or prove clients.
    }
