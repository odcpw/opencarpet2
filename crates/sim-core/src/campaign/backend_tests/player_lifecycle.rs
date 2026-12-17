

    #[test]
    fn nightspire_surrender_replays_death_camera_and_real_no_castle_retry() {
        use crate::campaign::journal::CampaignEffect;
        use crate::game_runtime::GameRuntime;

        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let neutral = serde_json::to_value(GameCommand::default()).unwrap();
        assert!(neutral.get("surrender_player").is_none());
        let surrender = GameCommand { surrender_player: true, ..GameCommand::default() };
        assert_eq!(serde_json::from_slice::<GameCommand>(&serde_json::to_vec(&surrender).unwrap()).unwrap(), surrender);
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8130).unwrap();
        let title_guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, title_guard).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8130).unwrap();
        let game = runtime.session_mut().unwrap();
        let sim = game.backend().campaign.simulation();
        let player = sim.state.entity_index;
        let before = &sim.entities()[usize::from(player)];
        assert!(before.life > 0 && before.action == 0);
        assert_eq!(sim.world_objects().player_castle_entity_index(), 0);
        // Separately controlled negative branches use the same real player;
        // the connected positive below has no altered player state or pose.
        for gate in 0..3 {
            let mut blocked = sim.clone();
            match gate {
                0 => blocked.session.state.live.player_menu_state = 3,
                1 => blocked.session.state.live.level_exit.player_status_flags |= 0x20,
                _ => {
                    let local = usize::from(blocked.session.state.live.core.runtime.local_player_slot);
                    blocked.session.state.live.core.runtime.player_inputs[local].opcode = 42;
                }
            }
            blocked.apply_source_surrender_input();
            assert_eq!(blocked.entities()[usize::from(player)].life, before.life);
        }
        let attacker = before.word_26();
        let cursor = sim.effect_journal().cursor(0);
        game.step(guard(game), surrender).unwrap();
        let sim = game.backend().campaign.simulation();
        let actor = &sim.entities()[usize::from(player)];
        assert_eq!((actor.life, actor.action, actor.word_26()), (-1, 2, attacker));
        assert_eq!(sim.session.state.live.player_pending_damage, 0);
        assert_eq!(sim.session.state.live.player_pending_attacker, 0);
        assert!(sim.effect_journal().page(0, cursor, usize::MAX).unwrap().records.iter()
            .any(|record| matches!(record.effect, CampaignEffect::SceneChange { scene: 4 })));
        for _ in 0..512 {
            if game.backend().campaign.simulation().entities()[usize::from(player)].action == 3 { break; }
            game.step(guard(game), GameCommand::default()).unwrap();
        }
        assert_eq!(game.backend().campaign.simulation().entities()[usize::from(player)].action, 3);
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8131).unwrap();
        let cold_guard = cold.identity().guard();
        resolver.load_replay(&mut cold, cold_guard, 8131, &saved).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), runtime.session().unwrap().backend().snapshot());
        let game = runtime.session_mut().unwrap();
        game.step(guard(game), GameCommand { recover_player: true, ..GameCommand::default() }).unwrap();
        assert!(game.backend().mission_retry_requested());
        // Force the real reset owner to reject its package binding before it
        // can materialize a replacement. The pending death and retry must
        // remain usable after the cause is removed.
        let package_hash = std::mem::replace(
            &mut runtime.session_mut().unwrap().backend_mut().package_graph_hash,
            "controlled-retry-package-mismatch".to_owned(),
        );
        let before_failure = runtime.identity();
        let death_snapshot = runtime.session().unwrap().snapshot();
        let death_save = resolver.save_game_state(&runtime).unwrap();
        let failed_guard = runtime.session().unwrap().identity().guard();
        assert!(runtime.retry_mission_if_ready(before_failure.guard(), failed_guard).is_err());
        assert_eq!(runtime.identity(), before_failure);
        assert_eq!(runtime.session().unwrap().snapshot(), death_snapshot);
        assert_eq!(resolver.save_game_state(&runtime).unwrap(), death_save);
        assert!(runtime.session().unwrap().backend().mission_retry_requested());
        runtime.session_mut().unwrap().backend_mut().package_graph_hash = package_hash;
        let before = runtime.identity();
        let session_guard = runtime.session().unwrap().identity().guard();
        assert!(runtime.retry_mission_if_ready(before.guard(), session_guard).unwrap());
        let after = runtime.session().unwrap().backend().campaign.simulation();
        assert_eq!(after.entities()[usize::from(after.state.entity_index)].life, 10_000);
        assert!(runtime.completed_levels().is_empty());
    }

    #[test]
    fn recovery_admission_preserves_historical_operations_and_gates_new_input() {
        use crate::game_runtime::GameRuntime;
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut historical = GameRuntime::<Mc2CampaignBackend>::title(8105).unwrap();
        let title = historical.identity();
        let loading = resolver.new_game(&mut historical, title.guard()).unwrap();
        resolver.open_pending(&mut historical, loading.guard(), 8105).unwrap();
        let command = GameCommand { recover_player: true, ..GameCommand::default() };
        let session = historical.session_mut().unwrap();
        session.backend_mut().replay_legacy_recovery_admission = true;
        assert_eq!(session.backend().campaign_player_command(&command).unwrap().opcode, 15);
        session.step(guard(session), command.clone()).unwrap();
        let expected = historical.session().unwrap().backend().snapshot();
        // Model a receipt written before this admission existed using the
        // production save producer and the old input policy above.
        let mut old: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&historical).unwrap()).unwrap();
        old.recovery_admission_start_operation = None;
        old.castle_revival_music_start_operation = None;
        old.receipt_sha256 = old.compute_receipt_sha256();
        let old_bytes = serde_json::to_vec(&old).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(8106).unwrap();
        let title = restored.identity();
        resolver.load_replay(&mut restored, title.guard(), 8106, &old_bytes).unwrap();
        assert_eq!(restored.session().unwrap().backend().snapshot(), expected);
        let migrated: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&restored).unwrap()).unwrap();
        assert_eq!(migrated.recovery_admission_start_operation, Some(old.operations.len()));
        assert_eq!(migrated.castle_revival_music_start_operation, Some(old.operations.len()));
        let session = restored.session_mut().unwrap();
        assert!(session.backend().campaign.simulation().entities()[usize::from(
            session.backend().campaign.simulation().state.entity_index)].life >= 0);
        assert_eq!(session.backend().campaign_player_command(&command).unwrap().opcode, 0);
        session.step(guard(session), command).unwrap();
        let continued = resolver.save_replay(&restored).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8107).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8107, &continued).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), restored.session().unwrap().backend().snapshot());
        let mut invalid: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        invalid.recovery_admission_start_operation = Some(invalid.operations.len() + 1);
        invalid.receipt_sha256 = invalid.compute_receipt_sha256();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(8108).unwrap();
        let title = rejected.identity();
        assert!(resolver.load_replay(&mut rejected, title.guard(), 8108,
            &serde_json::to_vec(&invalid).unwrap()).is_err());
        assert_eq!(rejected.identity(), title);
        let mut invalid_music: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        invalid_music.castle_revival_music_start_operation = Some(invalid_music.operations.len() + 1);
        invalid_music.receipt_sha256 = invalid_music.compute_receipt_sha256();
        assert!(resolver.load_replay(&mut rejected, title.guard(), 8108,
            &serde_json::to_vec(&invalid_music).unwrap()).is_err());
        assert_eq!(rejected.identity(), title);
        let mut invalid_pickup: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        invalid_pickup.spell_pickup_source_start_operation = Some(invalid_pickup.operations.len() + 1);
        invalid_pickup.receipt_sha256 = invalid_pickup.compute_receipt_sha256();
        assert!(resolver.load_replay(&mut rejected, title.guard(), 8108,
            &serde_json::to_vec(&invalid_pickup).unwrap()).is_err());
        assert_eq!(rejected.identity(), title);
    }

    #[test]
    fn paid_castle_revival_resets_hit_music_and_accepts_later_combat() {
        use crate::campaign::journal::CampaignEffect;
        use crate::game_runtime::GameRuntime;
        use crate::FlightEvent;

        let first_music = |simulation: &crate::native_world::Mc2Simulation, cursor| {
            simulation.effect_journal().page(0, cursor, usize::MAX).unwrap().records.iter()
                .find_map(|record| match record.effect {
                    CampaignEffect::Flight(FlightEvent::UpdateMusic { mode, .. }) => Some(mode),
                    _ => None,
                })
        };

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_CASTLE_REVIVAL_RESOURCES"));
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let save = std::env::var_os("MC_PAID_CASTLE_SAVE").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("original-castle-status-20261123/night-paid-castle-t1740.mcs"));
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8120).unwrap();
        let title = runtime.identity();
        resolver.load_replay(&mut runtime, title.guard(), 8120,
            &std::fs::read(save).expect("retained paid NightSpire Castle save")).unwrap();
        let game = runtime.session_mut().unwrap();
        let sim = game.backend().campaign.simulation();
        let player = sim.state.entity_index;
        let player_handle = sim.source_arena().handle(player).expect("retained local actor");
        let castle = *sim.world_objects().castle_for_owner(player).expect("real paid Castle in retained save");
        let castle_handle = sim.source_arena().handle(castle.source_entity_index).unwrap();
        assert_eq!(castle.level, 1);
        let attacker = sim.entities().iter().find(|row| row.active && row.class == 5 && row.life >= 0)
            .expect("a real current NightSpire creature owns the controlled contacts").source_id;

        // Preserve the paid construction and saved inventory. Control only
        // the player's approach and two contact payloads; the actual source
        // mailbox, health, death action, Castle and music consumer run normally.
        let mut approach = castle.position;
        approach.x = approach.x.wrapping_add(0x4000);
        approach.z = sim.canonical_terrain().ground_height(approach).wrapping_add(256);
        game.backend_mut().campaign.simulation_mut().set_entity_position(player, approach).unwrap();
        for _ in 0..128 {
            if game.backend().campaign.simulation().session.state.live.player_protection_ticks == 0 { break; }
            game.step(guard(game), GameCommand::default()).unwrap();
        }
        assert_eq!(game.backend().campaign.simulation().session.state.live.player_protection_ticks, 0);
        let life = game.backend().campaign.simulation().entities()[usize::from(player)].life;
        let journal_start = game.backend().campaign.simulation().effect_journal().cursor(0);
        game.backend_mut().campaign.simulation_mut().queue_player_contact_damage_for_test(500, attacker);
        game.step(guard(game), GameCommand::default()).unwrap();
        let sim = game.backend().campaign.simulation();
        assert!(sim.entities()[usize::from(player)].life < life && sim.entities()[usize::from(player)].life >= 0);
        assert!(sim.state.music_countdown > 0);
        assert_eq!(first_music(sim, journal_start), Some(2));

        let life = sim.entities()[usize::from(player)].life;
        game.backend_mut().campaign.simulation_mut().queue_player_contact_damage_for_test(life + 1, attacker);
        for _ in 0..256 {
            game.step(guard(game), GameCommand::default()).unwrap();
            let actor = &game.backend().campaign.simulation().entities()[usize::from(player)];
            if actor.life < 0 && actor.action == 3 { break; }
        }
        let sim = game.backend().campaign.simulation();
        assert!(sim.entities()[usize::from(player)].life < 0 && sim.entities()[usize::from(player)].action == 3);
        assert!(sim.state.music_countdown > 0, "real prior hit survives the death animation");
        assert_eq!(sim.source_arena().handle(player), Some(player_handle));
        assert_eq!(sim.source_arena().handle(castle.source_entity_index), Some(castle_handle));

        // A pre-fix recorded operation keeps its old music history. This is a
        // controlled branch from the same real death, not a historical save.
        let mut historical = game.backend().campaign.clone();
        historical.simulation_mut().set_replay_legacy_castle_revival_music(true);
        let historic_journal = historical.simulation().effect_journal().cursor(0);
        historical.step(crate::PlayerCommand { opcode: 15, ..Default::default() }, 0);
        assert!(historical.simulation().state.music_countdown > 0);
        assert_eq!(first_music(historical.simulation(), historic_journal), Some(2));

        let journal_start = sim.effect_journal().cursor(0);
        game.step(guard(game), GameCommand { recover_player: true, ..Default::default() }).unwrap();
        let sim = game.backend().campaign.simulation();
        assert!(sim.entities()[usize::from(player)].life > 0);
        assert_eq!(sim.source_arena().handle(player), Some(player_handle));
        assert_eq!(sim.source_arena().handle(castle.source_entity_index), Some(castle_handle));
        assert_eq!(sim.state.music_countdown, 0);
        assert_eq!(first_music(sim, journal_start), Some(1));

        // A later ordinary hit must still select the combat music mode.
        game.backend_mut().campaign.simulation_mut().set_entity_position(player, approach).unwrap();
        for _ in 0..128 {
            if game.backend().campaign.simulation().session.state.live.player_protection_ticks == 0 { break; }
            game.step(guard(game), GameCommand::default()).unwrap();
        }
        assert_eq!(game.backend().campaign.simulation().session.state.live.player_protection_ticks, 0);
        let journal_start = game.backend().campaign.simulation().effect_journal().cursor(0);
        game.backend_mut().campaign.simulation_mut().queue_player_contact_damage_for_test(500, attacker);
        game.step(guard(game), GameCommand::default()).unwrap();
        let sim = game.backend().campaign.simulation();
        assert!(sim.state.music_countdown > 0);
        assert_eq!(first_music(sim, journal_start), Some(2));
    }

    #[test]
    fn paid_water_fireball_replay_preserves_old_accuracy_then_uses_source_writer() {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime, RuntimeTransitionError};
        use crate::native_world::{start_fireball_terminal_trace, take_fireball_terminal_trace};

        let root = descriptor_fixture_path();
        let definition = Arc::new(load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap());
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(&root),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        // Open the authored Level 2 from a controlled campaign frontier via
        // the real runtime, so its save producer records every entry field.
        let first = resolver.flow().entry_level_id().clone();
        let level = definition.runtime_flow().unwrap().bound_level_id().clone();
        let map_save = CampaignSaveState {
            definition: resolver.package(&first).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(level),
            completed_levels: vec![first],
            level_statistics: Vec::new(),
        };
        let mut historical = GameRuntime::<Mc2CampaignBackend>::title(8101).unwrap();
        let title = historical.identity();
        let map = historical.restore_campaign_resolved(title.guard(), map_save, Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "test campaign package is not installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(
            &mut historical, map.guard(), CampaignMenuCommand::StartMission,
        ).unwrap();
        resolver.open_pending(&mut historical, loading.guard(), 8101).unwrap();
        let session = historical.session_mut().unwrap();
        session.backend_mut().campaign.simulation_mut().set_replay_legacy_source_results(true);
        session.backend_mut().campaign.simulation_mut().set_replay_legacy_spell_pickup(true);
        for _ in 0..16 {
            session.step(guard(session), GameCommand { pitch_axis: 127, ..GameCommand::default() }).unwrap();
        }
        assert_eq!(session.backend().campaign.simulation().state.display_pitch, 250);
        start_fireball_terminal_trace();
        session.step(guard(session), GameCommand {
            select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
            cast_selected: true, pitch_axis: 127, ..GameCommand::default()
        }).unwrap();
        for _ in 0..3 {
            session.step(guard(session), GameCommand::default()).unwrap();
        }
        let player = session.backend().campaign.simulation().state.entity_index;
        assert!(take_fireball_terminal_trace().iter().any(|row|
            row.owner == player && row.collision_target.is_none() && row.impact.is_some()
                && session.backend().campaign.simulation().canonical_terrain().material_mask(row.position) == 1),
            "the paid family-0 cast must actually create its water splash");
        let sim = session.backend().campaign.simulation();
        assert_eq!((sim.shared_spells().local_player().projectile_attempts,
                    sim.shared_spells().local_player().projectile_hits), (1, 0));
        assert_eq!(sim.completion_statistics().hit_accuracy_percent, 0);
        let expected = session.backend().snapshot();
        // This is an explicit old-writer control encoded by the production
        // save path; an actual old installed save is checked separately.
        let produced = resolver.save_replay(&historical).unwrap();
        let mut old: Mc2CampaignReplaySave = serde_json::from_slice(&produced).unwrap();
        old.source_results_start_operation = None;
        old.spell_pickup_source_start_operation = None;
        old.objective_result_start_operation = None;
        old.authored_effect_tiers_start_operation = None;
        old.recovery_admission_start_operation = None;
        old.castle_revival_music_start_operation = None;
        old.receipt_sha256 = old.compute_receipt_sha256();
        let old_bytes = serde_json::to_vec(&old).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(8102).unwrap();
        let title = restored.identity();
        resolver.load_replay(&mut restored, title.guard(), 8102, &old_bytes).unwrap();
        assert_eq!(restored.session().unwrap().backend().snapshot(), expected);
        let migrated_bytes = resolver.save_replay(&restored).unwrap();
        let migrated: Mc2CampaignReplaySave = serde_json::from_slice(&migrated_bytes).unwrap();
        assert_eq!(migrated.source_results_start_operation, Some(old.operations.len()));
        assert_eq!(migrated.spell_pickup_source_start_operation, Some(old.operations.len()));
        assert_eq!(migrated.authored_effect_tiers_start_operation, Some(old.operations.len()));
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8103).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8103, &migrated_bytes).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), expected);

        // The next live cast must use the corrected writer while preserving
        // the old prefix's already-recorded attempt in both state and Results.
        start_fireball_terminal_trace();
        let live = restored.session_mut().unwrap();
        live.step(guard(live), GameCommand { cast_selected: true, ..GameCommand::default() }).unwrap();
        for _ in 0..8 {
            live.step(guard(live), GameCommand::default()).unwrap();
        }
        assert!(take_fireball_terminal_trace().iter().any(|row|
            row.owner == player && row.collision_target.is_none() && row.impact.is_some()
                && live.backend().campaign.simulation().canonical_terrain().material_mask(row.position) == 1),
            "the new public cast must also terminate on water");
        let sim = live.backend().campaign.simulation();
        assert_eq!((sim.shared_spells().local_player().projectile_attempts,
                    sim.shared_spells().local_player().projectile_hits), (1, 0));
        assert_eq!(sim.completion_statistics().hit_accuracy_percent, 0);
        let continued = resolver.save_replay(&restored).unwrap();
        let mut replayed = GameRuntime::<Mc2CampaignBackend>::title(8104).unwrap();
        let title = replayed.identity();
        resolver.load_replay(&mut replayed, title.guard(), 8104, &continued).unwrap();
        assert_eq!(replayed.session().unwrap().backend().snapshot(), restored.session().unwrap().backend().snapshot());
    }

    #[test]
    #[ignore = "requires MC_PROGRESSION_PUBLIC_REPLAY and MC_PROGRESSION_PUBLIC_INPUTS from an actual recorded route"]
    fn public_combat_progression_survives_real_save_and_entry_reset() {
        use crate::game_runtime::{GameRuntime, ReplayOperation};

        let started = std::time::Instant::now();
        // The old save supplies inputs and its actual entry geometry, not a
        // trusted old state receipt or an invented campaign completion.
        let trace_bytes = std::fs::read(std::env::var_os("MC_PROGRESSION_PUBLIC_REPLAY").unwrap()).unwrap();
        let trace: Mc2CampaignReplaySave = serde_json::from_slice(&trace_bytes).unwrap();
        assert!(trace.verify());
        let input: serde_json::Value = serde_json::from_slice(
            &std::fs::read(std::env::var_os("MC_PROGRESSION_PUBLIC_INPUTS").unwrap()).unwrap(),
        ).unwrap();
        assert_eq!(input["replaySha256"].as_str().unwrap(), hex_digest(Sha256::digest(&trace_bytes).into()));
        assert!(trace.global_context_changes.is_empty());
        assert!(trace.dynamic_lighting_changes.is_empty());
        assert!(trace.primary_visibility_changes.is_empty());
        assert_eq!(trace.initial_global_context, GlobalSpecialState::default());
        assert_eq!(trace.initial_dynamic_lighting, default_dynamic_lighting());
        assert!(trace.initial_mission_rewards.is_none());
        assert_eq!(input["startingTick"].as_str().unwrap().parse::<u64>().unwrap(), trace.expected_tick);
        let extra: Vec<GameCommand> = serde_json::from_value(input["commands"].clone()).unwrap();
        let generated = std::env::var_os("MC_PROGRESSION_GENERATED_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated"));
        // These are the exact owner packages and caches used by the public
        // recorder; a similarly named Level 1 package has a different graph.
        let owner = generated.join("settlement-20261105-integration/owner-closed-v6");
        let root = owner.join("level1");
        let cache = owner.join("environment-complete/cache-level1");
        let next_root = generated.join("mc-level2-vault-successor-closure-20261025");
        let next_cache = crate::campaign::test_fixtures::installed_owner_cache(1);
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::with_owner_cache(&root, &cache),
            Mc2CampaignInputs::with_owner_cache(&next_root, &next_cache),
            Mc2CampaignInputs::with_owner_cache(owner.join("level3"), owner.join("environment-complete/cache-level3")),
            Mc2CampaignInputs::with_owner_cache(
                generated.join("mc-bhq6-ordinary-20261025-zclu5fjj/level4"),
                crate::campaign::test_fixtures::installed_owner_cache(3),
            ),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(61901).unwrap();
        let title_guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, title_guard).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 61901).unwrap();
        let session = runtime.session_mut().unwrap();
        assert_eq!(session.definition().definition_hash(), trace.definition.definition_hash());
        session.backend_mut().apply_semantic_spell_carry(&trace.semantic_spell_carry).unwrap();
        assert!(trace.voxel_mode_changes.len() <= 1);
        if let Some(change) = trace.voxel_mode_changes.first() {
            assert_eq!(change.before_operation, 0);
            let generation = session.identity().generation;
            session.backend_mut().apply_voxel_mode_change(change.clone(), generation).unwrap();
        }
        let initial = session.backend().semantic_spell_carry().unwrap();
        let initial_fire = session.backend().campaign.simulation().shared_spells().local_player().runtime_spell_experience[0];
        eprintln!("progression: loaded route at {:?}", started.elapsed());
        for (index, operation) in trace.operations.iter().enumerate() {
            let ReplayOperation::Step { command } = operation else {
                panic!("this recorded combat route must contain gameplay inputs only");
            };
            session.advance(guard(&session), command.clone()).unwrap();
            if (index + 1) % 50 == 0 {
                eprintln!("progression: checkpoint input {} at {:?}", index + 1, started.elapsed());
            }
        }
        // The captured checkpoint is the first real hit on source slot 54.
        // Pin its current generation before observing the remaining inputs.
        let simulation = session.backend().campaign.simulation();
        let target = simulation.ordinary().villagers().iter()
            .find(|row| row.entity_index == 54 && row.active).expect("recorded target");
        assert!((0..1_000).contains(&target.life), "checkpoint must include actual damage");
        let raw_target = &simulation.entities()[54];
        assert_eq!((raw_target.class, raw_target.model), (5, 13));
        let target_handle = simulation.source_arena().handle(54).expect("live target generation");
        let mut saw_death = false;
        let mut saw_reclaim = false;
        for (index, command) in extra.into_iter().enumerate() {
            session.advance(guard(&session), command).unwrap();
            if (index + 1) % 50 == 0 {
                eprintln!("progression: combat input {} at {:?}", index + 1, started.elapsed());
            }
            let simulation = session.backend().campaign.simulation();
            if simulation.source_arena().resolve(target_handle).is_some() {
                saw_death |= simulation.ordinary().villagers().iter()
                    .any(|row| row.entity_index == 54 && row.life < 0);
            } else if saw_death {
                saw_reclaim = true;
            }
        }
        assert!(saw_death && saw_reclaim, "the recorded target generation must die and be reclaimed");
        eprintln!("progression: combat complete at {:?}", started.elapsed());
        let live = session.backend().semantic_spell_carry().unwrap();
        let simulation = session.backend().campaign.simulation();
        let player = simulation.shared_spells().local_player();
        let kills = simulation.world_objects().authored_bee_kill_census(player.entity_index);
        let stats = simulation.completion_statistics();
        // The captured target is a Villager (class 5/model 13). Source
        // PreKillEntity excludes models 12..15 from creature kill credit.
        assert_eq!(kills, 0, "the excluded Villager must not award a kill");
        assert!(player.runtime_spell_experience[0] > initial_fire, "ordinary Fireball combat must earn XP");
        let banked = session.backend().transition_spell_carry().unwrap();
        // The production saver must carry every replay boundary and initial
        // setting consumed by the matching loader.
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(61902).unwrap();
        let runtime_guard = restored.identity().guard();
        eprintln!("progression: first replay load starting at {:?}", started.elapsed());
        resolver.load_replay(&mut restored, runtime_guard, 61902, &saved).unwrap();
        eprintln!("progression: first replay load complete at {:?}", started.elapsed());
        let restored_session = restored.session().unwrap();
        assert_eq!(restored_session.backend().semantic_spell_carry().unwrap(), live);
        assert_eq!(restored_session.backend().campaign.simulation().completion_statistics(), stats);
        assert_eq!(restored_session.backend().transition_spell_carry().unwrap(), banked);
        let saved = resolver.save_replay(&restored).unwrap();
        let mut roundtrip = GameRuntime::<Mc2CampaignBackend>::title(61903).unwrap();
        let runtime_guard = roundtrip.identity().guard();
        eprintln!("progression: roundtrip load starting at {:?}", started.elapsed());
        resolver.load_replay(&mut roundtrip, runtime_guard, 61903, &saved).unwrap();
        eprintln!("progression: roundtrip load complete at {:?}", started.elapsed());
        assert_eq!(roundtrip.session().unwrap().backend().semantic_spell_carry().unwrap(), live);

        let session = runtime.session_mut().unwrap();
        session.reset(guard(&session)).unwrap();
        eprintln!("progression: source reset complete at {:?}", started.elapsed());
        assert_eq!(session.backend().semantic_spell_carry().unwrap(), initial);
        let reset = session.backend().campaign.simulation();
        let reset_player = reset.shared_spells().local_player();
        assert_eq!(reset.world_objects().authored_bee_kill_census(reset_player.entity_index), 0);

        // Exercise the real continuation materializer as a controlled entry;
        // no objective or successful campaign frontier is fabricated here.
        let definition = Arc::new(load_mc2_campaign_with_owner_cache(&next_root, &next_cache, &default_catalog().unwrap()).unwrap());
        let mut next = GameSession::open(&Mc2CampaignAdapter, definition, 61904, Mc2CampaignInputs::with_owner_cache(&next_root, &next_cache)).unwrap();
        next.backend_mut().apply_semantic_spell_carry(&banked).unwrap();
        let entry = next.backend().semantic_spell_carry().unwrap();
        for row in &banked.progression {
            let actual = entry.progression.iter().find(|actual| actual.spell == row.spell).unwrap();
            assert_eq!(actual.persistent_experience, row.persistent_experience);
            assert_eq!(actual.runtime_experience, 0);
        }
        next.reset(guard(&next)).unwrap();
        eprintln!("progression: destination reset complete at {:?}", started.elapsed());
        assert_eq!(next.backend().semantic_spell_carry().unwrap(), entry);
        assert_eq!(next.backend().transition_spell_carry().unwrap(), banked);
    }

    #[test]
    fn learned_spell_carry_survives_grounded_release_reclaim_and_next_entry() {
        use crate::FlightWorld;
        use crate::native_world::player_lifecycle_tests::{
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        };
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let source = generated.join("settlement-20261105-integration/owner-closed-v6/level1");
        let owner = crate::campaign::test_fixtures::installed_owner_cache(0);
        let definition = Arc::new(load_mc2_campaign_with_owner_cache(&source, &owner, &default_catalog().unwrap()).unwrap());
        let mut game = GameSession::open(&Mc2CampaignAdapter, definition, 7321,
            Mc2CampaignInputs::with_owner_cache(&source, &owner)).unwrap();
        let player = sim(&game).state.entity_index;
        let original = game.backend().semantic_spell_carry().unwrap();
        let held = [0_u8, 1].map(|family| {
            let row = spells::acquired_holder(sim(&game).shared_spells(), family)
                .expect("normal NightSpire starts with both learned held spells");
            assert_ne!(sim(&game).shared_spells().local_player().spell_enabled_flags[usize::from(family)], 0);
            sim(&game).source_arena().handle(row.index).unwrap()
        });
        assert!(original.acquired.contains(&SpellKind::Fireball));
        assert!(original.acquired.contains(&SpellKind::Possession));
        assert!(!original.acquired.contains(&SpellKind::Shield));
        let attacker = sim(&game).creature_runtime_census()
            .roots_of_kind(crate::level_definition::CreatureKind::Goat)
            .next().expect("an actual source Goat supplies the selected contact owner").handle;
        let mut position = sim(&game).state.position;
        position.z = sim(&game).canonical_terrain().ground_height(position)
            .wrapping_add(sim(&game).profile().ground_clearance);
        sim_mut(&mut game).set_entity_position(player, position).unwrap();
        // Declared arrived damage and a ground pose isolate the real human
        // fall/death/release producer. No life, action, holder or timer is set.
        for _ in 0..512 {
            if sim(&game).canonical_player_life_for_test() >= 0 {
                crate::native_world::area_damage::contact(
                    sim_mut(&mut game).source_arena_mut(), None, player,
                    u16::MAX, attacker.source_slot,
                ).unwrap();
            }
            step(&mut game);
            let state = sim(&game);
            if state.entities()[usize::from(player)].action == 3
                && state.shared_spells().local_player().enabled_spell_holders[1] == 1
            { break; }
        }
        assert!(sim(&game).canonical_player_life_for_test() < 0);
        assert_eq!(sim(&game).entities()[usize::from(player)].action, 3);
        for _ in 0..512 {
            if held.iter().all(|handle| sim(&game).source_arena().resolve(*handle).is_none()) { break; }
            step(&mut game);
        }
        assert!(held.iter().all(|handle| sim(&game).source_arena().resolve(*handle).is_none()),
            "the actual released holders expire and reclaim without shortened timers");
        for family in [0_u8, 1] {
            let shared = sim(&game).shared_spells();
            assert_eq!(shared.local_player().enabled_spell_holders[usize::from(family)], 1);
            assert_ne!(shared.local_player().spell_enabled_flags[usize::from(family)], 0);
            assert!(spells::acquired_holder(shared, family).is_none(),
                "learned knowledge must not make a missing physical holder available");
        }
        let before = game.backend().campaign.state_hash();
        let carried = game.backend().transition_spell_carry()
            .expect("source learned ownership survives a released nonzero A4 sentinel");
        assert_eq!(carried.acquired, original.acquired);
        assert_eq!(carried.selected, None, "a missing hand is not physically selected");
        assert!(!carried.acquired.contains(&SpellKind::Shield), "zero/zero/zero remains absent");
        assert_eq!(game.backend().campaign.state_hash(), before, "carry reads do not revive the source actor or its holders");
        let bytes = serde_json::to_vec(&carried).unwrap();
        let saved: Mc2SemanticSpellCarry = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved, carried);
        // This is a declared continuation boundary, not a fabricated victory.
        let destination = generated.join("mc-level2-vault-successor-closure-20261025");
        let destination_owner = crate::campaign::test_fixtures::installed_owner_cache(1);
        let definition = Arc::new(load_mc2_campaign_with_owner_cache(&destination, &destination_owner, &default_catalog().unwrap()).unwrap());
        let mut next = GameSession::open(&Mc2CampaignAdapter, definition, 7322,
            Mc2CampaignInputs::with_owner_cache(&destination, &destination_owner)).unwrap();
        next.backend_mut().apply_semantic_spell_carry(&saved).unwrap();
        for family in [0_u8, 1] {
            let shared = sim(&next).shared_spells();
            let row = spells::acquired_holder(shared, family).expect("real destination initialisation recreates a current learned holder");
            assert_eq!(row.source_spell_parent_entity_index(), sim(&next).state.entity_index);
            assert!(sim(&next).source_arena().handle(row.index).is_some());
        }
        let entry = next.backend().semantic_spell_carry().unwrap();
        assert_eq!(entry.acquired, carried.acquired);
        next.reset(next.identity().guard()).unwrap();
        assert_eq!(next.backend().semantic_spell_carry().unwrap(), entry);
    }

    #[test]
    fn spell_carry_repair_preserves_progression_through_two_entries_and_save_payload() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let open = |path: &str| {
            let root = generated.join(path);
            let definition =
                Arc::new(load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap());
            GameSession::open(
                &Mc2CampaignAdapter,
                definition,
                1,
                Mc2CampaignInputs::new(root),
            )
            .unwrap()
        };
        let mut simulation = open("level2-day-block32-campaign-v2");
        let learned = vec![
            SpellKind::Fireball,
            SpellKind::Shield,
            SpellKind::Invisibility,
            SpellKind::BeyondSight,
            SpellKind::Morph,
            SpellKind::Meteor,
        ];
        // Controlled progression input tests the real carry consumer; no
        // gameplay, pickup, or earned completion claim is made by this setup.
        let carry = Mc2SemanticSpellCarry {
            acquired: learned.clone(),
            selected: Some(SpellKind::BeyondSight),
            hand_marks: [0; 26],
            progression: vec![
                Mc2SemanticSpellProgress {
                    spell: SpellKind::Shield,
                    persistent_experience: 17,
                    runtime_experience: 450,
                    unlocked_tier: 1,
                    selected_tier: 1,
                },
                Mc2SemanticSpellProgress {
                    spell: SpellKind::BeyondSight,
                    persistent_experience: 20,
                    runtime_experience: 2000,
                    unlocked_tier: 2,
                    selected_tier: 2,
                },
            ],
        };
        simulation
            .backend_mut()
            .apply_semantic_spell_carry(&carry)
            .unwrap();
        let saved =
            serde_json::to_vec(&simulation.backend().initial_semantic_spell_carry().unwrap())
                .unwrap();
        let saved: Mc2SemanticSpellCarry = serde_json::from_slice(&saved).unwrap();
        let mut restored = open("level2-day-block32-campaign-v2");
        restored
            .backend_mut()
            .apply_semantic_spell_carry(&saved)
            .unwrap();
        assert_eq!(
            restored.backend().campaign.state_hash(),
            simulation.backend().campaign.state_hash()
        );
        let mut carry = simulation.backend().transition_spell_carry().unwrap();
        let resolver = Mc2RuntimePackageResolver::load(
            [
                "mc-bhq8-level1-collision-v5-night",
                "level2-day-block32-campaign-v2",
                "level3-day-block32-campaign-recipe-v2",
                "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
            ]
            .map(|path| Mc2CampaignInputs::new(generated.join(path))),
        )
        .unwrap();
        for path in [
            "level3-day-block32-campaign-recipe-v2",
            "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
        ] {
            let mut next = open(path);
            next.backend_mut()
                .apply_semantic_spell_carry(&carry)
                .unwrap();
            let installed = next.backend().semantic_spell_carry().unwrap();
            assert_eq!(installed.acquired.len(), learned.len());
            assert!(
                installed.acquired.iter().all(|kind| learned.contains(kind)),
                "continuation must not grant the destination's direct-entry StartingSpells"
            );
            let shared = next.backend().campaign.simulation().shared_spells();
            let player = shared.local_player();
            for kind in &learned {
                let family = mc2_spell_family(*kind).unwrap();
                assert!(
                    spells::acquired_holder(shared, family).is_some(),
                    "{kind:?}"
                );
                assert_eq!(player.family_selected_tiers[usize::from(family)], 0);
            }
            assert_eq!(player.persistent_spell_experience[6], 467);
            assert_eq!(player.persistent_spell_experience[12], 1080);
            assert_eq!(
                (
                    player.runtime_spell_experience[6],
                    player.runtime_spell_experience[12]
                ),
                (0, 0)
            );
            assert_eq!(
                (
                    player.spell_unlocked_levels[6],
                    player.spell_unlocked_levels[12]
                ),
                (1, 2)
            );
            let save = Mc2CampaignReplaySave::new(
                false,
                next.definition().as_ref().clone(),
                next.backend().initial_semantic_spell_carry().unwrap(),
                Vec::new(),
                Vec::new(),
                &next.backend().snapshot(),
            );
            let bytes = serde_json::to_vec(&save).unwrap();
            let mut runtime = crate::game_runtime::GameRuntime::title(910).unwrap();
            let title = runtime.identity();
            resolver
                .load_replay(&mut runtime, title.guard(), 911, &bytes)
                .unwrap();
            assert_eq!(
                runtime.session().unwrap().backend().snapshot(),
                next.backend().snapshot()
            );
            let saved_again = resolver.save_replay(&runtime).unwrap();
            let mut restored_runtime = crate::game_runtime::GameRuntime::title(912).unwrap();
            let title = restored_runtime.identity();
            resolver
                .load_replay(&mut restored_runtime, title.guard(), 913, &saved_again)
                .unwrap();
            assert_eq!(
                restored_runtime.session().unwrap().backend().snapshot(),
                next.backend().snapshot()
            );
            carry = next.backend().transition_spell_carry().unwrap();
        }
    }

    /// Optional controlled checkpoint immediately before the real final exit.
    /// The first 24 completions, encounter resources and player pose are
    /// declared controls; the defeated boss and objective are live results.
    pub(crate) fn capture_final_exit_world_for_test(
        campaign: &CampaignSession,
        final_package: &std::path::Path,
        final_cache: &std::path::Path,
    ) {
        if std::env::var_os("MC_FINAL_EXIT_WORLD_OUTPUT").is_none() { return; }
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState,
            GameRuntime, RuntimeTransitionError};

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_SECRET_RETURN_RESOURCES"));
        assert_eq!(resources.len(), 30);
        assert_eq!(std::fs::canonicalize(&resources[24]["package"]).unwrap(),
            std::fs::canonicalize(final_package).unwrap());
        assert_eq!(std::fs::canonicalize(&resources[24]["owner"]).unwrap(),
            std::fs::canonicalize(final_cache).unwrap());
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let entries = resolver.flow().entries();
        let first = resolver.package(entries[0].level_id()).unwrap();
        let final_level = entries[24].level_id().clone();
        let save = CampaignSaveState {
            definition: first.definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(final_level.clone()),
            completed_levels: entries[..24].iter().map(|entry| entry.level_id().clone()).collect(),
            level_statistics: Vec::new(),
        };
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(61930).unwrap();
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), save, Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow { message: "missing selected package".into() })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 61930).unwrap();
        assert!(runtime.session().unwrap().backend().initial_final_reward);
        runtime.session_mut().unwrap().backend_mut().campaign = campaign.clone();
        let expected = runtime.session().unwrap().backend().snapshot();
        let bytes = resolver.save_game_state(&runtime).expect("save defeated Uluth before its exit");
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(61931).unwrap();
        let guard = restored.identity().guard();
        resolver.load_game_state(&mut restored, guard, 61931, &bytes, None)
            .expect("cold restore of defeated Uluth world");
        assert_eq!(restored.session().unwrap().backend().snapshot(), expected);
        write_controlled_campaign_save("MC_FINAL_EXIT_WORLD_OUTPUT", &bytes);
    }

    /// Connect the paid Level 25 producer to the actual campaign resolver.
    /// The first 24 completions and the encounter's group/carry/pose are
    /// configured boundaries, not an earned campaign. The replay below
    /// reuses a clone of the same real result; it is not a second fight.
    pub(crate) fn assert_final_campaign_return_for_test(
        completed: CampaignSession,
        final_package: &std::path::Path,
        final_cache: &std::path::Path,
    ) {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState,
            CompletionDisposition, GameRuntime, RuntimeTransitionError};
        use crate::game_runtime::media::MediaCommand;

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let inputs = if std::env::var_os("MC_COMPLETED_RESULTS_SAVE_OUTPUT").is_some() {
            // The retained artifact is for the normal client, whose complete
            // installed graph includes five secret destinations.
            let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_SECRET_RETURN_RESOURCES"));
            assert_eq!(resources.len(), 30);
            assert_eq!(std::fs::canonicalize(&resources[24]["package"]).unwrap(),
                std::fs::canonicalize(final_package).unwrap());
            assert_eq!(std::fs::canonicalize(&resources[24]["owner"]).unwrap(),
                std::fs::canonicalize(final_cache).unwrap());
            resources.iter().map(|row|
                Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
            ).collect::<Vec<_>>()
        } else {
            let ordinary = std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES")
                .map(PathBuf::from).unwrap_or_else(|| generated.join("mc-bhq6-ordinary-20261025-zclu5fjj"));
            let mut inputs = (1..25).map(|level| Mc2CampaignInputs::new(ordinary.join(format!("level{level}"))))
                .collect::<Vec<_>>();
            inputs.push(Mc2CampaignInputs::with_owner_cache(final_package, final_cache));
            inputs
        };
        let resolver = Mc2RuntimePackageResolver::load(inputs).unwrap();
        let entries = resolver.flow().entries();
        assert_eq!(entries.len(), 25);
        let final_level = entries[24].level_id().clone();
        let first_level = entries[0].level_id().clone();
        let first = resolver.package(&first_level).unwrap();
        let final_binding = resolver.package(&final_level).unwrap();
        assert_eq!(final_binding.selection.internal_level, 24);
        let initial_frontier = entries[..24].iter().map(|entry| entry.level_id().clone()).collect();
        let save = CampaignSaveState {
            definition: first.definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(final_level.clone()),
            completed_levels: initial_frontier,
            level_statistics: Vec::new(),
        };
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(61926).unwrap();
        install_owner_return_media(&mut runtime);
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), save, Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow { message: "missing selected package".into() })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        let playing = resolver.open_pending(&mut runtime, loading.guard(), 61926).unwrap();
        assert!(runtime.session().unwrap().backend().initial_final_reward,
            "normal map entry installs source final flag 0x20");
        assert!(matches!(resolver.accept_transition(&mut runtime, playing.guard(), playing.session.as_ref().unwrap().guard()),
            Err(RuntimeTransitionError::CompletionNotReady)));
        let expected_stats = completed.simulation().completion_statistics();
        let player = completed.simulation().shared_spells().local_player();
        let runtime_xp = player.runtime_spell_experience;
        let is_cave = completed.simulation().canonical_terrain().map_type() == crate::native_world::MapType::Cave;
        let replay_result = completed.clone();
        runtime.session_mut().unwrap().backend_mut().campaign = completed;
        let playing = runtime.identity();
        let receipt = resolver.accept_transition(&mut runtime, playing.guard(), playing.session.as_ref().unwrap().guard()).unwrap();
        assert_eq!(receipt.disposition, CompletionDisposition::Results);
        assert_eq!(receipt.completion.statistics, Some(expected_stats.clone()));
        assert_eq!(runtime.played_cutscenes() & 0x20, 0x20);
        assert_eq!(runtime.identity().frontend_media.as_ref().unwrap().campaign_return.as_ref().unwrap().cutscene_id, Some(6));
        let pending = resolver.pending_spell_carries.lock().unwrap()[&61926].carry.clone();
        assert_eq!(pending.acquired.len(), 26);
        for family in 0..26 {
            let thresholds = crate::native_world::CampaignSpellState::source_spell_tier_thresholds_for_test(family).unwrap();
            let base = thresholds[2].wrapping_add(1);
            let runtime_xp = if family == 2 { runtime_xp[family].min(7) } else { runtime_xp[family] };
            let total = base.wrapping_add(runtime_xp);
            let tier = thresholds.iter().rposition(|threshold| total >= *threshold).unwrap_or(0) as i8;
            let bank = if family == 25 && !is_cave { base } else { total.min(thresholds[2]) };
            let kind = mc2_spell_kind_for_family(family as u8).unwrap();
            let progress = pending.progression.iter().find(|p| p.spell == kind).unwrap();
            assert_eq!((progress.persistent_experience, progress.runtime_experience, progress.unlocked_tier, progress.selected_tier),
                (bank, 0, tier, 0), "source 6E0D0/6D9C0 family {family}");
        }
        play_owner_return_clip(&mut runtime, "cut6", 259, Some("credits"));
        let view = runtime.identity().frontend_media.unwrap().campaign_return.unwrap();
        assert_eq!(view.credits.unwrap().lines, ["Designed By", "Bullfrog Productions Ltd"]);
        for (elapsed_us, input) in [(320_000, false), (0, true), (160_000, true), (0, true), (0, false)] {
            runtime.frontend_media_command(runtime.identity().guard(), MediaCommand::Frame { elapsed_us, input, escape: false }).unwrap();
            if input {
                assert!(runtime.campaign_return_active(), "credits acknowledgment must drain");
            }
        }
        assert!(!runtime.campaign_return_active());
        assert_eq!(runtime.identity().campaign_menu.as_ref().unwrap().phase, CampaignMenuPhase::Results);
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(61927).unwrap();
        install_owner_return_media(&mut restored);
        let restore_guard = restored.identity().guard();
        resolver.load_replay(&mut restored, restore_guard, 61927, &saved).unwrap();
        assert_eq!(restored.played_cutscenes() & 0x20, 0x20);
        let old_stats = restored.completed_level_statistics().to_vec();
        assert_eq!(old_stats.last().unwrap().statistics, expected_stats);
        let results = restored.identity();
        let map = resolver.campaign_menu_command(&mut restored, results.guard(), CampaignMenuCommand::DismissResults).unwrap();
        let map = resolver.campaign_menu_command(&mut restored, map.guard(), CampaignMenuCommand::SelectMission { level_id: final_level }).unwrap();
        let loading = resolver.campaign_menu_command(&mut restored, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut restored, loading.guard(), 61927).unwrap();
        assert_eq!(restored.session().unwrap().backend().campaign.simulation().mission_rewards(), crate::campaign::rewards::MissionRewards::Suppressed);
        let mut replay_result = replay_result;
        replay_result.simulation_mut().fixture_shared_spells_mut().set_mission_rewards(crate::campaign::rewards::MissionRewards::Suppressed);
        restored.session_mut().unwrap().backend_mut().campaign = replay_result;
        let replay_final_carry = restored.session().unwrap().backend().final_victory_spell_carry().unwrap();
        let replay = restored.identity();
        let receipt = resolver.accept_transition(&mut restored, replay.guard(), replay.session.as_ref().unwrap().guard()).unwrap();
        assert_eq!(receipt.disposition, CompletionDisposition::Results);
        assert_eq!(restored.identity().campaign_menu.as_ref().unwrap().phase, CampaignMenuPhase::Results);
        assert!(restored.campaign_return_active(), "final replay enters source credits");
        assert_eq!(restored.identity().frontend_media.as_ref().unwrap().campaign_return.as_ref().unwrap().cutscene_id, None,
            "already consumed CUT6 must not play again");
        restored.frontend_media_command(restored.identity().guard(), MediaCommand::Frame {
            elapsed_us: 0, input: false, escape: false,
        }).unwrap();
        assert!(restored.identity().frontend_media.as_ref().unwrap().campaign_return.as_ref().unwrap().credits.is_some());
        for (elapsed_us, input) in [(320_000, false), (0, true), (160_000, true), (0, false)] {
            restored.frontend_media_command(restored.identity().guard(), MediaCommand::Frame {
                elapsed_us, input, escape: false,
            }).unwrap();
        }
        assert!(!restored.campaign_return_active());
        assert_eq!(restored.played_cutscenes() & 0x20, 0x20);
        assert_eq!(restored.completed_level_statistics(), old_stats);
        assert_eq!(resolver.pending_spell_carries.lock().unwrap()[&61927].carry, replay_final_carry);
        let results = restored.identity();
        let map = resolver.campaign_menu_command(&mut restored, results.guard(), CampaignMenuCommand::DismissResults).unwrap();
        let map = resolver.campaign_menu_command(&mut restored, map.guard(), CampaignMenuCommand::SelectMission { level_id: first_level }).unwrap();
        let loading = resolver.campaign_menu_command(&mut restored, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut restored, loading.guard(), 61927).unwrap();
        let destination = restored.session().unwrap().backend().semantic_spell_carry().unwrap();
        assert_eq!(destination, replay_final_carry, "source final reward reaches the chosen destination");
        write_controlled_campaign_save("MC_COMPLETED_RESULTS_SAVE_OUTPUT", &saved);
    }

    pub(crate) fn install_owner_return_media(runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>) {
        use crate::game_runtime::media::MediaCommand;

        let root = std::env::var_os("MC_ENDING_MEDIA_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/mc2-campaign-media-cache-decoded"));
        let catalog = serde_json::from_reader(std::fs::File::open(root.join("media.json")).unwrap())
            .expect("decoded original campaign media catalog");
        runtime.frontend_media_command(runtime.identity().guard(), MediaCommand::Install {
            catalog, startup: false, audio_available: true,
        }).unwrap();
        runtime.frontend_media_command(runtime.identity().guard(), MediaCommand::Frame {
            elapsed_us: 50_000, input: false, escape: false,
        }).unwrap();
    }

    pub(crate) fn play_owner_return_clip(
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        clip: &str,
        frame_count: i32,
        stop_at: Option<&str>,
    ) {
        use crate::game_runtime::media::MediaCommand;

        let mut last_frame = -1;
        for _ in 0..2400 {
            runtime.frontend_media_command(runtime.identity().guard(), MediaCommand::Frame {
                elapsed_us: 50_000, input: false, escape: false,
            }).unwrap();
            let media = runtime.identity().frontend_media.expect("installed original media owner");
            assert!(media.error.is_none(), "{:?}", media.error);
            if media.active && media.clip_id == clip && media.frame_index > last_frame {
                assert_eq!(media.frame_index, last_frame + 1, "ordered {clip} frames");
                last_frame = media.frame_index;
            }
            let phase = media.campaign_return.as_ref().map(|state| state.phase);
            if phase == stop_at {
                assert_eq!(last_frame + 1, frame_count, "full {clip} ran before {stop_at:?}");
                return;
            }
        }
        panic!("{clip} did not reach {stop_at:?}");
    }

    pub(super) fn level_three_descriptor_fixture_path() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_PACKAGE_LEVEL3_V1").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf14-campaign-package-v1-a/qualified-level3")
            },
            PathBuf::from,
        )
    }
