

    fn stage_castle_mana_objective_percent(
        session: &mut GameSession<Mc2CampaignBackend>,
        stage_index: usize,
        target_percent: i32,
    ) -> (i32, usize) {
        let compatibility = session.backend_mut().campaign.simulation_mut();
        let player_count = usize::from(compatibility.session.state.live.core.runtime.player_count);
        let (objective_index, player_entity_index) = compatibility
            .session
            .state
            .live
            .core
            .players
            .iter()
            .take(player_count)
            .find(|player| player.active_player_index >= 0)
            .map(|player| {
                (
                    usize::from(player.player_color_index()),
                    player.entity_index,
                )
            })
            .expect("the package exposes one participating objective owner");
        let objective =
            &mut compatibility.session.state.live.core.runtime.objectives[objective_index];
        objective.done = 0;
        objective.is_level_end = 0;
        objective.stage_selectors.fill(0);
        objective.stage_selectors[stage_index] = 1;
        objective.text_selector = stage_index as u8;
        compatibility
            .activate_authored_group_prerequisite_for_test(5)
            .expect("the real objective gate group materializes");
        let player_position = compatibility.state.position;
        let castle_slot = compatibility
            .fixture_world_objects_mut()
            .build_castle(player_position, player_entity_index)
            .expect("the package arena can stage the Castle objective prerequisite");
        let denominator = compatibility.world_objects().owner_mana_global();
        let existing = compatibility
            .world_objects()
            .owner_mana_aggregate(player_entity_index);
        assert!(denominator > 0);
        let target_total = denominator
            .saturating_mul(target_percent)
            .saturating_add(99)
            / 100;
        assert!(target_total >= existing);
        assert!(
            compatibility
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle_slot, target_total - existing)
        );
        let economy = compatibility.world_objects();
        let castle = economy.castle().unwrap();
        (
            100_i32
                * economy
                    .owner_mana_aggregate(player_entity_index)
                    .saturating_add(castle.mana)
                / economy.owner_mana_global(),
            objective_index,
        )
    }

    fn set_staged_castle_mana_percent(
        session: &mut GameSession<Mc2CampaignBackend>,
        target_percent: i32,
    ) -> i32 {
        let compatibility = session.backend_mut().campaign.simulation_mut();
        let player_count = usize::from(compatibility.session.state.live.core.runtime.player_count);
        let player_entity_index = compatibility
            .session
            .state
            .live
            .core
            .players
            .iter()
            .take(player_count)
            .find(|player| player.active_player_index >= 0)
            .map(|player| player.entity_index)
            .expect("the package exposes one participating objective owner");
        let castle_slot = compatibility.world_objects().player_castle_entity_index();
        let denominator = compatibility.world_objects().owner_mana_global();
        let existing = compatibility
            .world_objects()
            .owner_mana_aggregate(player_entity_index);
        let target_total = denominator
            .saturating_mul(target_percent)
            .saturating_add(99)
            / 100;
        assert!(target_total >= existing);
        assert!(
            compatibility
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle_slot, target_total - existing)
        );
        let economy = compatibility.world_objects();
        let castle = economy.castle().unwrap();
        100_i32
            * economy
                .owner_mana_aggregate(player_entity_index)
                .saturating_add(castle.mana)
            / economy.owner_mana_global()
    }

    fn assert_matches_direct(neutral: &GameSession<Mc2CampaignBackend>, direct: &CampaignSession) {
        let backend = neutral.backend();
        assert_eq!(backend.campaign.tick(), direct.tick());
        assert_eq!(neutral.identity().tick, direct.tick());
        assert_eq!(backend.campaign.state_hash(), direct.state_hash());
        assert_eq!(backend.campaign.terrain_hash(), direct.terrain_hash());
        assert_eq!(
            backend.campaign.simulation.world_objects().reset_hash(),
            direct.simulation.world_objects().reset_hash()
        );
        assert_eq!(
            backend.campaign.simulation.source_global_rng(),
            direct.simulation.source_global_rng()
        );
        assert_eq!(
            backend.campaign.simulation.effect_journal(),
            direct.simulation.effect_journal()
        );
        assert_eq!(backend.campaign.events(), direct.events());
        assert_eq!(
            encode_reset_v1(&ResetState::from_simulation(&backend.campaign.simulation)),
            encode_reset_v1(&ResetState::from_simulation(&direct.simulation))
        );
    }

    #[test]
    fn campaign_snapshot_hash_retains_arena_state_without_terrain_changes() {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            11,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let before = session.snapshot();
        // A hash optimization must retain the SourceArena wrapper, including
        // owner state which does not change terrain bytes or the flight tick.
        session.backend_mut().campaign.simulation_mut()
            .source_arena_mut().dynamic_lighting_enabled = false;
        let after = session.snapshot();
        assert_eq!(after.identity, before.identity);
        assert_eq!(after.value.terrain_hash, before.value.terrain_hash);
        assert_ne!(after.value.state_hash, before.value.state_hash);
    }

    #[test]
    fn campaign_backend_matches_direct_session_with_observational_polling() {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut neutral = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&definition),
            11,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let mut direct = CampaignSession::open(&root, CampaignSelection::LEVEL2).unwrap();
        // The direct authority mirrors the campaign route's entry binding so
        // the equality below stays discriminating for every later value.
        direct.simulation_mut().select_campaign_entry_stage();
        assert_matches_direct(&neutral, &direct);
        let initial = neutral.snapshot();
        assert_eq!(initial.identity.generation, 1);
        assert_eq!(initial.value.effect_head, 0);
        assert_eq!(initial.value.state_hash, direct.state_hash());
        assert_eq!(initial.value.terrain_hash, direct.terrain_hash());
        assert_eq!(
            initial.value.effect_journal_sha256,
            hex_digest(direct.simulation.effect_journal().receipt().as_bytes())
        );

        let command = GameCommand {
            longitudinal: LongitudinalControl::Accelerate,
            ..GameCommand::default()
        };

        // Zero/one/many observational polls before the first neutral step;
        // the direct authority is never polled.
        for _ in 0..3 {
            assert_eq!(neutral.snapshot(), neutral.snapshot());
            let _ = neutral
                .events_after(guard(&neutral), 0, usize::MAX)
                .unwrap();
        }
        let first = neutral.step(guard(&neutral), command.clone()).unwrap();
        let direct_evidence = direct.step(campaign_player_command(&command), 0);
        assert!(!direct_evidence.is_empty());
        assert_matches_direct(&neutral, &direct);
        assert_eq!(first.value.state_hash, direct.state_hash());
        assert!(first.value.effect_head > 0);

        let page = neutral
            .events_after(guard(&neutral), 0, usize::MAX)
            .unwrap()
            .value;
        let direct_page = direct
            .effects_after(
                EffectCursor {
                    generation: direct.generation(),
                    next_sequence: 0,
                },
                usize::MAX,
            )
            .unwrap();
        assert_eq!(page.events.len(), direct_page.records.len());
        assert!(!page.events.is_empty());
        assert!(!page.has_more);
        assert_eq!(page.next_cursor, page.event_head);
        for (event, record) in page.events.iter().zip(direct_page.records.iter()) {
            assert_eq!(event.sequence, record.sequence + 1);
            let id = event.event_id.as_str();
            for leaked in ["level", "source", "slot", "class", "model"] {
                assert!(!id.contains(leaked), "{id} leaks compatibility vocabulary");
            }
        }

        for _ in 0..3 {
            assert_eq!(neutral.snapshot(), first);
            let _ = neutral
                .events_after(guard(&neutral), 0, usize::MAX)
                .unwrap();
        }
        let second = neutral.step(guard(&neutral), command.clone()).unwrap();
        let _ = direct.step(campaign_player_command(&command), 0);
        assert_matches_direct(&neutral, &direct);
        assert_eq!(second.value.state_hash, direct.state_hash());
        assert_ne!(second.value, first.value);

        let reset = neutral.reset(guard(&neutral)).unwrap();
        direct.reset();
        assert_matches_direct(&neutral, &direct);
        assert_eq!(reset.identity.generation, 2);
        assert_eq!(reset.value, initial.value);

        let replay = neutral.step(guard(&neutral), command.clone()).unwrap();
        let replay_evidence = direct.step(campaign_player_command(&command), 0);
        assert_eq!(replay_evidence, direct_evidence);
        assert_matches_direct(&neutral, &direct);
        assert_eq!(replay.value, first.value);
        assert_eq!(replay.identity.generation, 2);
    }

    #[test]
    fn cf14_neutral_backend_derives_level3_selection_from_package() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut neutral = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&definition),
            14,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let mut direct = CampaignSession::open(&root, CampaignSelection::LEVEL3).unwrap();

        assert_eq!(
            neutral.backend().campaign.definition().identity,
            CampaignSelection::LEVEL3
        );
        assert_matches_direct(&neutral, &direct);
        let initial = neutral.snapshot();
        let command = GameCommand::default();
        let stepped = neutral.step(guard(&neutral), command.clone()).unwrap();
        let _ = direct.step(campaign_player_command(&command), 0);
        assert_matches_direct(&neutral, &direct);
        assert_ne!(stepped.value.state_hash, initial.value.state_hash);
        let reset = neutral.reset(guard(&neutral)).unwrap();
        direct.reset();
        assert_matches_direct(&neutral, &direct);
        assert_eq!(reset.value, initial.value);
    }
