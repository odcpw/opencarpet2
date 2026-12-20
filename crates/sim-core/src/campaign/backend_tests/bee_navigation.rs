

    fn public_bee_pending_attacker_is_qualified_for_test(
        before: &crate::native_world::BeeCreatureRuntime,
        after: &crate::native_world::BeeCreatureRuntime,
        generation_before: u32,
        generation_after: u32,
        player: u16,
        attacker: u16,
    ) -> bool {
        // sub_1C310/sub_1CE80 queues the current authored Bee's subspell200.
        // Its typed carrier is authoritative; the imported numeric row can
        // already be inactive. Neither a recycled slot nor a dead carrier
        // establishes ownership of a pending player mailbox.
        bee_is_public_target_for_test(before)
            && bee_is_public_target_for_test(after)
            && before.authored_index().is_some()
            && before.origin == after.origin
            && before.source_entity_index == attacker
            && before.entity_id == attacker
            && after.source_entity_index == attacker
            && after.entity_id == attacker
            && generation_before == generation_after
            && before.action == 18
            && before.target_entity_index == Some(player)
            && before.subspell_index == 200
            && after.subspell_index == 200
            && attacker != player
    }

    fn public_bee_retained_receipt_occurrence_is_qualified_for_test(
        before: &crate::native_world::BeeCreatureRuntime,
        after: &crate::native_world::BeeCreatureRuntime,
        generation_before: u32,
        generation_after: u32,
        player: u16,
        attacker: u16,
        target_at_damage: Option<u16>,
    ) -> bool {
        // This attests the prior DamageApplied receipt's retained occurrence,
        // not a new contact. Its scalar payload survives the producer's real
        // death callback. Reclaim/reuse or a different authored origin cannot
        // borrow this attestation; the current publisher is checked separately.
        let retained = |row: &crate::native_world::BeeCreatureRuntime| {
            row.active
                && row.authored_index().is_some()
                && row.source_class == 5
                && row.model == 2
                && row.source_entity_index == attacker
                && row.entity_id == attacker
                && (row.target_entity_index == Some(player) || target_at_damage == Some(player))
                && row.subspell_index == 200
                && ((row.life >= 0 && matches!(row.action, 16..=19 | 23))
                    || (row.life < 0 && matches!(row.action, 20 | 21)))
        };
        attacker != player
            && generation_before == generation_after
            && before.origin == after.origin
            && retained(before)
            && retained(after)
    }

    #[test]
    #[ignore = "requires MC_LEVEL2_BEE_CONTACT_REPLAY from the actual tick4745 failure"]
    fn campaign_backend_public_bee_consumes_verified_lower_slot_contact_same_pass() {
        let bytes = std::fs::read(
            std::env::var_os("MC_LEVEL2_BEE_CONTACT_REPLAY")
                .expect("set the actual Level2 contact frontier replay"),
        )
        .unwrap();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = crate::game_runtime::GameRuntime::title(346).unwrap();
        let runtime_guard = runtime.identity().guard();
        resolver
            .load_replay(&mut runtime, runtime_guard, 346, &bytes)
            .unwrap();
        let session = runtime.session_mut().unwrap();
        assert_eq!(session.identity().tick, 4_745);
        let before = session.backend().campaign.simulation();
        assert_eq!(before.state.entity_index, 111);
        assert_eq!(level_three_player_raw_mailbox_for_test(before), (0, 0));
        let source = before
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|row| row.authored_index() == Some(229))
            .unwrap();
        assert_eq!((source.source_entity_index, source.action), (29, 18));
        assert_eq!(before.world_objects().slot_generation(29), 11);
        let life_before = before.shared_spells().player_entity().life;
        let event_start = before.world_objects().events().len();
        step_public_bee_command_for_test(session, GameCommand::default(), &mut BTreeSet::new());
        let after = session.backend().campaign.simulation();
        assert_eq!(after.world_objects().slot_generation(29), 11);
        assert_eq!(
            after.shared_spells().player_entity().life,
            life_before - 200
        );
        assert_eq!(level_three_player_raw_mailbox_for_test(after), (200, 0));
        assert!(
            after.world_objects().events()[event_start..]
                .iter()
                .any(|event| matches!(
                    event,
                    crate::native_world::EconomyEvent::DamageApplied {
                        target_entity_index: 111,
                        attacker_entity_index: 29,
                        damage: 200,
                        lethal: false,
                    }
                ))
        );
    }

    #[test]
    #[ignore = "requires MC_LEVEL2_BEE_PURSUIT_REPLAY from the actual tick10622 frontier"]
    fn campaign_backend_public_bee_far_pursuit_closes_verified_wrapped_frontier() {
        let bytes =
            std::fs::read(std::env::var_os("MC_LEVEL2_BEE_PURSUIT_REPLAY").unwrap()).unwrap();
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = crate::game_runtime::GameRuntime::title(347).unwrap();
        let runtime_guard = runtime.identity().guard();
        resolver
            .load_replay(&mut runtime, runtime_guard, 347, &bytes)
            .unwrap();
        let session = runtime.session_mut().unwrap();
        assert_eq!(session.identity().tick, 10_622);
        let compatibility = session.backend().campaign.simulation();
        let bee = *compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(236))
            .unwrap();
        assert_eq!(bee.source_entity_index, 152);
        let generation = compatibility.world_objects().slot_generation(152);
        let initial = crate::distance_3d_wrapped(compatibility.state.position, bee.position);
        let mut nearest = initial;
        for _ in 0..64 {
            let compatibility = session.backend().campaign.simulation();
            let bee = *compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.source_entity_index == 152)
                .unwrap();
            assert_eq!(compatibility.world_objects().slot_generation(152), generation);
            assert_eq!(bee.life, 3_000);
            nearest = nearest.min(crate::distance_3d_wrapped(
                compatibility.state.position,
                bee.position,
            ));
            let mut next = bee.position;
            crate::move_entity(&mut next, bee.yaw, 0, bee.actual_speed);
            let lead = public_bee_range_intercept_for_test(
                compatibility.state.position,
                bee.position,
                (
                    next.x.wrapping_sub(bee.position.x).cast_signed(),
                    next.y.wrapping_sub(bee.position.y).cast_signed(),
                ),
                session
                    .backend()
                    .flight_binding
                    .tuning()
                    .max_forward_speed
                    .unsigned_abs()
                    .into(),
                public_bee_cast_capture_radius_for_test(
                    compatibility.state,
                    &bee,
                    session.backend().flight_binding.tuning(),
                ),
                bee.action_window,
            );
            let command =
                public_bee_navigation_with_pursuit_goal_for_test(session, lead, false, true);
            step_public_bee_command_for_test(session, command, &mut BTreeSet::new());
        }
        assert!(
            nearest < initial,
            "actual public source flight closes wrapped Bee range: initial={initial} nearest={nearest}"
        );
    }

    fn public_bee_same_pass_contact_is_due_for_test(
        before: &crate::native_world::BeeCreatureRuntime,
        after: &crate::native_world::BeeCreatureRuntime,
        player_position: crate::Position,
    ) -> bool {
        // Exact sub_1C310 cadence and signed-16 post-Bee/pre-player distance.
        // Occurrence, target and source200 qualification is checked by caller.
        let dx = i64::from(
            player_position
                .x
                .wrapping_sub(after.position.x)
                .cast_signed(),
        );
        let dy = i64::from(
            player_position
                .y
                .wrapping_sub(after.position.y)
                .cast_signed(),
        );
        let dz = i64::from(player_position.z.wrapping_sub(after.position.z));
        before.action_window > 0
            && u8::try_from(before.action_window)
                .is_ok_and(|window| before.source_byte_3e % window == 0)
            && after.action == 18
            && dx * dx + dy * dy + dz * dz < 1_024 * 1_024
    }

    pub(super) fn public_bee_current_dragon_occurrence_is_qualified_for_test(
        before: &crate::native_world::ImportedCreature,
        after: &crate::native_world::ImportedCreature,
        generation_before: u32,
        generation_after: u32,
        attacker: u16,
    ) -> bool {
        let live = |root: &crate::native_world::ImportedCreature| {
            root.source_entity_index == attacker
                && matches!(root.authored_index, 141 | 142)
                && root.model == 0
                && root.active
                && root.drawing_enabled
                && root.life >= 0
        };
        generation_before == generation_after
            && before.authored_index == after.authored_index
            && live(before)
            && live(after)
    }

    fn public_bee_prior_retained_payload_is_qualified_for_test(
        before: &crate::native_world::Mc2Simulation,
        after: &crate::native_world::Mc2Simulation,
        player: u16,
        retained: i32,
    ) -> bool {
        use crate::native_world::EconomyEvent;
        let Some((attacker, damage, lethal)) = before.world_objects().events().iter().rev().find_map(|event| match event {
            EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage, lethal }
                if *target_entity_index == player => Some((*attacker_entity_index, *damage, *lethal)),
            _ => None,
        }) else { return false };
        if lethal || damage != retained || retained <= 0 || retained % 200 != 0 { return false; }
        let Some(prior) = before.world_objects().bee_creatures().iter().find(|bee| bee.source_entity_index == attacker) else { return false };
        let Some(current) = after.world_objects().bee_creatures().iter().find(|bee| bee.source_entity_index == attacker) else { return false };
        let target_at_damage = before.session.state.scratch.last_applied_bee_contact
            .filter(|hit| {
                hit.damage == damage && hit.bee.source_slot == attacker
                    && hit.bee.generation == before.world_objects().slot_generation(attacker)
                    && hit.player.source_slot == player
                    && hit.player.generation == before.world_objects().slot_generation(player)
            })
            .map(|hit| hit.player.source_slot);
        public_bee_retained_receipt_occurrence_is_qualified_for_test(
            prior, current, before.world_objects().slot_generation(attacker),
            after.world_objects().slot_generation(attacker), player, attacker, target_at_damage,
        )
    }

    fn public_bee_aggregate_payload_matches_source_for_test(
        pending: i32,
        pulse: i32,
        prior_applied: i32,
    ) -> bool {
        pulse == 200
            && prior_applied > 0
            && prior_applied % pulse == 0
            && prior_applied.checked_add(pulse) == Some(pending)
    }

    #[test]
    fn campaign_backend_public_bee_retained_receipt_survives_terminal_carrier_without_reuse() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(3)
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.state.entity_index;
        let mut prior = compatibility.world_objects().bee_creatures()[0];
        let slot = prior.source_entity_index;
        let generation = compatibility.world_objects().slot_generation(slot);
        // Evidence packets only; the real six-Bee component owns actual
        // production/consumption and death. No live gameplay state is written.
        prior.action = 18;
        prior.target_entity_index = Some(player);
        let mut terminal = prior;
        terminal.action = 21;
        terminal.life = -250;
        let qualified = |before, after, after_generation| {
            public_bee_retained_receipt_occurrence_is_qualified_for_test(
                before,
                after,
                generation,
                after_generation,
                player,
                slot,
                None,
            )
        };
        assert!(qualified(&prior, &terminal, generation));
        assert!(qualified(&terminal, &terminal, generation));
        let mut retargeted = prior;
        retargeted.target_entity_index = Some(player.wrapping_add(1));
        assert!(!qualified(&retargeted, &retargeted, generation));
        assert!(public_bee_retained_receipt_occurrence_is_qualified_for_test(
            &retargeted, &retargeted, generation, generation, player, slot, Some(player),
        ));
        assert!(!public_bee_retained_receipt_occurrence_is_qualified_for_test(
            &retargeted, &retargeted, generation, generation.wrapping_add(1), player, slot, Some(player),
        ));
        assert!(
            !public_bee_pending_attacker_is_qualified_for_test(
                &terminal, &terminal, generation, generation, player, slot
            ),
            "a terminal historical receipt never authorizes a current contact publisher"
        );
        assert!(!qualified(&terminal, &terminal, generation.wrapping_add(1)));
        let mut unrelated = terminal;
        unrelated.model = 9;
        assert!(!qualified(&terminal, &unrelated, generation));
        let mut reused = terminal;
        reused.origin = crate::native_world::BeeCreatureOrigin::AuthoredRecord {
            authored_index: 155,
        };
        assert!(!qualified(&terminal, &reused, generation));
        assert!(public_bee_aggregate_payload_matches_source_for_test(
            1800, 200, 1600
        ));
        assert!(!public_bee_aggregate_payload_matches_source_for_test(
            1800, 200, 1400
        ));
    }

    #[test]
    fn campaign_backend_public_bee_pending_attacker_requires_current_living_player_target() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(3)
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.shared_spells().player_entity().index;
        let mut source = *compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(153))
            .unwrap();
        let attacker = source.source_entity_index;
        let generation = compatibility.world_objects().slot_generation(attacker);
        // These are copied evidence packets only. The owning public-flight
        // exchange below proves actual mailbox production and consumption.
        source.action = 18;
        source.target_entity_index = Some(player);
        assert_eq!(source.subspell_index, 200);
        let qualified = |current: &crate::native_world::BeeCreatureRuntime, current_generation| {
            public_bee_pending_attacker_is_qualified_for_test(
                &source,
                current,
                generation,
                current_generation,
                player,
                attacker,
            )
        };
        assert!(qualified(&source, generation));
        let mut contact = source;
        contact.action_window = 30;
        contact.source_byte_3e = 0;
        contact.position = crate::Position {
            x: 41_566,
            y: 32_980,
            z: 453,
        };
        let player_position = crate::Position {
            x: 42_238,
            y: 33_588,
            z: 413,
        };
        assert!(public_bee_same_pass_contact_is_due_for_test(
            &contact,
            &contact,
            player_position
        ));
        let mut off_cadence = contact;
        off_cadence.source_byte_3e = 1;
        assert!(!public_bee_same_pass_contact_is_due_for_test(
            &off_cadence,
            &contact,
            player_position
        ));
        let mut outside = contact;
        outside.position.x = player_position.x.wrapping_add(1_024);
        outside.position.y = player_position.y;
        outside.position.z = player_position.z;
        assert!(!public_bee_same_pass_contact_is_due_for_test(
            &contact,
            &outside,
            player_position
        ));
        assert!(!qualified(&source, generation.wrapping_add(1)));
        let mut invalid = source;
        invalid.life = -1;
        assert!(!qualified(&invalid, generation));
        invalid = source;
        invalid.action = 20;
        assert!(!qualified(&invalid, generation));
        invalid = source;
        invalid.drawing_enabled = false;
        assert!(!qualified(&invalid, generation));
        invalid = source;
        invalid.entity_id = player;
        assert!(!qualified(&invalid, generation));
        let mut unrelated = source;
        unrelated.target_entity_index = Some(player.wrapping_add(1));
        assert!(!public_bee_pending_attacker_is_qualified_for_test(
            &unrelated, &source, generation, generation, player, attacker,
        ));
        unrelated = source;
        unrelated.subspell_index = 500;
        assert!(!public_bee_pending_attacker_is_qualified_for_test(
            &unrelated, &source, generation, generation, player, attacker,
        ));
        unrelated = source;
        unrelated.life = -1;
        assert!(!public_bee_pending_attacker_is_qualified_for_test(
            &unrelated, &source, generation, generation, player, attacker,
        ));
    }

    fn public_bee_flight_state_is_unmodified_for_test(mut state: crate::FlightState) -> bool {
        // Lateral input is ordinary source flight, not a spell modifier. The
        // full source callback and independent replay/hash check own its motion.
        // Keep the macro's impulse/recoil/Speed/tether/recovery exclusions while
        // admitting the source-clamped strafe channel used by this public pilot.
        if !(crate::SOURCE_STRAFE_MINIMUM..=crate::SOURCE_STRAFE_MAXIMUM)
            .contains(&state.strafe_speed)
        {
            return false;
        }
        state.strafe_speed = 0;
        level_three_public_macro_state_is_unmodified(state)
    }

    pub(super) fn step_public_bee_command_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        command: GameCommand,
        terminal_rows: &mut BTreeSet<u16>,
    ) {
        let _ = step_public_bee_command_with_shot_trace_for_test(session, command, terminal_rows, None);
    }

    pub(super) fn public_bee_source_roll_for_test(state: crate::FlightState, desired: i16) -> i8 {
        let turn = i32::from(crate::turn_toward(state.yaw, desired, 24));
        // derive_input_delta = (2*axis - accumulator)/4, followed by
        // yaw += updated_accumulator/8. Invert that source feedback instead
        // of treating a heading error as an already-decoded roll input.
        ((32 * turn - 3 * i32::from(state.roll_accumulator)) / 2).clamp(-127, 127) as i8
    }

    #[test]
    fn campaign_backend_final_bee_roll_inverts_source_accumulator_and_wraps() {
        let state = crate::FlightState {
            yaw: 2_040,
            ..crate::FlightState::default()
        };
        let axis = public_bee_source_roll_for_test(state, 8);
        assert_eq!(axis, 127);
        let accumulated = state
            .roll_accumulator
            .wrapping_add(crate::derive_input_delta(axis, state.roll_accumulator));
        assert_eq!((state.yaw + accumulated / 8) & 0x07ff, 2_047);
        for accumulated in [-80, 80] {
            let aligned = crate::FlightState {
                yaw: 8,
                roll_accumulator: accumulated,
                ..state
            };
            let axis = public_bee_source_roll_for_test(aligned, 8);
            assert_eq!(
                accumulated + crate::derive_input_delta(axis, accumulated),
                0
            );
        }
    }

    fn bee_is_public_target_for_test(bee: &crate::native_world::BeeCreatureRuntime) -> bool {
        bee.active
            && bee.drawing_enabled
            && bee.life >= 0
            && bee.source_class == 5
            && bee.model == 2
            // The qualified L2 swarm also reaches the source's living
            // StageVar action23. Its damage mailbox is consumed before the
            // action switch, just like actions16..19; death20/21 remain out.
            && matches!(bee.action, 16..=19 | 23)
    }

    fn public_bee_navigation_command_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        target: crate::Position,
        stop: bool,
    ) -> GameCommand {
        public_bee_navigation_with_pursuit_goal_for_test(session, target, stop, false)
    }

    pub(crate) fn verify_public_combat_previews_preserve_live_state_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> GameCommand {
        // Reproduce the former bug in a detached complete campaign. The old
        // flight probe borrowed that campaign's own terrain through `&self`,
        // so even without an accepted GameCommand its hashed source scratch
        // changed. Never perform this demonstration on the live runtime.
        let old = session.backend().campaign.clone();
        let old_hash = old.state_hash();
        let mut motion = old.simulation().state;
        let mut context = crate::FlightContext::default();
        let probe = GameCommand { longitudinal: LongitudinalControl::Accelerate, ..GameCommand::default() };
        for _ in 0..8 {
            crate::step_outer_turn_with_context_and_tuning(
                &mut motion, campaign_player_command(&probe), CAMPAIGN_SPEED_INDEX,
                old.simulation().profile(), old.simulation().canonical_terrain(),
                &mut context, session.backend().flight_binding.tuning(),
            );
            if old.state_hash() != old_hash { break; }
        }
        assert_ne!(old.state_hash(), old_hash,
            "the old live-terrain flight probe changes a campaign hash without a recorded input");

        let before_hash = session.backend().campaign.state_hash();
        let before_tick = session.identity().tick;
        let compatibility = session.backend().campaign.simulation();
        let target = compatibility.world_objects().bee_creatures().iter()
            .find(|bee| bee.authored_index() == Some(229) && bee.active)
            .expect("earned pre-plague save retains Bee 229").position;
        let command = public_bee_navigation_with_pursuit_goal_for_test(session, target, false, true);
        assert_eq!(session.backend().campaign.state_hash(), before_hash,
            "corrected Bee preview must not alter the live campaign");
        let _ = source_public_creature_pursuit_command_for_test(session, target);
        assert_eq!(session.backend().campaign.state_hash(), before_hash,
            "corrected rival preview must not alter the live campaign");
        assert_eq!(session.identity().tick, before_tick, "neither preview submits an input");
        command
    }

    #[test]
    fn campaign_backend_public_bee_climb_pitch_integrates_across_source_visits() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let mut target = compatibility.state.position;
        crate::move_entity(&mut target, compatibility.state.yaw, 0, 4_096);
        target.z = target.z.saturating_add(1_024);
        let command = public_bee_navigation_command_for_test(&session, target, false);
        assert_ne!(
            command.pitch_axis, 0,
            "ordinary climb must hold a pitch input beyond the first integer-height tie"
        );
        let predict = |pitch_axis| {
            let mut motion = compatibility.state;
            let mut context = crate::FlightContext::default();
            let terrain = compatibility.canonical_terrain().clone();
            for _ in 0..8 {
                let evidence = crate::step_outer_turn_with_context_and_tuning(
                    &mut motion,
                    campaign_player_command(&GameCommand {
                        pitch_axis,
                        ..command.clone()
                    }),
                    CAMPAIGN_SPEED_INDEX,
                    compatibility.profile(),
                    &terrain,
                    &mut context,
                    session.backend().flight_binding.tuning(),
                );
                assert!(evidence.iter().all(|step| !matches!(
                    step.movement_resolution,
                    "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                )));
            }
            motion.position.z
        };
        assert!(
            predict(command.pitch_axis) > predict(0),
            "the selected actual source trajectory gains height over neutral pitch"
        );
    }

    fn public_bee_cast_capture_radius_for_test(
        state: crate::FlightState,
        bee: &crate::native_world::BeeCreatureRuntime,
        tuning: crate::FlightTuning,
    ) -> u32 {
        let speed = u32::from(
            state
                .target_speed
                .unsigned_abs()
                .max(state.actual_speed.unsigned_abs()),
        );
        let brake_turns =
            speed.div_ceil(u32::from(tuning.forward_acceleration.unsigned_abs()).max(1));
        let bee_speed = u32::from(
            bee.actual_speed
                .unsigned_abs()
                .max(bee.minimum_speed.unsigned_abs())
                .max(bee.maximum_speed.unsigned_abs()),
        )
        .saturating_add(u32::from(bee.vertical_step.unsigned_abs()));
        // Both source bodies can translate throughout braking. Start inside
        // this margin and finish the chosen stop instead of switching back to
        // acceleration each time the moving Bee crosses the outer launch edge.
        3_072_u32.saturating_sub(speed.saturating_add(bee_speed).saturating_mul(brake_turns))
    }

    fn public_bee_range_intercept_for_test(
        from: crate::Position,
        target: crate::Position,
        velocity: (i16, i16),
        cruise_speed: u32,
        capture_radius: u32,
        action_window: i16,
    ) -> crate::Position {
        let mut future = target;
        // The real Bee reconsiders steering on its authored action window.
        // Predict only that horizon, and solve entry into cast range rather
        // than pursuing an unnecessary full-contact intercept far beyond it.
        for turn in 1_i32..=i32::from(action_window.max(1)) {
            future = crate::Position {
                x: target
                    .x
                    .wrapping_add_signed((i32::from(velocity.0) * turn) as i16),
                y: target
                    .y
                    .wrapping_add_signed((i32::from(velocity.1) * turn) as i16),
                z: target.z,
            };
            if crate::distance_3d_wrapped(from, future)
                <= capture_radius.saturating_add(cruise_speed.saturating_mul(turn as u32))
            {
                break;
            }
        }
        future
    }

    #[test]
    fn campaign_backend_public_bee_intercept_leads_to_cast_range_before_contact() {
        let from = crate::Position {
            x: 10_000,
            y: 10_000,
            z: 3_000,
        };
        let target = crate::Position {
            x: 10_000,
            y: 16_000,
            z: 3_000,
        };
        let lead = public_bee_range_intercept_for_test(from, target, (0, 64), 80, 2_352, 30);
        // No cast-range solution occurs inside this moving Bee's30-turn
        // steering horizon, so lead stops there instead of extrapolating375.
        assert_eq!(lead.y, 17_920);
        let lead = public_bee_range_intercept_for_test(from, target, (0, -64), 80, 2_352, 30);
        assert!(crate::distance_3d_wrapped(from, lead) < 6_000);
        assert!(crate::distance_3d_wrapped(from, lead) >= 2_352);
        assert_ne!(lead, target);
    }

    // Forecast the actual public cast and its following stationary callbacks.
    // Acquisition may select any current Bee; only a real250 consumption admits
    // a shot. A terrain impact without damage does not qualify a line of fire.
    fn public_bee_escape_command_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
    ) -> GameCommand {
        let state = compatibility.state;
        let Some(target) = compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .filter(|bee| bee_is_public_target_for_test(bee))
            .min_by_key(|bee| crate::distance_3d_wrapped(state.position, bee.position))
        else {
            return GameCommand::default();
        };
        let away = (crate::heading_for_positions(state.position, target.position) as i16)
            .wrapping_add(1_024);
        // Same ordinary source strafe/forward geometry as the public Firefly
        // escape: compensate lateral drift rather than orbiting the attacker.
        let mut forward = crate::Position { x: 0, y: 0, z: 0 };
        crate::move_entity(
            &mut forward,
            0,
            state.effective_pitch,
            state.actual_speed.max(1),
        );
        let drift = crate::legacy_atan(state.strafe_speed, forward.y.cast_signed());
        GameCommand {
            longitudinal: LongitudinalControl::Accelerate,
            lateral: LateralControl::Positive,
            roll_axis: public_bee_source_roll_for_test(state, away.wrapping_sub(drift)),
            pitch_axis: -127,
            ..GameCommand::default()
        }
    }

    fn public_bee_contact_reserve_is_exhausted_for_test(life: i32, retained: i32) -> bool {
        public_bee_contact_reserve_for_visits_for_test(life, retained, 2)
    }

    fn public_bee_contact_reserve_for_visits_for_test(
        life: i32,
        retained: i32,
        visits: usize,
    ) -> bool {
        // Reserve the growing ownerless source packets over the same24-visit
        // departure horizon used by actual shot safety. The live source
        // cadence determines distinct publication visits; simultaneous owners
        // overwrite rather than adding another consumed packet. Include
        // living steering Bees that can enter action18 during departure.
        // This is an early pilot decision, not permission to consume damage:
        // every executed callback still requires the exact nonlethal proof.
        let mut packet = retained.max(0);
        let mut reserve = 0_i32;
        for _ in 0..visits {
            packet = packet.saturating_add(200);
            reserve = reserve.saturating_add(packet);
        }
        life <= reserve
    }

    #[test]
    fn public_bee_departure_reserves_the_live_swarm_contact_horizon() {
        assert!(!public_bee_contact_reserve_for_visits_for_test(
            9_800, 200, 6
        ));
        assert!(public_bee_contact_reserve_for_visits_for_test(
            6_400, 1_200, 6
        ));
        assert!(public_bee_contact_reserve_for_visits_for_test(
            1_610, 2_000, 6
        ));
        assert!(!public_bee_contact_reserve_for_visits_for_test(
            10_000, 0, 6
        ));
    }

    #[test]
    fn public_bee_recovery_distinguishes_retained_payload_from_contact_danger() {
        assert!(!public_bee_contact_reserve_is_exhausted_for_test(
            9_800, 200
        ));
        assert!(!public_bee_contact_reserve_is_exhausted_for_test(
            5_570, 1_200
        ));
        assert!(public_bee_contact_reserve_is_exhausted_for_test(
            3_170, 1_600
        ));
        assert!(public_bee_contact_reserve_is_exhausted_for_test(
            1_370, 1_800
        ));
        assert!(!public_bee_contact_reserve_is_exhausted_for_test(10_000, 0));
    }

    pub(super) fn recover_public_bee_at_owned_castle_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        cost: i32,
        terminal_rows: &mut BTreeSet<u16>,
    ) {
        let mut clearing_contact = true;
        for _ in 0..1_280 {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.shared_spells().player_entity();
            let overlap = compatibility
                .world_objects()
                .player_castle_shift_aabb_overlap(player);
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("owned recovery Castle");
            if overlap
                && (
                    compatibility.state.target_speed,
                    compatibility.state.actual_speed,
                ) == (0, 0)
            {
                break;
            }
            let inside_contact_clearance = compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .filter(|bee| bee_is_public_target_for_test(bee))
                .any(|bee| {
                    crate::distance_3d_wrapped(compatibility.state.position, bee.position) < 2_048
                });
            clearing_contact &= !overlap && inside_contact_clearance;
            // Do not brake/reorient toward a distant Castle while still in
            // the contact swarm. Carry the same ordinary escape motion used
            // by real projectile safety until two source contact radii clear.
            // These commands count inside the existing1280 return budget.
            let command = if clearing_contact {
                public_bee_escape_command_for_test(compatibility)
            } else {
                public_bee_navigation_command_for_test(session, castle.position, overlap)
            };
            step_public_bee_command_for_test(session, command, terminal_rows);
        }
        // Source Castle upkeep heals at the live rate after the damage cooldown.
        // A badly injured wizard can need a full health bar of ordinary visits.
        let sim = session.backend().campaign.simulation();
        let player = sim.shared_spells().player_entity();
        let life_rate = u32::try_from(sim.player_life_regen_for_test()).unwrap();
        let mana_rate = u32::try_from(player.mana_regen).unwrap();
        assert!(life_rate > 0 && mana_rate > 0);
        let life_turns = u32::try_from(player.max_life).unwrap().div_ceil(life_rate);
        let mana_turns = u32::try_from(cost).unwrap().div_ceil(mana_rate);
        let cooldown = u32::from(crate::campaign::mc2_rules::player::PLAYER_REGEN_BLOCK_TICKS);
        for _ in 0..=cooldown + life_turns.max(mana_turns) {
            let compatibility = session.backend().campaign.simulation();
            assert!(
                compatibility.world_objects().player_castle_shift_aabb_overlap(
                    compatibility.shared_spells().player_entity()
                )
            );
            if compatibility.shared_spells().player_mana() >= cost
                && compatibility.shared_spells().player_entity().life
                    >= compatibility.shared_spells().player_entity().max_life
                && level_three_player_raw_mailbox_for_test(compatibility) == (0, 0)
            {
                break;
            }
            step_public_bee_command_for_test(session, GameCommand::default(), terminal_rows);
        }
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_mana()
                >= cost
        );
        let recovered = session.backend().campaign.simulation();
        assert!(
            recovered.shared_spells().player_entity().life
                >= recovered.shared_spells().player_entity().max_life
        );
        assert_eq!(level_three_player_raw_mailbox_for_test(recovered), (0, 0));
        assert!(
            !public_bee_needs_castle_recovery_for_test(
                session.backend().campaign.simulation(),
                cost
            ),
            "real Castle recovery must clear the entire contact payload and heal before the next shot"
        );
    }

    pub(crate) fn drive_real_level_three_revealed_way_through_final_bees_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        const REVEALED_WAY_STAGE: usize = 3;
        const FINAL_BEE_STAGE: usize = 4;
        const BEE_ROWS: [u16; 6] = [149, 150, 152, 153, 154, 155];

        assert_eq!(
            &session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 2, 1, 1]
        );
        assert_eq!(
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.reach.revealed_way")
        );

        // The Castle-mana predicate is serviced post-pass. Its imported
        // model-32 gate can see selector 2 only on a following numeric pass,
        // where it constructs and visits the package's row-146 close command.
        let mut saw_group_two = false;
        for _ in 0..4 {
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            saw_group_two |= session
                .backend()
                .campaign
                .simulation()
                .dispatch_events()
                .iter()
                .any(|event| {
                    matches!(
                        event,
                        crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot: 128,
                            group: 2,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == [146]
                    )
                });
            if saw_group_two {
                break;
            }
        }
        assert!(
            saw_group_two,
            "the following source pass must construct exact terrain-strip row 146"
        );

        let target = {
            let compatibility = session.backend().campaign.simulation();
            let stage = &compatibility.runtime().stages[REVEALED_WAY_STAGE];
            crate::Position {
                x: stage.axis_x.cast_unsigned(),
                y: stage.axis_y.cast_unsigned(),
                z: compatibility.state.position.z,
            }
        };
        for _ in 0..1_280 {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                [REVEALED_WAY_STAGE]
                == 2
            {
                break;
            }
            let state = session.backend().campaign.simulation().state;
            let desired = i16::try_from(crate::heading_for_positions(state.position, target))
                .expect("source heading is 11-bit");
            let correction = crate::turn_toward(state.yaw, desired, 127);
            session
                .step(
                    guard(session),
                    GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        roll_axis: correction.clamp(-24, 24) as i8,
                        pitch_axis: -127,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility.runtime().objectives[0].stage_selectors[REVEALED_WAY_STAGE],
            2,
            "ordinary commanded flight did not reach the package point: state={:?}, target={target:?}",
            compatibility.state
        );
        assert_eq!(
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.clear.final_bees")
        );

        for _ in 0..4 {
            let bee_rows = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter_map(|bee| bee.authored_index())
                .collect::<Vec<_>>();
            if bee_rows == BEE_ROWS {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.dispatch_events().iter().any(|event| matches!(
            event,
            crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 129,
                group: 3,
                authored_indices,
                ..
            } if authored_indices.as_ref() == BEE_ROWS
        )));
        assert_eq!(
            compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .filter_map(|bee| bee.authored_index())
                .collect::<Vec<_>>(),
            BEE_ROWS
        );
        assert_eq!(
            compatibility.runtime().objectives[0].stage_selectors[FINAL_BEE_STAGE],
            1
        );

        let _ = retire_real_level_three_final_bees_with_public_commands_for_test(session);
    }

    pub(super) fn retire_real_level_three_final_bees_with_public_commands_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> Vec<BeeFireballDamageReceipt> {
        const BEE_ROWS: [u16; 6] = [149, 150, 152, 153, 154, 155];
        const FINAL_BEE_STAGE: usize = 4;
        let mut all_receipts = Vec::new();
        let mut terminal_rows = BTreeSet::new();
        let mut reclaimed_rows = BTreeSet::new();
        for authored_index in BEE_ROWS {
            for _ in 0..16 {
                let bee = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .find(|bee| bee.authored_index() == Some(authored_index))
                    .copied();
                let Some(bee) = bee else {
                    assert!(
                        terminal_rows.contains(&authored_index),
                        "absent final Bee needs observed action20"
                    );
                    reclaimed_rows.insert(authored_index);
                    break;
                };
                if bee.life < 0 {
                    assert!(
                        terminal_rows.contains(&authored_index),
                        "negative Bee needs observed action20"
                    );
                    break;
                }
                let receipts =
                    fire_public_bee_exchange_for_test(session, authored_index, &mut terminal_rows);
                assert!(
                    receipts
                        .iter()
                        .all(|receipt| receipt.life_after == receipt.life_before.wrapping_sub(250))
                );
                all_receipts.extend(receipts);
                if terminal_rows.contains(&authored_index) {
                    break;
                }
            }
            for _ in 0..24 {
                let remaining = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures();
                if remaining
                    .iter()
                    .all(|bee| bee.authored_index() != Some(authored_index))
                {
                    reclaimed_rows.insert(authored_index);
                    break;
                }
                let command =
                    public_bee_escape_command_for_test(session.backend().campaign.simulation());
                step_public_bee_command_for_test(session, command, &mut terminal_rows);
            }
        }

        assert_eq!(terminal_rows, BTreeSet::from(BEE_ROWS));
        for _ in 0..24 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .all(|bee| !BEE_ROWS.contains(&bee.authored_index().unwrap_or(u16::MAX)))
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let compatibility = session.backend().campaign.simulation();
        let remaining = compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .filter_map(|bee| bee.authored_index())
            .filter(|row| BEE_ROWS.contains(row))
            .collect::<Vec<_>>();
        assert!(
            remaining.is_empty(),
            "final Bees were not reclaimed: {remaining:?}"
        );
        assert!(
            BTreeSet::from([149, 150, 152, 153, 154]).is_subset(&reclaimed_rows),
            "the first five final Bees must each reach following-pass reclaim: {reclaimed_rows:?}"
        );
        assert_eq!(
            compatibility.runtime().objectives[0].stage_selectors[FINAL_BEE_STAGE],
            2
        );
        assert_eq!(compatibility.runtime().objectives[0].is_level_end, 1);
        all_receipts
    }

    // Qualified component prerequisite: execute row146's actual close producer
    // and its ordinary terrain/controller/reclaim lifecycle before staging Bees.
    // This does not prove earned group2 mission progress.
    pub(super) fn close_real_level_three_strip_for_staged_bees_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        // Source "close" lowers the raised strip and restores its surrounding
        // material. The direct group3 fixture previously left that ridge and
        // movement barrier in place across every real projectile trajectory.
        let terrain_before_close = session
            .backend()
            .campaign
            .simulation()
            .canonical_terrain()
            .planes()
            .clone();
        let controller_before = session.backend().campaign.simulation().entities()[94].clone();
        assert_eq!(
            (
                controller_before.class,
                controller_before.model,
                controller_before.action,
                controller_before.life,
                controller_before.subspell_index
            ),
            (14, 1, 6, 3, 48)
        );
        assert!(
            terrain_before_close
                .terrain_types
                .iter()
                .any(|kind| *kind == 8),
            "the staged component must retain the pre-close source strip obstruction"
        );
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(2)
            .unwrap();
        let close_slot = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .terrain_strip_close_triggers()
            .iter()
            .find(|row| row.authored_index == 146 && row.active)
            .expect("normal authored allocator constructs the real row146 close command")
            .source_entity_index;
        let mut close_terminal_rows = BTreeSet::new();
        for _ in 0..=50 {
            let compatibility = session.backend().campaign.simulation();
            if compatibility.entities()[94].life == 4
                && compatibility.entities()[94].subspell_index == 0
                && compatibility
                    .world_objects()
                    .terrain_strip_close_triggers()
                    .iter()
                    .all(|row| row.source_entity_index != close_slot)
            {
                break;
            }
            step_public_bee_command_for_test(
                session,
                GameCommand::default(),
                &mut close_terminal_rows,
            );
        }
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            (
                compatibility.entities()[94].life,
                compatibility.entities()[94].subspell_index
            ),
            (4, 0),
            "actual48 source close visits finish the controller lifecycle"
        );
        assert!(
            compatibility
                .world_objects()
                .terrain_strip_close_triggers()
                .iter()
                .all(|row| row.source_entity_index != close_slot),
            "the real close command reaches following-pass reclaim"
        );
        let terrain_after_close = compatibility.canonical_terrain().planes();
        assert!(
            terrain_before_close
                .terrain_types
                .iter()
                .enumerate()
                .any(|(index, kind)| *kind == 8
                    && terrain_after_close.terrain_types[index] != 8
                    && terrain_after_close.ground_heights[index]
                        < terrain_before_close.ground_heights[index]),
            "the producer must lower a previously obstructing ridge cell and restore its source material"
        );
    }
