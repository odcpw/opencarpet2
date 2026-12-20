

    #[test]
    fn campaign_backend_level_three_public_rest_turn_accepts_wrapped_heading_without_a_step() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            67,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let before = session.backend().campaign.simulation().state;
        assert_eq!(
            (
                before.yaw,
                before.roll_accumulator,
                before.target_speed,
                before.actual_speed
            ),
            (0, 0, 0, 0)
        );
        let hash = session.backend().campaign.state_hash();
        for heading in [2048, -2048, 4096] {
            turn_level_three_public_macro_to_heading(&mut session, heading);
            assert_eq!(session.backend().campaign.simulation().state, before);
            assert_eq!(session.backend().campaign.state_hash(), hash);
        }
        // A neighboring heading must still execute the ordinary turn and meet
        // the exact terminal-state assertion rather than being treated as zero.
        turn_level_three_public_macro_to_heading(&mut session, 2049);
        let turned = session.backend().campaign.simulation().state;
        assert_eq!(
            (
                turned.yaw,
                turned.roll_accumulator,
                turned.target_speed,
                turned.actual_speed
            ),
            (1, 0, 0, 0)
        );
        assert_eq!(turned.position.x, before.position.x);
        assert_eq!(turned.position.y, before.position.y);
        assert_ne!(session.backend().campaign.state_hash(), hash);
    }

    #[test]
    fn campaign_backend_level_three_public_translation_macros_match_every_predicted_callback() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            67,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let initial = session.backend().campaign.simulation().state;
        assert!(level_three_public_macro_state_is_unmodified(initial));
        assert_eq!((initial.target_speed, initial.actual_speed), (0, 0));

        turn_level_three_public_macro_to_heading(&mut session, 512);
        let turned = session.backend().campaign.simulation().state;
        assert_eq!((turned.yaw, turned.roll_accumulator), (512, 0));

        let ordinary = step_level_three_public_translation_macro(&mut session, false);
        assert_eq!(
            ordinary
                .iter()
                .map(|(evidence, _)| evidence.movement_resolution)
                .collect::<Vec<_>>(),
            vec!["accepted"; 4]
        );
        assert_eq!(
            ordinary
                .iter()
                .map(|(_, state)| (state.target_speed, state.actual_speed))
                .collect::<Vec<_>>(),
            vec![(16, 16), (32, 32), (16, 16), (0, 0)]
        );
        let after_ordinary = session.backend().campaign.simulation().state;
        assert_eq!(
            (after_ordinary.target_speed, after_ordinary.actual_speed),
            (0, 0)
        );
        assert_ne!(after_ordinary.position, initial.position);

        let before_precision = after_ordinary.position;
        let precision = step_level_three_public_translation_macro(&mut session, true);
        assert_eq!(
            precision
                .iter()
                .map(|(evidence, _)| evidence.movement_resolution)
                .collect::<Vec<_>>(),
            vec!["accepted"; 2]
        );
        assert_eq!(
            precision
                .iter()
                .map(|(_, state)| (state.target_speed, state.actual_speed))
                .collect::<Vec<_>>(),
            vec![(16, 16), (0, 0)]
        );
        let after_precision = session.backend().campaign.simulation().state;
        assert_eq!(
            (after_precision.target_speed, after_precision.actual_speed),
            (0, 0)
        );
        assert_ne!(after_precision.position, before_precision);
    }

    #[test]
    fn campaign_backend_level_three_public_macro_traverses_prior_stalled_coordinate() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            68,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let stalled = crate::Position {
            x: 20_617,
            y: 36_108,
            z: 2_769,
        };
        let player = session.backend().campaign.simulation().state.entity_index;
        {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .set_entity_position(player, stalled)
                .unwrap();
            let state = &mut compatibility.campaign_state_mut().core_mut().state;
            state.yaw = 2_045;
            state.roll_accumulator = 28;
            state.target_speed = 80;
            state.actual_speed = 80;
        }

        normalize_level_three_public_macro_to_rest(&mut session);
        let macro_origin = session.backend().campaign.simulation().state.position;
        let start = session.backend().campaign.simulation().state;
        let mut selected = None;
        for offset in 0_i16..32 {
            for signed_offset in [offset, -offset] {
                if offset == 0 && signed_offset < 0 {
                    continue;
                }
                let desired =
                    2_045_i16.wrapping_add(signed_offset.wrapping_mul(64)) & crate::ANGLE_MASK;
                let mut commands =
                    level_three_turn_at_rest_commands_for_test(&session, start, desired);
                commands.extend(level_three_public_translation_macro_commands(false));
                if let Some(destination) =
                    level_three_public_macro_sequence_destination_for_test(&session, &commands)
                {
                    selected = Some((commands, destination));
                    break;
                }
            }
            if selected.is_some() {
                break;
            }
        }
        let (commands, predicted_destination) = selected
            .expect("one exact public command macro traverses the prior stalled coordinate");
        for command in commands {
            step_level_three_public_macro_command(&mut session, command);
        }
        let completed = session.backend().campaign.simulation().state;
        assert_eq!(completed.position, predicted_destination);
        assert_eq!((completed.target_speed, completed.actual_speed), (0, 0));
        assert_ne!(completed.position, macro_origin);
        let traveled = crate::legacy_sqrt(
            i32::from(
                completed
                    .position
                    .x
                    .wrapping_sub(macro_origin.x)
                    .cast_signed(),
            )
            .wrapping_pow(2)
            .wrapping_add(
                i32::from(
                    completed
                        .position
                        .y
                        .wrapping_sub(macro_origin.y)
                        .cast_signed(),
                )
                .wrapping_pow(2),
            )
            .cast_unsigned(),
        );
        assert!(traveled > 0 && traveled <= 64);
    }

    #[test]
    fn campaign_backend_level_three_public_high_speed_controller_closes_on_moving_dragon() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            69,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        let root_slot = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|target| target.source_slot)
            .expect("one qualified guardian Dragon root is active")
            .source_slot;
        let player = session.backend().campaign.simulation().state.entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(
                player,
                crate::Position {
                    x: 14_151,
                    y: 30_530,
                    z: 1_440,
                },
            )
            .unwrap();
        let initial_life = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .life;
        let initial_root_position = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .find(|target| target.source_slot == root_slot)
            .expect("the selected guardian root remains current")
            .position;
        let initial_gap = level_three_dragon_launch_gap_for_test(
            session.backend().campaign.simulation(),
            Some(root_slot),
        )
        .expect("one current body belongs to the selected guardian")
        .2;
        assert!(initial_gap > 0);

        let mut saw_source_max_speed = false;
        let mut representative_states = BTreeSet::new();
        let mut source_center_comparisons = 0_usize;
        for _ in 0..=640 {
            let (_, _, gap) = level_three_dragon_launch_gap_for_test(
                session.backend().campaign.simulation(),
                Some(root_slot),
            )
            .expect("the moving guardian retains one current body");
            if gap == 0 {
                break;
            }
            let (chosen_score, command) =
                level_three_public_high_speed_pursuit_command_for_test(&session, Some(root_slot))
                    .expect(
                        "one exact public high-speed command safely closes on the moving guardian",
                    );
            let state = session.backend().campaign.simulation().state;
            let signature = (state.actual_speed, state.yaw >> 7, gap >> 9);
            if representative_states.len() < 16 && representative_states.insert(signature) {
                let source_roll =
                    level_three_source_pursuit_roll_for_test(&session, Some(root_slot))
                        .expect("the current guardian exposes its source steering roll");
                let (source_score, _) =
                    level_three_public_high_speed_pursuit_candidate_for_test(
                        &session,
                        Some(root_slot),
                        source_roll,
                    )
                    .expect(
                        "the source-centered command remains progressing, non-rejected, and life-preserving across the representative pursuit corpus",
                    );
                assert!(
                    chosen_score <= source_score,
                    "the bounded source-centered stencil cannot choose a worse production score: chosen={chosen_score:?} source={source_score:?} roll={source_roll} state={state:?}"
                );
                source_center_comparisons += 1;
            }
            step_level_three_public_macro_command(&mut session, command);
            saw_source_max_speed |=
                session.backend().campaign.simulation().state.actual_speed == crate::SPEED_LIMIT;
        }
        let compatibility = session.backend().campaign.simulation();
        let (_, _, final_gap) =
            level_three_dragon_launch_gap_for_test(compatibility, Some(root_slot))
                .expect("the selected guardian retains a current body at closure");
        assert_eq!(final_gap, 0);
        assert!(saw_source_max_speed);
        assert!(
            source_center_comparisons >= 8,
            "the exact authored pursuit supplies a bounded representative source-centered corpus"
        );
        assert_eq!(
            compatibility.shared_spells().player_entity().life,
            initial_life
        );
        let current_root_position = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .find(|target| target.source_slot == root_slot)
            .expect("the selected guardian root remains current")
            .position;
        assert_ne!(current_root_position, initial_root_position);
    }

    #[test]
    fn campaign_backend_level_three_public_pursuit_recovers_prior_slot121_stall() {
        const TARGET_SLOT: u16 = 121;
        const TARGET_GENERATION: u32 = 4;
        const PLAYER_POSITION: crate::Position = crate::Position {
            x: 61_280,
            y: 38_657,
            z: 256,
        };
        const TARGET_POSITION: crate::Position = crate::Position {
            x: 65_226,
            y: 33_380,
            z: 1_296,
        };

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            71,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .apply_carried_spell_families(&[0, 2], Some(0))
            .unwrap();
        drive_real_level_three_skeleton_horde_to_guardian_dragons_for_test(&mut session);
        build_real_level_three_carried_castle_for_test(&mut session);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let player = session.backend().campaign.simulation().state.entity_index;
        let desired_root = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == TARGET_SLOT)
            .expect("the carried-Castle fixture allocates the observed Dragon part at slot121")
            .entity_id;
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(TARGET_SLOT),
            TARGET_GENERATION
        );
        let (root_generation, root_position, family) = {
            let world = session.backend().campaign.simulation().world_objects();
            let root = world.authored_class5().iter().find(|row| {
                row.active && row.model == 0 && row.source_entity_index == desired_root
            }).expect("the observed part retains its live Dragon root");
            let family = world.authored_dragon_parts().iter()
                .filter(|part| part.active && part.entity_id == desired_root)
                .map(|part| (part.source_entity_index, world.slot_generation(part.source_entity_index), part.position))
                .collect::<Vec<_>>();
            assert_eq!(family.len(), crate::level_definition::DRAGON_CLASS_PROPERTIES.part_spacing.len());
            assert!(family.iter().any(|&(slot, generation, _)| slot == TARGET_SLOT && generation == TARGET_GENERATION));
            (world.slot_generation(desired_root), root.position, family)
        };
        assert!(session.backend_mut().campaign.simulation_mut().fixture_world_objects_mut()
            .stage_authored_dragon_family_position_for_test(desired_root, TARGET_POSITION));
        {
            let world = session.backend().campaign.simulation().world_objects();
            assert_eq!(world.slot_generation(desired_root), root_generation);
            for &(slot, generation, previous) in &family {
                let part = world.authored_dragon_parts().iter().find(|part| {
                    part.active && part.source_entity_index == slot && part.entity_id == desired_root
                }).expect("the staged Dragon retains each original body");
                assert_eq!(world.slot_generation(slot), generation);
                assert_eq!(part.position, crate::Position {
                    x: TARGET_POSITION.x.wrapping_add(previous.x.wrapping_sub(root_position.x)),
                    y: TARGET_POSITION.y.wrapping_add(previous.y.wrapping_sub(root_position.y)),
                    z: TARGET_POSITION.z.wrapping_add(previous.z.wrapping_sub(root_position.z)),
                });
            }
        }
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, PLAYER_POSITION)
            .unwrap();
        {
            let state = &mut session.backend_mut().campaign.simulation_mut().state;
            state.yaw = 1_233;
            state.roll_accumulator = 0;
            state.target_speed = crate::SPEED_LIMIT;
            state.actual_speed = crate::SPEED_LIMIT;
        }
        let initial = level_three_dragon_launch_gap_for_test(
            session.backend().campaign.simulation(),
            Some(desired_root),
        )
        .expect("the exact staged target remains current");
        assert_eq!(
            (
                initial.0.source_slot,
                initial.0.generation,
                initial.0.position
            ),
            (desired_root, root_generation, TARGET_POSITION)
        );
        let initial_gap = initial.2;
        assert!(initial_gap > 0);

        for _ in 0..=640 {
            let (_, _, gap) = level_three_dragon_launch_gap_for_test(
                session.backend().campaign.simulation(),
                Some(desired_root),
            )
            .expect("the moving Dragon retains a current launch target");
            if gap == 0 {
                break;
            }
            let (_, command) = level_three_public_high_speed_pursuit_command_for_test(
                &session,
                Some(desired_root),
            )
            .expect("signed braking and bounded turn lookahead recover the observed stall");
            step_level_three_public_macro_command(&mut session, command);
        }
        let final_gap = level_three_dragon_launch_gap_for_test(
            session.backend().campaign.simulation(),
            Some(desired_root),
        )
        .expect("the selected Dragon retains a current launch target")
        .2;
        assert_eq!(final_gap, 0);
        assert!(
            final_gap < initial_gap,
            "public callbacks must decrease the source launch gap"
        );
    }

    #[test]
    fn campaign_backend_level_three_public_retreat_stencil_clears_close_moving_dragon_and_tail() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            69,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        let player = session.backend().campaign.simulation().state.entity_index;
        let root = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|target| target.source_slot)
            .expect("one qualified guardian Dragon root is active");
        let close_position = crate::Position {
            x: root.position.x.wrapping_add(568),
            y: root.position.y.wrapping_sub(524),
            z: root.position.z.wrapping_sub(1_467),
        };
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, close_position)
            .unwrap();
        {
            let state = &mut session.backend_mut().campaign.simulation_mut().state;
            state.yaw = 68;
            state.roll_accumulator = -5;
            state.target_speed = crate::SPEED_LIMIT;
            state.actual_speed = crate::SPEED_LIMIT;
        }
        let initial_life = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .life;
        let economy_event_start = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .events()
            .len();
        let dragon_roots = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .map(|target| target.source_slot)
            .collect::<BTreeSet<_>>();
        let (initial_separation, _, _) =
            level_three_dragon_retreat_state_for_test(session.backend().campaign.simulation())
                .expect("the close Dragon remains current");
        assert!((700..=850).contains(&initial_separation));

        let mut saw_player_latch = false;
        let mut saw_hostile_transient = false;
        let mut saw_source_max_speed = false;
        let mut minimum_player_life = initial_life;
        let mut attributed_hit_steps = 0_usize;
        let mut cleared = false;
        for turn in 0..=level_three_dragon_retreat_bound(initial_separation) {
            let (minimum_distance, player_latches, hostile_transients) =
                level_three_dragon_retreat_state_for_test(session.backend().campaign.simulation())
                    .expect("the authored moving Dragon remains current through retreat");
            saw_player_latch |= player_latches != 0;
            saw_hostile_transient |= hostile_transients != 0;
            if minimum_distance > crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE
                && player_latches == 0
                && hostile_transients == 0
            {
                cleared = true;
                break;
            }
            let (_, command) = level_three_public_high_speed_retreat_command_for_test(&session, None)
                .unwrap_or_else(|| {
                    let compatibility = session.backend().campaign.simulation();
                    let center = level_three_source_retreat_roll_for_test(&session)
                        .expect("one current root supplies the retreat center");
                    let candidate_census =
                        level_three_source_pursuit_roll_stencil_for_test(center)
                            .into_iter()
                            .map(|roll_axis| {
                                let command = GameCommand {
                                    longitudinal: LongitudinalControl::Accelerate,
                                    roll_axis,
                                    ..GameCommand::default()
                                };
                                let mut predicted = session.backend().campaign.clone();
                                let evidence = predicted.step_with_tuning(
                                    campaign_player_command(&command),
                                    CAMPAIGN_SPEED_INDEX,
                                    session.backend().flight_binding.tuning(),
                                );
                                let predicted_compatibility = predicted.simulation();
                                (
                                    roll_axis,
                                    evidence
                                        .first()
                                        .map(|evidence| evidence.movement_resolution),
                                    predicted_compatibility
                                        .shared_spells()
                                        .player_entity()
                                        .life,
                                    predicted_compatibility.state.position,
                                    level_three_public_macro_state_is_unmodified(
                                        predicted_compatibility.state,
                                    ),
                                    level_three_dragon_retreat_state_for_test(
                                        predicted_compatibility,
                                    ),
                                )
                            })
                            .collect::<Vec<_>>();
                    panic!(
                        "the bounded exact public stencil retains one safe retreat command: turn={turn} retreat_state={:?} player=(life {}, position {:?}, yaw {}, roll {}, speed ({},{})) candidates={candidate_census:?}",
                        level_three_dragon_retreat_state_for_test(compatibility),
                        compatibility.shared_spells().player_entity().life,
                        compatibility.state.position,
                        compatibility.state.yaw,
                        compatibility.state.roll_accumulator,
                        compatibility.state.target_speed,
                        compatibility.state.actual_speed,
                    )
                });
            let before_life = session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .life;
            step_level_three_public_macro_command(&mut session, command);
            let after_life = session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .life;
            if after_life < before_life {
                assert_eq!(
                    after_life,
                    before_life - 500,
                    "the exact Dragon pulse starts the source healing cooldown before upkeep"
                );
                attributed_hit_steps += 1;
            }
            minimum_player_life = minimum_player_life.min(after_life);
            saw_source_max_speed |=
                session.backend().campaign.simulation().state.actual_speed == crate::SPEED_LIMIT;
        }
        assert!(
            cleared,
            "the exact retreat clears range, aggro, and its source tail"
        );
        assert!(saw_player_latch || saw_hostile_transient);
        assert!(saw_source_max_speed);
        assert!(minimum_player_life > 0);
        let compatibility = session.backend().campaign.simulation();
        let attributed_hits = compatibility.world_objects().events()[economy_event_start..]
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index,
                        attacker_entity_index,
                        damage: 500,
                        lethal: false,
                    } if *target_entity_index == player
                        && dragon_roots.contains(attacker_entity_index)
                )
            })
            .count();
        assert!(attributed_hits > 0);
        assert_eq!(attributed_hits, attributed_hit_steps);
        assert_eq!(
            compatibility.shared_spells().player_entity().life > 0,
            true,
            "the exact source-attributed hit remains nonlethal through retreat"
        );
    }

    #[test]
    fn campaign_backend_level_three_turn17_map_edge_retreat_candidate_census() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            69,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        let player = session.backend().campaign.simulation().state.entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(
                player,
                crate::Position {
                    x: 62_994,
                    y: 36_345,
                    z: 256,
                },
            )
            .unwrap();
        {
            let state = &mut session.backend_mut().campaign.simulation_mut().state;
            state.yaw = 1_233;
            state.roll_accumulator = 0;
            state.target_speed = crate::SPEED_LIMIT;
            state.actual_speed = crate::SPEED_LIMIT;
        }
        let stencil = level_three_source_pursuit_roll_stencil_for_test(0);
        let mut census = Vec::new();
        for longitudinal in [
            LongitudinalControl::Accelerate,
            LongitudinalControl::Coast,
            LongitudinalControl::Decelerate,
        ] {
            for roll_axis in stencil.iter().copied() {
                let command = GameCommand {
                    longitudinal,
                    roll_axis,
                    ..GameCommand::default()
                };
                let before = session.backend().campaign.simulation();
                let before_life = before.shared_spells().player_entity().life;
                let before_holders = before.shared_spells().local_player().enabled_spell_holders;
                let mut predicted = session.backend().campaign.clone();
                let evidence = predicted.step_with_tuning(
                    campaign_player_command(&command),
                    CAMPAIGN_SPEED_INDEX,
                    session.backend().flight_binding.tuning(),
                );
                let evidence = evidence.first().expect("one local player movement receipt");
                let after = predicted.simulation();
                let dx = i32::from(
                    evidence
                        .committed
                        .x
                        .wrapping_sub(evidence.before.x)
                        .cast_signed(),
                );
                let dy = i32::from(
                    evidence
                        .committed
                        .y
                        .wrapping_sub(evidence.before.y)
                        .cast_signed(),
                );
                let attributed =
                    level_three_source_attributed_retreat_damage_for_test(before, after);
                let accepted = level_three_public_high_speed_retreat_candidate_for_test(
                    &session,
                    longitudinal,
                    roll_axis,
                    true,
                    None,
                )
                .is_some();
                census.push(format!(
                    "{longitudinal:?}/{roll_axis}: resolution={} delta=({dx},{dy}) speed=({},{}) life={before_life}->{} attributed={attributed:?} min_root={:?} holders={} dead={} unmodified={} recovery_latch={} accepted={accepted}",
                    evidence.movement_resolution,
                    after.state.target_speed,
                    after.state.actual_speed,
                    after.shared_spells().player_entity().life,
                    level_three_dragon_retreat_state_for_test(after),
                    after.shared_spells().local_player().enabled_spell_holders == before_holders,
                    after.shared_spells().player_entity().life <= 0,
                    level_three_public_macro_state_is_unmodified(after.state),
                    after.state.recovery_latch,
                ));
            }
        }
        let current_choice = level_three_public_high_speed_retreat_command_for_test(&session, None);
        {
            let state = &mut session.backend_mut().campaign.simulation_mut().state;
            state.target_speed = 0;
            state.actual_speed = 0;
        }
        let at_rest_lookahead = level_three_public_at_rest_retreat_turn_for_test(&session, None);
        eprintln!(
            "turn17 current_choice={current_choice:?} at_rest_lookahead={at_rest_lookahead:?} census={census:#?}"
        );
        assert_eq!(census.len(), 3 * stencil.len());
    }

    #[test]
    fn campaign_backend_level_three_dragon_observer_separates_player_and_hostile_deltas() {
        let target = |source_slot, root_slot, life, attacker| DragonFireballTarget {
            source_slot,
            generation: 1,
            root_slot,
            life,
            attacker,
            position: crate::Position::default(),
            half_width: 120,
            vertical_offset: 92,
            half_height: 92,
        };
        let player = 119;
        let launches = BTreeSet::from([(148, 6, player)]);
        let births = BTreeSet::from([(298, 7, 148, 6, player)]);
        assert!(actual_dragon_player_impact_for_test(298, 7, 148, player, &launches, &births));
        assert!(!actual_dragon_player_impact_for_test(298, 8, 148, player, &launches, &births),
            "a later impact occupant at the same address is not this shot");
        assert!(!actual_dragon_player_impact_for_test(298, 7, 148, player,
            &BTreeSet::from([(148, 5, player)]), &births),
            "a later projectile occupant cannot inherit an earlier launch receipt");
        assert!(!actual_dragon_player_impact_for_test(298, 7, 148, player,
            &BTreeSet::from([(148, 6, player + 1)]), &births),
            "the same slot and generation from another owner is not the player's shot");
        let prior_player = target(260, 258, 4_000, 0);
        let current_player = target(260, 258, 3_750, player);
        let prior_hostile = target(261, 258, 3_750, 0);
        let current_hostile = target(261, 258, 3_250, 258);
        let live_root = target(258, 258, 4_000, 0);
        let current = vec![live_root, current_player, current_hostile];
        let corroborated = BTreeSet::new();

        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_player,
                current_player,
                &current,
                player,
                &corroborated,
            ),
            None,
            "a body life delta alone is not proof of this player's impact"
        );
        let corroborated = BTreeSet::from([(260, 1)]);
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_player, current_player, &current, player, &corroborated,
            ),
            Some(DragonDamageAttribution::Player)
        );
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_player, current_player, &current, player, &BTreeSet::from([(260, 2)]),
            ),
            None,
            "a reused address with a different generation cannot corroborate a hit"
        );
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_hostile,
                current_hostile,
                &current,
                player,
                &corroborated,
            ),
            Some(DragonDamageAttribution::Dragon(258))
        );
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_hostile,
                target(261, 258, 3_450, 258),
                &current,
                player,
                &corroborated,
            ),
            None,
            "a live Dragon attacker does not explain a non-source payload"
        );
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                prior_hostile,
                target(261, 258, 3_250, 257),
                &current,
                player,
                &corroborated,
            ),
            None,
            "a 500-point delta from a non-live root remains unexplained"
        );
        assert_eq!(
            level_three_direct_dragon_damage_attribution_for_test(
                live_root,
                target(258, 258, 3_750, player),
                &current,
                player,
                &corroborated,
            ),
            None,
            "a player-owned root delta requires the observed class-10 overlap or mailbox"
        );

        let roots = BTreeSet::from([119_u16]);
        let projectiles = BTreeSet::from([(148_u16, 6_u32, 119_u16)]);
        let impact = BTreeSet::from([(298_u16, 7_u32, 148_u16, 119_u16)]);
        assert_eq!(
            level_three_generation_qualified_dragon_impact_root_for_test(
                298,
                &roots,
                &impact,
                &projectiles,
            ),
            Some(119),
            "the current class-10 attacker links through its current class-9 parent to the live root"
        );
        assert_eq!(
            level_three_generation_qualified_dragon_impact_root_for_test(
                298,
                &roots,
                &BTreeSet::from([(298_u16, 7_u32, 149_u16, 119_u16)]),
                &projectiles,
            ),
            None,
            "an unrelated parent slot cannot attribute the impact"
        );
        assert_eq!(
            level_three_generation_qualified_dragon_impact_root_for_test(
                298,
                &roots,
                &impact,
                &BTreeSet::from([(148_u16, 6_u32, 273_u16)]),
            ),
            None,
            "a class-9 parent owned by a different root cannot attribute the impact"
        );
        assert_eq!(
            level_three_generation_qualified_dragon_impact_root_for_test(
                151,
                &roots,
                &impact,
                &projectiles,
            ),
            None,
            "an unrelated impact slot remains rejected"
        );

        let unique_transient = |parent_candidates,
                                impact_dispatches,
                                impact_sounds,
                                player_damage_events,
                                competing_hostile_impacts,
                                generation_after| {
            level_three_unique_transient_dragon_impact_for_test(
                parent_candidates,
                true,
                impact_dispatches,
                impact_sounds,
                player_damage_events,
                competing_hostile_impacts,
                7,
                generation_after,
            )
        };
        assert!(unique_transient(1, 1, 1, 1, 0, 8));
        assert!(
            !unique_transient(1, 0, 1, 1, 0, 8),
            "a missing first-impact dispatch cannot explain transient damage"
        );
        assert!(
            !unique_transient(2, 1, 1, 1, 0, 8),
            "multiple hostile parent projectiles remain ambiguous"
        );
        assert!(
            !unique_transient(1, 1, 1, 1, 0, 7),
            "a stale attacker-slot generation remains rejected"
        );
        assert!(
            !unique_transient(1, 1, 1, 1, 1, 8),
            "a competing hostile impact remains ambiguous"
        );
        assert!(
            !unique_transient(1, 1, 1, 2, 0, 8),
            "multiple player damage receipts remain ambiguous"
        );
        assert!(
            !level_three_unique_transient_dragon_impact_for_test(1, false, 1, 1, 1, 0, 7, 8),
            "a nonterminal parent projectile cannot explain a transient impact"
        );
    }

    #[test]
    fn campaign_backend_level_three_imported_worm_damage_requires_current_action26_source() {
        let valid = LevelThreeImportedWormAttackerState {
            slot: 150,
            source_id: 150,
            generation: 0,
            active: true,
            map_linked: true,
            drawing_disabled: false,
            class: 5,
            model: 3,
            action: 26,
            life: 7_750,
            target: 252,
        };
        let accepted = |state| level_three_source_imported_worm_attacker_for_test(state, 150, 252);
        assert!(
            accepted(valid),
            "the current fixed package row159/slot150 action-26 Worm can own its exact 500-point Fireball damage"
        );
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            action: 25,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            class: 4,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            model: 2,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            active: false,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            map_linked: false,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            generation: 1,
            ..valid
        }));
        assert!(!accepted(LevelThreeImportedWormAttackerState {
            target: 251,
            ..valid
        }));
    }

    #[test]
    fn campaign_backend_level_three_dragon_observer_pages_past_dense_effect_noise() {
        let before = crate::campaign::journal::EffectJournal::new();
        let mut after = before.clone();
        for sequence in 0..65_u32 {
            after.append_flight(
                sequence,
                FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::FireballImpact,
                    entity_index: 149,
                    player_index: -1,
                    sound_id: 3,
                },
            );
        }
        let missing_impact = after.clone();
        after.append_flight(
            65,
            FlightEvent::PrepareSound {
                audio_site: crate::MissionAudioSite::FireballImpact,
                entity_index: 298,
                player_index: -1,
                sound_id: 3,
            },
        );

        let records = level_three_effect_records_after_for_test(&before, &after)
            .expect("dense retained effects remain exhaustively page-readable");
        assert_eq!(records.len(), 66);
        assert_eq!(records.first().map(|record| record.sequence), Some(0));
        assert_eq!(records.last().map(|record| record.sequence), Some(65));
        assert_eq!(
            records
                .iter()
                .filter(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::FireballImpact,
                        entity_index: 298,
                        sound_id: 3,
                        ..
                    })
                ))
                .count(),
            1,
            "the unique impact after 65 preceding effects must be read from the second page"
        );
        assert!(
            level_three_effect_records_after_for_test(&before, &missing_impact)
                .expect("dense noise remains page-readable")
                .iter()
                .all(|record| !matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::FireballImpact,
                        entity_index: 298,
                        sound_id: 3,
                        ..
                    })
                )),
            "dense noise without the exact impact receipt must remain negative"
        );
    }

    #[test]
    fn campaign_backend_level_three_ordinary_dragon_fireball_reaches_player() {
        let package = level_three_descriptor_fixture_path();
        let definition = Arc::new(load_mc2_campaign(&package, &default_catalog().unwrap()).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, definition, 69, Mc2CampaignInputs::new(&package),
        ).unwrap();
        session.backend_mut().campaign.simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .expect("the real Level3 guardian group is the declared encounter boundary");
        let simulation = session.backend().campaign.simulation();
        let player = simulation.state.entity_index;
        let player_handle = simulation.source_arena().handle(player).expect("current player");
        let roots = simulation.world_objects().authored_class5().iter()
            .filter(|row| row.active && row.model == 0 && [141, 142].contains(&row.authored_index))
            .map(|row| (row.source_entity_index,
                simulation.source_arena().handle(row.source_entity_index).unwrap()))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(roots.len(), 2, "actual group1 constructs both guardian roots");
        let first = simulation.world_objects().authored_class5().iter()
            .filter(|row| roots.contains_key(&row.source_entity_index))
            .min_by_key(|row| row.source_entity_index).unwrap();
        let mut encounter = first.position;
        crate::move_entity(&mut encounter, first.yaw, 0, 2_048);
        // Only the player is placed in the Dragon's real view. All actors,
        // allocation capacity, target selection, clocks and damage stay live.
        session.backend_mut().campaign.simulation_mut()
            .set_entity_position(player, encounter).unwrap();

        let mut observed_projectiles = BTreeSet::<(u16, u32, u16)>::new();
        let mut impact_births = BTreeSet::<(u16, u32, u16, u32, u16)>::new();
        let mut confirmed_hits = BTreeSet::<u16>::new();
        let mut damage_owners = BTreeSet::<u16>::new();
        let mut sounding_roots = BTreeSet::<u16>::new();
        let mut fallback_used = false;
        let mut first_projectile_turn = None;
        let mut diagnostics = Vec::new();
        for turn in 0..256 {
            let before = session.backend().campaign.simulation();
            let events_before = before.world_objects().events().len();
            let journal_before = before.effect_journal().clone();
            let life_before = before.shared_spells().player_entity().life;
            if turn >= 48 && !fallback_used && confirmed_hits.is_empty()
                && let Some(projectile) = before.world_objects().fireball_projectiles().iter()
                    .find(|row| row.active && row.origin == crate::native_world::FireballProjectileOrigin::Dragon
                        && row.target_source_entity_index == player
                        && observed_projectiles.contains(&(row.source_entity_index,
                            before.world_objects().slot_generation(row.source_entity_index), row.owner_entity_index)))
                    .copied()
            {
                // If the literal root-facing encounter has not hit by turn48,
                // move only the player ahead of an already observed real flyer.
                let mut position = projectile.position;
                crate::move_entity(&mut position, projectile.yaw, projectile.pitch, projectile.actual_speed);
                session.backend_mut().campaign.simulation_mut()
                    .set_entity_position(player, position).unwrap();
                fallback_used = true;
            }
            let mut callbacks = Vec::new();
            let mut player_launches = BTreeSet::new();
            step_dragon_public_command_with_impact_trace_for_test(
                &mut session, GameCommand::default(), player, &mut callbacks,
                &mut player_launches, &mut impact_births,
            );
            let after = session.backend().campaign.simulation();
            assert!(after.dispatch_events().iter().all(|event| !matches!(event,
                crate::native_world::Mc2DispatchEvent::Error { .. })),
                "ordinary Dragon source turn {turn}: {:?}", after.dispatch_events());
            for projectile in after.world_objects().fireball_projectiles().iter().filter(|row|
                row.active && row.origin == crate::native_world::FireballProjectileOrigin::Dragon
                    && row.target_source_entity_index == player)
            {
                if roots.get(&projectile.owner_entity_index).is_some_and(|handle|
                    after.source_arena().handle(projectile.owner_entity_index) == Some(*handle))
                {
                    observed_projectiles.insert((projectile.source_entity_index,
                        after.world_objects().slot_generation(projectile.source_entity_index),
                        projectile.owner_entity_index));
                    first_projectile_turn.get_or_insert(turn);
                }
            }
            for record in level_three_effect_records_after_for_test(&journal_before, after.effect_journal())
                .expect("ordinary encounter audio journal remains readable")
            {
                if let crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::DragonFireball,
                    entity_index, sound_id: 8, ..
                }) = record.effect
                    && roots.contains_key(&entity_index)
                { sounding_roots.insert(entity_index); }
            }
            for callback in callbacks {
                let impact = callback.source_impact.map(|(generation, row)|
                    (row.source_entity_index, generation, row.parent_entity_index, row.parent_entity_id, row.subspell_index))
                    .or_else(|| callback.source_raw_impact.as_ref().and_then(|(generation, row)| {
                        impact_births.iter().find(|&&(slot, born, _, _, owner)|
                            slot == row.index && born == *generation && owner == row.source_id)
                            .map(|&(_, _, parent, _, _)| (row.index, *generation, parent, row.source_id, row.subspell_index))
                    }));
                let Some((slot, generation, parent, owner, payload)) = impact else { continue; };
                let wrote_player = callback.mailbox_before.zip(callback.mailbox_after).is_some_and(|(before, after)| {
                    let damage = if before.1 == 0 { 500 } else { before.0.wrapping_add(500) };
                    after == (damage, owner)
                });
                if callback.target_slot == player && callback.target_generation == player_handle.generation
                    && callback.source_slot == Some(slot) && callback.pulse.owner == owner
                    && callback.pulse.payload == 500 && payload == 500 && wrote_player
                    && roots.get(&owner).is_some_and(|handle| after.source_arena().handle(owner) == Some(*handle))
                    && actual_dragon_player_impact_for_test(slot, generation, parent, owner,
                        &observed_projectiles, &impact_births)
                { confirmed_hits.insert(owner); }
            }
            for event in &after.world_objects().events()[events_before..] {
                if let crate::native_world::EconomyEvent::DamageApplied {
                    target_entity_index, attacker_entity_index, damage: 500, ..
                } = event
                    && *target_entity_index == player && confirmed_hits.contains(attacker_entity_index)
                { damage_owners.insert(*attacker_entity_index); }
            }
            if diagnostics.len() < 12 && (turn < 4 || first_projectile_turn == Some(turn)
                || !confirmed_hits.is_empty() || life_before != after.shared_spells().player_entity().life)
            {
                diagnostics.push(format!("turn={turn} player_life={life_before}->{} projectiles={observed_projectiles:?} births={impact_births:?} hits={confirmed_hits:?} damage={damage_owners:?} sounds={sounding_roots:?}",
                    after.shared_spells().player_entity().life));
            }
            if confirmed_hits.iter().any(|owner| damage_owners.contains(owner) && sounding_roots.contains(owner)) {
                eprintln!("ordinary Dragon attack: shot={observed_projectiles:?} impacts={impact_births:?} hit={confirmed_hits:?} damage={damage_owners:?} sounds={sounding_roots:?} player_contact_control={fallback_used}");
                return;
            }
            assert!(after.shared_spells().player_entity().life >= 0,
                "player died before correlated Dragon damage: {diagnostics:#?}");
            if turn == 64 {
                assert!(!observed_projectiles.is_empty(),
                    "no live Dragon-owned player-target Fireball by turn64: {diagnostics:#?}");
            }
        }
        panic!("ordinary Dragon attack did not reach player: projectiles={observed_projectiles:?} births={impact_births:?} hits={confirmed_hits:?} damage={damage_owners:?} sounds={sounding_roots:?} fallback={fallback_used} trace={diagnostics:#?}");
    }

    #[test]
    fn campaign_backend_level_three_transient_dragon_impact_is_attributed_from_one_numeric_step() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            69,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        let player = session.backend().campaign.simulation().state.entity_index;
        let skeleton_slots = session
            .backend()
            .campaign
            .simulation()
            .entities()
            .iter()
            .filter(|entity| {
                entity.active && entity.index < player && entity.class == 5 && entity.model == 9
            })
            .take(2)
            .map(|entity| entity.index)
            .collect::<Vec<_>>();
        assert_eq!(skeleton_slots.len(), 2);
        for source_slot in &skeleton_slots {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .stage_imported_skeleton_fireball_damage_for_test(*source_slot, player, 1_500)
                .unwrap();
        }
        for _ in 0..32 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if skeleton_slots.iter().all(|slot| {
                !session.backend().campaign.simulation().entities()[usize::from(*slot)].active
            }) {
                break;
            }
        }
        assert!(skeleton_slots.iter().all(|slot| {
            !session.backend().campaign.simulation().entities()[usize::from(*slot)].active
        }));
        let root = level_three_dragon_fireball_targets(&session)
            .into_iter()
            .filter(|target| target.source_slot == target.root_slot)
            .min_by_key(|target| target.source_slot)
            .expect("one qualified guardian root is active");
        let root_yaw = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == root.root_slot)
            .expect("the selected guardian root retains its source row")
            .yaw;
        let mut player_position = root.position;
        crate::move_entity(&mut player_position, root_yaw, 0, 2_048);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, player_position)
            .unwrap();
        let reserved_slots = [skeleton_slots[0], skeleton_slots[1]];
        {
            let mut economy = session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_world_objects_mut();
            economy.exhaust_new_event_capacity_for_test();
            assert!(economy.restore_new_event_slot_for_test(reserved_slots[1]));
            assert!(economy.restore_new_event_slot_for_test(reserved_slots[0]));
        }

        let mut launched = None;
        for _ in 0..=64 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            launched = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|projectile| {
                    projectile.active
                        && projectile.owner_entity_index == root.root_slot
                        && projectile.origin
                            == crate::native_world::FireballProjectileOrigin::Dragon
                })
                .copied();
            if launched.is_some() {
                break;
            }
        }
        let projectile = launched.expect("the real Dragon action-2 callback launches class 9");
        let mut collision_position = projectile.position;
        for _ in 0..4 {
            let (_, desired_pitch) = crate::combat::projectile::projectile_guidance_angles(
                projectile.position,
                collision_position,
            );
            let next_pitch = projectile.pitch.wrapping_add(crate::turn_toward(
                projectile.pitch,
                desired_pitch,
                22,
            )) & crate::ANGLE_MASK;
            collision_position = projectile.position;
            crate::move_entity(
                &mut collision_position,
                projectile.yaw,
                next_pitch,
                projectile.actual_speed,
            );
        }
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, collision_position)
            .unwrap();
        {
            let state = &mut session.backend_mut().campaign.simulation_mut().state;
            state.target_speed = 0;
            state.actual_speed = 0;
            state.strafe_speed = 0;
            state.recoil_speed = 0;
            state.impulse_x = 0;
            state.impulse_y = 0;
            state.impulse_z = 0;
            state.skip_flight_once = true;
        }
        let before = session.backend().campaign.simulation().clone();
        let event_start = before.world_objects().events().len();
        let projectile_generation = before
            .world_objects()
            .slot_generation(projectile.source_entity_index);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let after = session.backend().campaign.simulation().clone();
        let damage = after.world_objects().events()[event_start..]
            .iter()
            .find_map(|event| match event {
                crate::native_world::EconomyEvent::DamageApplied {
                    target_entity_index,
                    attacker_entity_index,
                    damage: 500,
                    lethal: false,
                } if *target_entity_index == player => Some(*attacker_entity_index),
                _ => None,
            });
        if damage.is_none() {
            eprintln!(
                "numeric Dragon collision miss: projectile_before={projectile:?} collision_position={collision_position:?} player_before={:?} player_after={:?} projectile_after={:?} impacts={:?} events={:?} dispatch={:?}",
                before.state.position,
                after.state.position,
                after.world_objects().fireball_projectiles(),
                after.world_objects().model17_spawned_children(),
                &after.world_objects().events()[event_start..],
                after.dispatch_events(),
            );
        }
        let damage =
            damage.expect("the numeric class-10 callback reaches the real player consumer");
        assert_eq!(damage, root.root_slot);
        let impact_slot = reserved_slots[1];
        let impact_dispatches = after
            .dispatch_events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::DynamicArena {
                        source_slot,
                        kind: crate::native_world::ArenaObjectKind::Model17SpawnedChild,
                        ..
                    } if *source_slot == impact_slot
                )
            })
            .count();
        let stale_economy_sounds = after.world_objects().events()[event_start..]
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    crate::native_world::EconomyEvent::FireSphereCollisionSound {
                        source_entity_index,
                        ..
                    } if *source_entity_index == impact_slot
                )
            })
            .count();
        let impact_sounds = level_three_effect_records_after_for_test(
            before.effect_journal(),
            after.effect_journal(),
        )
        .expect("the numeric impact effects remain exhaustively page-readable")
        .iter()
        .filter(|record| {
            matches!(
                record.effect,
                crate::campaign::journal::CampaignEffect::Flight(
                    FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::FireballImpact,
                        entity_index,
                        sound_id: 3,
                        ..
                    }
                ) if entity_index == impact_slot
            )
        })
        .count();
        let projectile_current = after
            .world_objects()
            .fireball_projectiles()
            .iter()
            .any(|current| {
                current.active
                    && current.source_entity_index == projectile.source_entity_index
                    && after.world_objects().slot_generation(current.source_entity_index)
                        == projectile_generation
            });
        eprintln!(
            "transient Dragon impact trace: projectile=(slot={},generation={},target={},life={},phase={}) terminal={} impact=(slot={},generation_before={},generation_after={},dispatches={},sounds={})",
            projectile.source_entity_index,
            projectile_generation,
            projectile.target_source_entity_index,
            projectile.life,
            projectile.phase,
            !projectile_current,
            impact_slot,
            before.world_objects().slot_generation(impact_slot),
            after.world_objects().slot_generation(impact_slot),
            impact_dispatches,
            impact_sounds,
        );
        assert_eq!(impact_dispatches, 1);
        assert_eq!(
            stale_economy_sounds, 0,
            "the class-10 impact audio is a flight journal receipt, not an economy sound event"
        );
        assert_eq!(impact_sounds, 1);
        assert!(level_three_unique_transient_dragon_impact_for_test(
            1,
            !projectile_current,
            impact_dispatches,
            impact_sounds,
            1,
            0,
            before.world_objects().slot_generation(impact_slot),
            after.world_objects().slot_generation(impact_slot),
        ));
        assert_eq!(
            level_three_source_attributed_retreat_damage_for_test(&before, &after),
            Some(500),
            "the real same-step transient impact must satisfy the retreat observer"
        );
    }

    #[test]
    #[ignore = "requires MC_LEVEL3_DRAGON_PURSUIT_REPLAY from the actual current root180 frontier"]
    fn campaign_backend_public_pursuit_advances_verified_moving_dragon_frontier() {
        let path = std::env::var_os("MC_LEVEL3_DRAGON_PURSUIT_REPLAY")
            .expect("set the exact current Dragon pursuit frontier replay");
        let bytes = std::fs::read(path).unwrap();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = crate::game_runtime::GameRuntime::title(334).unwrap();
        let runtime_guard = runtime.identity().guard();
        resolver
            .load_replay(&mut runtime, runtime_guard, 334, &bytes)
            .expect("current frontier must reproduce every production receipt");
        let session = runtime.session_mut().unwrap();
        assert_eq!(session.identity().tick, 27_939);
        let before = session.backend().campaign.simulation().clone();
        let (target, _, gap) = level_three_dragon_launch_gap_for_test(&before, Some(180))
            .expect("same live root180 remains the sole requested target");
        assert_eq!(
            (
                target.source_slot,
                target.root_slot,
                target.generation,
                target.life
            ),
            (180, 180, 6, 750)
        );
        assert_eq!(
            before.state.position,
            crate::Position {
                x: 34_739,
                y: 42_239,
                z: 1_829
            }
        );
        assert_eq!(
            target.position,
            crate::Position {
                x: 27_777,
                y: 42_601,
                z: 3_942
            }
        );
        assert!(gap > 0);
        let before_hash = session.backend().campaign.state_hash();
        let candidate = level_three_public_high_speed_pursuit_command_for_test(session, Some(180));
        assert_eq!(
            session.backend().campaign.state_hash(),
            before_hash,
            "source candidate search remains observational"
        );
        let (_, command) =
            candidate.expect("verified moving root frontier admits an ordinary safe pursuit turn");
        assert!(!command.cast_left && !command.cast_right && !command.cast_selected);
        let mut predicted = session.backend().campaign.clone();
        let evidence = predicted.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        trace_level_three_public_pursuit_candidate_for_test(
            session,
            Some(180),
            &command,
            &predicted,
            &evidence,
        );
        let after = predicted.simulation();
        assert!(level_three_public_macro_state_is_unmodified(after.state));
        assert_eq!(before.shared_spells().player_entity().life, 9_120);
        assert_eq!(
            level_three_source_attributed_retreat_damage_for_test(&before, after),
            Some(500),
            "only the actual generation-qualified source damage may admit this turn"
        );
        assert_eq!(after.shared_spells().player_entity().life, 8_620);
        assert!(after.shared_spells().player_entity().life > 0);
        assert_eq!(
            after.shared_spells().local_player().enabled_spell_holders,
            before.shared_spells().local_player().enabled_spell_holders
        );
        assert!(
            !predicted
                .events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        );
        let expected_hash = predicted.state_hash();
        step_level_three_public_macro_command(session, command);
        assert_eq!(session.identity().tick, 27_940);
        assert_eq!(session.backend().campaign.state_hash(), expected_hash);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .slot_generation(180),
            6
        );
    }

    #[test]
    #[ignore = "requires MC_LEVEL3_DRAGON_RETREAT_REPLAY from the actual terminal-root frontier"]
    fn campaign_backend_public_retreat_consumes_verified_terminal_dragon_mailbox() {
        let path = std::env::var_os("MC_LEVEL3_DRAGON_RETREAT_REPLAY")
            .expect("set the actual Dragon retreat frontier replay");
        let bytes = std::fs::read(path).unwrap();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = crate::game_runtime::GameRuntime::title(333).unwrap();
        let runtime_guard = runtime.identity().guard();
        resolver
            .load_replay(&mut runtime, runtime_guard, 333, &bytes)
            .unwrap();
        let session = runtime.session_mut().unwrap();
        assert_eq!(session.identity().tick, 17_755);
        let before = session.backend().campaign.simulation().clone();
        assert_eq!(level_three_player_raw_mailbox_for_test(&before), (500, 93));
        let imported_slot = &before.entities()[93];
        assert!(!imported_slot.active);
        assert_eq!((imported_slot.class, imported_slot.model), (0, 9));
        // Authored NewEvent state owns this reused slot. The original imported
        // record is still present, but cannot qualify its current producer.
        let mut diagnostic = session.backend().campaign.clone();
        diagnostic.step_with_tuning(
            campaign_player_command(&GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                ..GameCommand::default()
            }),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let diagnostic_after = diagnostic.simulation();
        eprintln!(
            "terminal Dragon mailbox boundary: generation={}->{} before_typed={:?} after_typed={:?} before_raw={:?} after_raw={:?} root_sidecar={} mailbox={:?}->{:?} attributed={:?}",
            before.world_objects().slot_generation(93),
            diagnostic_after.world_objects().slot_generation(93),
            before
                .world_objects()
                .authored_class5()
                .iter()
                .find(|root| root.source_entity_index == 93),
            diagnostic_after
                .world_objects()
                .authored_class5()
                .iter()
                .find(|root| root.source_entity_index == 93),
            before.entities().get(93),
            diagnostic_after.entities().get(93),
            before
                .world_objects()
                .authored_dragons()
                .iter()
                .any(|root| root.source_entity_index == 93),
            level_three_player_raw_mailbox_for_test(&before),
            level_three_player_raw_mailbox_for_test(diagnostic_after),
            level_three_source_attributed_retreat_damage_for_test(&before, diagnostic_after),
        );
        let (_, command) = level_three_public_high_speed_retreat_command_for_test(session, None)
            .expect("the real queued terminal-root damage must not strand public retreat");
        let mut predicted = session.backend().campaign.clone();
        predicted.step_with_tuning(
            campaign_player_command(&command),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let after = predicted.simulation();
        assert!(level_three_terminal_authored_dragon_mailbox_for_test(
            &before, after, 93
        ));
        assert!(!level_three_terminal_authored_dragon_mailbox_for_test(
            &before, after, 180
        ));
        assert_eq!(
            level_three_source_attributed_retreat_damage_for_test(&before, after),
            Some(500)
        );
        assert_eq!(after.shared_spells().player_entity().life, 8_305);
        assert_eq!(
            after.shared_spells().local_player().enabled_spell_holders,
            before.shared_spells().local_player().enabled_spell_holders
        );
        let expected_hash = predicted.state_hash();
        step_level_three_public_macro_command(session, command);
        assert_eq!(session.backend().campaign.state_hash(), expected_hash);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .life,
            8_305
        );
    }

    #[test]
    fn campaign_backend_signed_flight_controller_brakes_without_crossing_into_reverse() {
        let mut state = crate::FlightState::default();
        state.yaw = 0;
        state.target_speed = -80;
        state.actual_speed = -80;
        let braking_reverse = level_three_source_safe_flight_command(state, 512, false);
        assert_eq!(
            braking_reverse.longitudinal,
            LongitudinalControl::Accelerate
        );
        assert_eq!(braking_reverse.roll_axis, 0);

        state.target_speed = 0;
        state.actual_speed = -16;
        let settling_reverse = level_three_source_safe_flight_command(state, 512, false);
        assert_eq!(settling_reverse.longitudinal, LongitudinalControl::Coast);
        assert_eq!(settling_reverse.roll_axis, 0);

        state.actual_speed = 0;
        let turning_at_rest = level_three_source_safe_flight_command(state, 512, false);
        assert_eq!(turning_at_rest.longitudinal, LongitudinalControl::Coast);
        assert_eq!(turning_at_rest.roll_axis, 24);

        state.yaw = 500;
        let forward_only_when_aligned = level_three_source_safe_flight_command(state, 512, false);
        assert_eq!(
            forward_only_when_aligned.longitudinal,
            LongitudinalControl::Accelerate
        );
        assert_eq!(forward_only_when_aligned.roll_axis, 12);

        state.target_speed = 80;
        state.actual_speed = 80;
        let braking_forward = level_three_source_safe_flight_command(state, 0, true);
        assert_eq!(
            braking_forward.longitudinal,
            LongitudinalControl::Decelerate
        );
        assert_eq!(braking_forward.roll_axis, 0);
    }

    #[test]
    fn campaign_backend_signed_retreat_outruns_a_moving_dragon_with_source_bound() {
        #[derive(Clone, Copy)]
        struct OpenWorld;

        impl crate::FlightWorld for OpenWorld {
            fn ground_height(&self, _position: crate::Position) -> i16 {
                0
            }

            fn ceiling_height(&self, _position: crate::Position) -> Option<i16> {
                None
            }

            fn material_mask(&self, _position: crate::Position) -> u32 {
                0
            }

            fn angle_flags(&self, _tile: crate::Tile) -> u8 {
                0
            }
        }

        fn separation(player: crate::Position, dragon: crate::Position) -> u32 {
            let dx = i32::from(dragon.x.wrapping_sub(player.x).cast_signed());
            let dy = i32::from(dragon.y.wrapping_sub(player.y).cast_signed());
            crate::legacy_sqrt(
                dx.wrapping_mul(dx)
                    .wrapping_add(dy.wrapping_mul(dy))
                    .cast_unsigned(),
            )
        }

        fn first_clear_turn(bound: usize) -> Option<usize> {
            let mut player = crate::FlightState::default();
            player.position = crate::Position {
                x: 32_768,
                y: 32_768,
                z: 1_280,
            };
            player.yaw = 0;
            player.pitch_accumulator = -254;
            player.display_pitch = (-254_i16) & crate::ANGLE_MASK;
            player.roll_accumulator = -254;
            player.target_speed = -crate::SPEED_LIMIT;
            player.actual_speed = -crate::SPEED_LIMIT;
            let mut dragon = crate::Position {
                x: player.position.x,
                y: player.position.y.wrapping_sub(883),
                z: 0,
            };
            let retreat_heading =
                i16::try_from(crate::heading_for_positions(dragon, player.position)).unwrap();

            for turn in 0..=bound {
                if separation(player.position, dragon)
                    > crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE
                {
                    return Some(turn);
                }
                let dragon_heading =
                    i16::try_from(crate::heading_for_positions(dragon, player.position)).unwrap();
                crate::move_entity(&mut dragon, dragon_heading, 0, 30);
                let command =
                    level_three_source_safe_flight_command(player, retreat_heading, false);
                let latched = crate::latch_command(&mut player, campaign_player_command(&command));
                crate::step_entity_pass(
                    &mut player,
                    latched,
                    crate::FlightProfile::OUTDOOR,
                    &OpenWorld,
                );
            }
            None
        }

        let initial_separation = 883;
        let old_bound = usize::from(crate::spells::fireball::FIREBALL_LIFETIME_TICKS as u16)
            + usize::try_from(DRAGON_FIREBALL_TRAVEL_RANGE / (80 - 30)).unwrap()
            + 64;
        assert_eq!(first_clear_turn(old_bound), None);

        let source_bound = level_three_dragon_retreat_bound(initial_separation);
        let clear_turn = first_clear_turn(source_bound)
            .expect("source-derived closure bound outruns the moving Dragon");
        assert!(clear_turn > old_bound);
        assert!(clear_turn <= source_bound - (22 + 10 + 1));
    }

    #[test]
    fn campaign_backend_level_three_recovery_route_avoids_guardian_acquisition_disks() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            66,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let guardian_spawns = level_three_guardian_spawn_positions_for_test(&session);
        let castle = valid_level_three_castle_sites_for_test(&session)
            .into_iter()
            .filter(|site| {
                level_three_castle_healing_footprint_outside_dragon_range_for_test(
                    *site,
                    &guardian_spawns,
                )
            })
            .min_by_key(|site| {
                let dx = i32::from(site.x.wrapping_sub(27_648).cast_signed());
                let dy = i32::from(site.y.wrapping_sub(53_760).cast_signed());
                dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy))
            })
            .expect("qualified Level 3 retains a production-admitted safe Castle footprint");
        assert!(
            level_three_castle_healing_footprint_outside_dragon_range_for_test(
                castle,
                &guardian_spawns,
            )
        );

        // Put a trace-shaped recovery endpoint just outside the first root on
        // the side opposite the Castle.  Both endpoints are safe, but their
        // old direct chord necessarily crosses the acquisition disk.
        let first_root = guardian_spawns[0];
        let away = i16::try_from(crate::heading_for_positions(castle, first_root)).unwrap();
        let mut origin = first_root;
        crate::move_entity(
            &mut origin,
            away,
            0,
            i16::try_from(crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE + 768).unwrap(),
        );
        origin.z = session
            .backend()
            .campaign
            .simulation()
            .canonical_terrain()
            .ground_height(origin)
            .wrapping_add(256);
        assert!(level_three_position_outside_dragon_range_for_test(
            origin,
            &guardian_spawns
        ));

        let direct_heading = i16::try_from(crate::heading_for_positions(origin, castle)).unwrap();
        let mut direct = origin;
        let mut direct_enters_guardian_range = false;
        for _ in 0..128 {
            crate::move_entity(&mut direct, direct_heading, 0, 256);
            if !level_three_position_outside_dragon_range_for_test(direct, &guardian_spawns) {
                direct_enters_guardian_range = true;
                break;
            }
        }
        assert!(
            direct_enters_guardian_range,
            "the old straight recovery chord must reproduce the guardian re-entry"
        );

        let route_clearance = crate::combat::projectile::PROJECTILE_ACQUISITION_RANGE + 512;
        let (waypoints, _, _) = level_three_source_route_to_sites_for_test(
            &session,
            origin,
            vec![castle],
            &guardian_spawns,
            route_clearance,
        )
        .expect("the production movement resolver retains a guardian-safe recovery route");
        let threatened_waypoint = waypoints
            .iter()
            .min_by_key(|waypoint| {
                let dx = i32::from(waypoint.x.wrapping_sub(guardian_spawns[0].x).cast_signed());
                let dy = i32::from(waypoint.y.wrapping_sub(guardian_spawns[0].y).cast_signed());
                dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy))
            })
            .copied()
            .unwrap();
        let mut moved_roots = guardian_spawns.clone();
        for _ in 0..level_three_dragon_retreat_bound(0) {
            if !level_three_position_outside_dragon_clearance_for_test(
                threatened_waypoint,
                &moved_roots,
                route_clearance,
            ) {
                break;
            }
            let heading = i16::try_from(crate::heading_for_positions(
                moved_roots[0],
                threatened_waypoint,
            ))
            .unwrap();
            crate::move_entity(&mut moved_roots[0], heading, 0, 30);
        }
        assert!(
            !level_three_position_outside_dragon_clearance_for_test(
                threatened_waypoint,
                &moved_roots,
                route_clearance,
            ),
            "a source-speed moving root must invalidate the stale recovery route"
        );
        let (replanned, _, _) = level_three_source_route_to_sites_for_test(
            &session,
            origin,
            vec![castle],
            &moved_roots,
            route_clearance,
        )
        .expect("current root positions retain a replanned recovery route");
        assert!(replanned.iter().all(|waypoint| {
            level_three_position_outside_dragon_clearance_for_test(
                *waypoint,
                &moved_roots,
                route_clearance,
            )
        }));
        let mut cursor = origin;
        for waypoint in waypoints {
            let heading = i16::try_from(crate::heading_for_positions(cursor, waypoint)).unwrap();
            while {
                let dx = i32::from(waypoint.x.wrapping_sub(cursor.x).cast_signed());
                let dy = i32::from(waypoint.y.wrapping_sub(cursor.y).cast_signed());
                crate::legacy_sqrt(
                    dx.wrapping_mul(dx)
                        .wrapping_add(dy.wrapping_mul(dy))
                        .cast_unsigned(),
                ) > 256
            } {
                crate::move_entity(&mut cursor, heading, 0, 256);
                assert!(
                    level_three_position_outside_dragon_range_for_test(cursor, &guardian_spawns,),
                    "every selected recovery segment must remain outside guardian acquisition"
                );
            }
            cursor = waypoint;
        }
        assert_eq!((cursor.x, cursor.y), (castle.x, castle.y));
    }

    #[test]
    fn campaign_backend_level_three_source_route_preserves_wrapping_map_edges() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            66,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let terrain = compatibility.canonical_terrain();
        let (origin, destination) = (0_u16..256)
            .find_map(|tile_y| {
                let mut origin = crate::Position {
                    x: 65_408,
                    y: (tile_y << 8).wrapping_add(128),
                    z: 0,
                };
                origin.z = crate::FlightWorld::ground_height(terrain, origin).wrapping_add(1_024);
                let mut proposed = origin;
                crate::move_entity(&mut proposed, 512, 0, 256);
                let mut probe = compatibility.state;
                probe.position = origin;
                let committed = match crate::resolve_legacy_movement(
                    &mut probe,
                    origin,
                    proposed,
                    compatibility.profile(),
                    terrain,
                ) {
                    crate::MovementResolution::Accept(position)
                    | crate::MovementResolution::Redirect(position) => position,
                    _ => return None,
                };
                (committed.x.to_be_bytes()[0] == 0).then_some((origin, committed))
            })
            .expect("real Level 3 source movement admits a wrapping map edge");
        let (waypoints, edges, _) = level_three_source_route_to_sites_for_test(
            &session,
            origin,
            vec![destination],
            &[],
            512,
        )
        .expect("the route planner must retain a source-admitted wrapping edge");
        assert_eq!(edges, 1);
        assert_eq!(waypoints, vec![destination]);
        assert!(
            level_three_source_route_to_sites_for_test(
                &session,
                origin,
                vec![destination],
                &[destination],
                512,
            )
            .is_none(),
            "wrapping admission must still reject the guardian clearance disk"
        );
    }

    #[test]
    fn campaign_backend_public_castle_build_and_heal_reach_connected_site_after_skeletons() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            66,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .install_semantic_spell_carry_for_test(
                vec![SpellKind::Fireball, SpellKind::Castle],
                Some(SpellKind::Fireball),
            )
            .unwrap();
        let castle_holder = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[2];
        assert_ne!(castle_holder, 0);

        drive_real_level_three_skeleton_horde_to_guardian_dragons_for_test(&mut session);
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .castle()
                .is_none()
        );
        let castle = build_real_level_three_carried_castle_for_test(&mut session);
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(compatibility.world_objects().player_castle_entity_index(), castle);
        assert_eq!(
            compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders[2],
            castle_holder
        );
        let max_life = compatibility.shared_spells().player_entity().max_life;
        // The completed Skeleton objective owns group-1 construction.
        // Advance its ordinary source pass so this route remains replayable.
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(level_three_dragon_fireball_targets(&session).len(), 34);
        let mut saw_damage = false;
        for _ in 0..4 {
            if matches!(
                fire_real_player_fireball_at_level_three_dragon_for_test(
                    &mut session,
                    None,
                    &mut BTreeSet::new(),
                    false,
                ),
                DragonFireballCastOutcome::Damage(_)
            ) {
                saw_damage = true;
                break;
            }
        }
        assert!(
            saw_damage,
            "a public Dragon exchange must exercise Castle healing"
        );
        let fireball_holder = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[0];
        let mut chronology = Vec::new();
        recover_at_real_level_three_castle_for_test(
            &mut session,
            fireball_holder,
            &mut chronology,
            0,
        );
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.shared_spells().player_entity();
        assert_eq!(player.life, max_life);
        assert_eq!(
            compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders[2],
            castle_holder
        );
    }

    #[test]
    #[ignore = "requires MC_LEVEL3_CASTLE_RECOVERY_REPLAY from the public Castle route"]
    fn campaign_backend_public_castle_heals_from_verified_recovery_checkpoint() {
        let path = std::env::var_os("MC_LEVEL3_CASTLE_RECOVERY_REPLAY")
            .expect("set the verified Castle recovery replay path");
        let bytes = std::fs::read(path).unwrap();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = crate::game_runtime::GameRuntime::title(66).unwrap();
        let guard = runtime.identity().guard();
        resolver
            .load_replay(&mut runtime, guard, 66, &bytes)
            .unwrap();
        let session = runtime.session_mut().unwrap();
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.shared_spells().player_entity();
        assert!(player.life >= 0 && player.life < player.max_life);
        let max_life = player.max_life;
        let fireball_holder = compatibility
            .shared_spells()
            .local_player()
            .enabled_spell_holders[0];
        assert_ne!(fireball_holder, 0);
        assert!(
            compatibility
                .world_objects()
                .castle()
                .is_some_and(|castle| castle.active)
        );
        recover_at_real_level_three_castle_for_test(session, fireball_holder, &mut Vec::new(), 0);
        assert_eq!(session.snapshot().value.player_vitals.life, max_life);
    }
