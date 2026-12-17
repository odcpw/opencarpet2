    #[test]
    fn rejected_live_and_paused_frames_retain_pending_presentation_for_retry() {
        let path = level_one_descriptor_fixture_path();
        let definition = load_mc2_campaign(&path, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(definition), 919, Mc2CampaignInputs::new(&path),
        ).unwrap();

        // An invalid selector on a real live House reaches the source dispatcher.
        let simulation = session.backend_mut().campaign.simulation_mut();
        let house = simulation.ordinary().houses().iter()
            .find(|house| house.active && house.action == 52).unwrap().entity_index;
        simulation.fixture_ordinary_mut().house_mut(house).unwrap().action = u8::MAX;
        session.backend_mut().prepare_hud_frame(false);
        session.backend_mut().prepare_palette_frame([1; 3]);
        let hash = session.backend().campaign.state_hash();
        let operations = session.backend().replay_operations.len();
        let error = session.step(guard(&session), GameCommand::default()).unwrap_err();
        assert!(error.to_string().contains("unregistered UpdateEntities selector 10:255"), "{error}");
        assert_eq!(session.backend().campaign.state_hash(), hash);
        assert_eq!(session.backend().replay_operations.len(), operations);
        assert_eq!(session.backend().pending_hud_top_bar, Some(false));
        assert_eq!(session.backend().pending_palette_brightness, Some([1; 3]));
        session.backend_mut().campaign.simulation_mut()
            .fixture_ordinary_mut().house_mut(house).unwrap().action = 52;
        session.step(guard(&session), GameCommand::default()).unwrap();
        assert_eq!(session.backend().pending_hud_top_bar, None);
        assert_eq!(session.backend().pending_palette_brightness, None);
        assert_eq!(session.backend().hud_admission, Some(false));
        assert_eq!(session.backend().replay_operations.len(), operations + 1);
        assert_eq!(session.backend().campaign.simulation().field_palette().source_brightness(), Some(1));

        // The paused prefix can reject during objective evaluation, after it
        // has advanced the candidate RNG and presentation state.
        let runtime = &mut session.backend_mut().campaign.simulation_mut().session.state.live.core.runtime;
        let local = runtime.local_player_slot;
        runtime.local_player_slot = u8::MAX;
        session.backend_mut().prepare_hud_frame(true);
        session.backend_mut().prepare_palette_frame([2; 3]);
        let hash = session.backend().campaign.state_hash();
        let operations = session.backend().replay_operations.len();
        let error = session.advance_paused_frame_timed(guard(&session), 10, false).unwrap_err();
        assert!(error.to_string().contains("objective local player slot 255 is missing"), "{error}");
        assert_eq!(session.backend().campaign.state_hash(), hash);
        assert_eq!(session.backend().replay_operations.len(), operations);
        assert_eq!(session.backend().pending_hud_top_bar, Some(true));
        assert_eq!(session.backend().pending_palette_brightness, Some([2; 3]));
        session.backend_mut().campaign.simulation_mut().session.state.live.core.runtime.local_player_slot = local;
        session.advance_paused_frame_timed(guard(&session), 10, false).unwrap();
        assert_eq!(session.backend().pending_hud_top_bar, None);
        assert_eq!(session.backend().pending_palette_brightness, None);
        assert_eq!(session.backend().hud_admission, Some(true));
        assert_eq!(session.backend().replay_operations.len(), operations + 1);
        assert_eq!(session.backend().campaign.simulation().field_palette().source_brightness(), Some(2));
    }

    #[test]
    fn primary_visibility_history_roundtrips_and_replays_the_actual_source_input() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = std::env::var_os("MC_LEVEL25_PACKAGE").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("mc-bhq10-owner-v3-level25-20261029"));
        let cache = std::env::var_os("MC_LEVEL25_ENVIRONMENT").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("dragon-bee-20261105-integration/current-level25-environment"));
        let definition = load_mc2_campaign_with_owner_cache(&root, &cache, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(&Mc2CampaignAdapter, Arc::new(definition), 920,
            Mc2CampaignInputs::with_owner_cache(&root, &cache)).unwrap();
        session.step(guard(&session), GameCommand::default()).unwrap();
        // Prior encounter progression and player placement are explicit
        // controls. The receipt itself comes from the real owner renderer.
        let simulation = session.backend_mut().campaign.simulation_mut();
        simulation.activate_authored_group_prerequisite_for_test(29).unwrap();
        let boss = simulation.entities().iter().find(|row| row.active && (row.class, row.model) == (5, 10)).unwrap().index;
        let player = simulation.state.entity_index;
        let mut position = simulation.entities()[usize::from(boss)].position;
        crate::move_entity(&mut position, simulation.state.yaw.wrapping_add(1024) & 2047, 0, 2048);
        position.z = simulation.canonical_terrain().ground_height(position).wrapping_add(768);
        simulation.set_entity_position(player, position).unwrap();
        let assets = crate::day_indexed_frame::DayIndexedFrameAssets::load(cache).unwrap();
        for _ in 0..256 {
            session.step(guard(&session), GameCommand::default()).unwrap();
            let generation = session.identity().generation;
            let campaign = &session.backend().campaign;
            let frame = crate::day_indexed_frame::render_level2_day_indexed_frame(
                campaign.inspection(), campaign.simulation(), &assets, generation).unwrap();
            let before = campaign.clone();
            let history_before = session.backend().primary_visibility_changes.clone();
            session.backend_mut().acknowledge_primary_sprite_frame(&frame, generation).unwrap();
            if session.backend().primary_visibility_changes == history_before
                || session.backend().primary_visibility_changes.last().unwrap().identities.is_empty() { continue; }
            let expected = session.backend().campaign.state_hash();
            let mut save = Mc2CampaignReplaySave::new(false, session.definition().as_ref().clone(),
                session.backend().initial_semantic_spell_carry().unwrap(), Vec::new(),
                session.backend().replay_operations.clone(), &session.backend().snapshot());
            save.primary_visibility_changes = session.backend().primary_visibility_changes.clone();
            save.receipt_sha256 = save.compute_receipt_sha256();
            let decoded: Mc2CampaignReplaySave = serde_json::from_slice(&serde_json::to_vec(&save).unwrap()).unwrap();
            assert!(decoded.verify());
            let change = decoded.primary_visibility_changes.last().unwrap();
            assert_eq!(change.before_operation, session.backend().replay_operations.len());
            assert_eq!(change.tick, session.identity().tick);
            let backend = session.backend_mut();
            backend.campaign = before;
            backend.primary_visibility_changes = history_before;
            let before_hash = backend.campaign.state_hash();
            let mut stale = change.identities.clone();
            stale[0].1 = stale[0].1.wrapping_add(1);
            assert!(backend.apply_primary_visibility_change(change.tick, &stale, &change.animation_demands).is_err());
            assert_eq!(backend.campaign.state_hash(), before_hash);
            backend.apply_primary_visibility_change(change.tick, &change.identities, &change.animation_demands).unwrap();
            assert_eq!(backend.campaign.state_hash(), expected,
                "the replay consumer must reproduce the actual render input without rerendering or RNG");
            assert_eq!(backend.primary_visibility_changes, decoded.primary_visibility_changes);
            session.step(guard(&session), GameCommand::default()).unwrap();
            assert!(session.backend().campaign.events().iter().all(|event|
                !matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })));
            return;
        }
        panic!("ordinary boss primary rendering produced no retained replay input");
    }

    #[test]
    fn source_animation_demand_history_survives_real_cold_load_and_reset() {
        use crate::game_runtime::GameRuntime;
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = generated.join("level3-day-block32-campaign-recipe-v2");
        let cache = generated.join("mc-level3-environment-exit-20261025");
        let inputs = Mc2CampaignInputs::with_owner_cache(&root, &cache);
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(generated.join("mc-bhq8-level1-collision-v5-night")),
            Mc2CampaignInputs::new(descriptor_fixture_path()), inputs.clone(),
        ]).unwrap();
        let definition = load_mc2_campaign_with_owner_cache(&root, &cache, &default_catalog().unwrap()).unwrap();
        let mut session = GameSession::open(&Mc2CampaignAdapter, Arc::new(definition), 921, inputs).unwrap();
        let initial = session.backend().campaign.simulation().source_animations.clone();
        session.step(guard(&session), GameCommand::default()).unwrap();
        let assets = crate::day_indexed_frame::DayIndexedFrameAssets::load(&cache).unwrap();
        let generation = session.identity().generation;
        let campaign = &session.backend().campaign;
        let frame = crate::day_indexed_frame::render_level2_day_indexed_frame(
            campaign.inspection(), campaign.simulation(), &assets, generation).unwrap();
        session.backend_mut().acknowledge_primary_sprite_frame(&frame, generation).unwrap();
        // Configured ordered demand input to the real replay consumer. This
        // deliberately exercises an available but unresident owner group; it
        // is not a claim that the current camera naturally requested it.
        let selector = (0..504_u16).find(|&selector|
            assets.source_animation_catalog().unwrap().record(selector).unwrap().encoded_frame_count.is_some()
                && !session.backend().campaign.simulation()
                    .changing_source_animation_demands(&[selector]).unwrap().is_empty()).unwrap();
        let tick = session.identity().tick;
        session.backend_mut().apply_primary_visibility_change(tick, &[], &[selector]).unwrap();
        assert_ne!(session.backend().campaign.simulation().source_animations, initial);
        session.step(guard(&session), GameCommand::default()).unwrap();
        let tick = session.identity().tick;
        let backend = session.backend_mut();
        backend.apply_primary_visibility_change(tick, &[], &[selector]).unwrap();
        let demand_history = backend.primary_visibility_changes.clone();
        backend.apply_primary_visibility_change(tick, &[], &[selector]).unwrap();
        assert_eq!(backend.primary_visibility_changes, demand_history,
            "an already-resident selector requests one service per draw boundary");
        let mut save = Mc2CampaignReplaySave::new(false, session.definition().as_ref().clone(),
            session.backend().initial_semantic_spell_carry().unwrap(), Vec::new(),
            session.backend().replay_operations.clone(), &session.backend().snapshot());
        // Replay starts with no HUD admission; retain the same source input
        // that the public serializer records at the accepted frame boundary.
        save.hud_admission_changes = session.backend().hud_admission_changes.clone();
        save.initial_display_settings = crate::game_runtime::DisplaySettings::default().into();
        save.primary_visibility_changes = session.backend().primary_visibility_changes.clone();
        assert!(save.primary_visibility_changes.last().unwrap().animation_demands.contains(&selector));
        save.receipt_sha256 = save.compute_receipt_sha256();
        let bytes = serde_json::to_vec(&save).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(922).unwrap();
        let guard = runtime.identity().guard();
        resolver.load_replay(&mut runtime, guard, 923, &bytes).unwrap();
        let restored = runtime.session().unwrap();
        assert_eq!(restored.backend().snapshot(), session.backend().snapshot());
        assert_eq!(restored.backend().campaign.simulation().source_animations,
            session.backend().campaign.simulation().source_animations);
        assert_eq!(restored.backend().campaign.simulation().source_animation_clocks,
            session.backend().campaign.simulation().source_animation_clocks);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), bytes);
        let mut old = save;
        old.save_contract = "carpet-flight-mc2-campaign-replay-save/v6".into();
        old.receipt_sha256 = old.compute_receipt_sha256();
        assert!(!old.verify(), "a valid old receipt cannot invent missing demand history");
        let backend = runtime.session_mut().unwrap().backend_mut();
        backend.campaign.simulation_mut().reset();
        assert_eq!(backend.campaign.simulation().source_animations, initial);
    }

    #[test]
    fn generic_night_materials_open_semantic_session_without_claiming_audio() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = generated.join("mc-bhq8-level1-collision-v5-night");
        let cache = generated.join("mc-oi62-environment-level1-v2");
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign_with_owner_cache(&root, &cache, &catalog).unwrap();
        assert!(
            !definition
                .required_capabilities()
                .iter()
                .any(|requirement| { requirement.id.as_str() == "engine.audio.semantic_asset" })
        );
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition),
            11,
            Mc2CampaignInputs::with_owner_cache(&root, &cache),
        )
        .unwrap();
        let initial = session.snapshot();
        let next = session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(next.identity.tick, initial.identity.tick + 1);

        let error = load_mc2_campaign_with_owner_cache(
            &root,
            generated.join("mc-oi62-environment-level25-v2"),
            &catalog,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("environment cache does not match")
        );

        let legacy = load_mc2_campaign_with_owner_cache(
            &root,
            generated.join("mc2-level1-night-cache-v2"),
            &catalog,
        )
        .unwrap();
        assert!(
            legacy
                .required_capabilities()
                .iter()
                .any(|requirement| { requirement.id.as_str() == "engine.audio.semantic_asset" })
        );
    }

    #[test]
    fn loading_artwork_profile_uses_source_internal_identity() {
        for (internal_level, expected) in [
            (24, "ordinary"),
            (25, "secret"),
            (49, "secret"),
            (50, "ordinary"),
        ] {
            assert_eq!(
                loading_artwork_profile(CampaignSelection {
                    external_level: internal_level + 1,
                    internal_level,
                    map_type_id: 0,
                }),
                expected
            );
        }
    }

    #[test]
    fn actual_v7_secret_parent_volcano_hint_preference_replays_at_source_boundary() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime, RuntimeMode};
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};
        use crate::campaign::journal::CampaignEffect;

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_SECRET_RETURN_RESOURCES"));
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let path = std::env::var_os("MC_HELP_V7_SAVE").map(PathBuf::from).unwrap_or_else(||
            generated.join("continuity-20261115/installed-parent-hud-5/parent-entry-save.mcs"));
        let old_bytes = fs::read(path).expect("actual retained v7 secret-parent save");
        let old: Mc2CampaignReplaySave = serde_json::from_slice(&old_bytes).unwrap();
        assert_eq!(old.save_contract, PRE_HELP_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);
        assert!(old.help_preference_changes.is_empty() && old.verify());
        assert_eq!(old.expected_tick, 21);
        let map_path = generated.join("continuity-20261115/controlled-secret-map.mcs");
        let map_bytes = fs::read(map_path).expect("actual retained completed-secret map save");
        let open_parent = |id| {
            let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(id).unwrap();
            let title = runtime.identity();
            let map = resolver.load_replay(&mut runtime, title.guard(), id, &map_bytes).unwrap();
            let loading = resolver.campaign_menu_command(
                &mut runtime, map.guard(), CampaignMenuCommand::StartMission,
            ).unwrap();
            let playing = resolver.open_pending(&mut runtime, loading.guard(), id).unwrap();
            assert_eq!(playing.mode, RuntimeMode::Playing);
            assert_eq!(runtime.session().unwrap().backend().campaign.definition().identity,
                CampaignSelection::ordinary(20).unwrap());
            runtime
        };
        let live = open_parent(8838);
        let live_identity = live.identity();
        let live_before = resolver.save_replay(&live).unwrap();
        let mut invalid_v7 = old.clone();
        invalid_v7.help_preference_changes.push(Mc2HelpPreferenceChange { before_operation: 0, enabled: true });
        invalid_v7.receipt_sha256 = invalid_v7.compute_receipt_sha256();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(8839).unwrap();
        let before = rejected.identity();
        assert!(resolver.load_replay(&mut rejected, before.guard(), 8839,
            &serde_json::to_vec(&invalid_v7).unwrap()).is_err());
        assert_eq!(rejected.identity(), before);
        let error = resolver.load_replay(&mut rejected, before.guard(), 8839, &old_bytes)
            .expect_err("the authentic late-level v7 packet must reject its old clock receipt");
        assert!(error.to_string().contains("replayed campaign state does not match the saved receipts"),
            "the old packet must reach receipt verification: {error}");
        assert_eq!(rejected.identity(), before);
        assert_eq!(live.identity(), live_identity);
        assert_eq!(resolver.save_replay(&live).unwrap(), live_before);

        for enabled in [false, true] {
            let id = if enabled { 8842 } else { 8841 };
            let mut runtime = open_parent(id);
            runtime.session_mut().unwrap().backend_mut().hydrate_fresh_help_preference(enabled);
            let session = runtime.session_mut().unwrap();
            let features = session.backend().campaign.simulation().mission().authored_features();
            assert_eq!((features[25].kind, features[25].subtype, features[25].activation_group), (11, 31, 8));
            assert!(features.iter().filter(|row| row.kind == 11 && row.subtype == 31)
                .all(|row| row.activation_group != 0));
            for _ in 0..10 {
                assert!(session.backend().campaign.simulation().world_objects().authored_switch_producers()
                    .iter().all(|row| !row.active || row.model != 31),
                    "no secret-announcement switch is present during source20 opening admission");
                session.step(guard(session), GameCommand::default()).unwrap();
            }
            let assignment_cursor = session.backend().campaign.effect_cursor();
            session.step(guard(session), GameCommand {
                assign_spell: Some(SpellAssignment {
                    spell_id: SemanticId::parse("spell.volcano").unwrap(),
                    tier: 0, hand: SpellAssignmentHand::Left, holder_actor: None,
                }), ..GameCommand::default()
            }).unwrap();
            let assignment = session.backend().campaign.effects_after(assignment_cursor, usize::MAX).unwrap();
            let close = assignment.records.iter().position(|record| matches!(record.effect,
                CampaignEffect::Flight(FlightEvent::CloseHelpPopup)));
            let assignment_sound = assignment.records.iter().position(|record| matches!(record.effect,
                CampaignEffect::Flight(FlightEvent::PrepareSound { sound_id: 14, .. })));
            assert_eq!(close.is_some(), enabled);
            assert!(assignment_sound.is_some());
            if let Some(close) = close { assert!(assignment_sound.unwrap() < close); }
            let hud = session.backend().campaign.simulation().day_hud_for(
                CampaignSelection::ordinary(20).unwrap()).unwrap();
            assert_eq!(hud.left.model, 18);
            assert!(hud.left.caster_mana < hud.left.max_mana && hud.left.help_unavailable);
            let cursor = session.backend().campaign.effect_cursor();
            session.step(guard(session), GameCommand { cast_left: true, ..GameCommand::default() }).unwrap();
            let page = session.backend().campaign.effects_after(cursor, usize::MAX).unwrap();
            let hint = page.records.iter().position(|record| matches!(record.effect,
                CampaignEffect::Flight(FlightEvent::ShowHelpHint { hint_index: 41, state: 6 })));
            let sound = page.records.iter().position(|record| matches!(record.effect,
                CampaignEffect::Flight(FlightEvent::PrepareSound { sound_id: 29, .. })));
            assert_eq!(hint.is_some(), enabled);
            assert!(sound.is_some());
            if let Some(hint) = hint { assert!(hint < sound.unwrap()); }
            let backend = session.backend_mut();
            backend.set_help_enabled(!enabled);
            backend.set_help_enabled(enabled);
            let expected = backend.snapshot();
            let saved = resolver.save_replay(&runtime).unwrap();
            let packet: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
            assert_eq!(packet.save_contract, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);
            let mut invalid = packet.clone();
            invalid.help_preference_changes.last_mut().unwrap().before_operation = invalid.operations.len() + 1;
            invalid.receipt_sha256 = invalid.compute_receipt_sha256();
            let before = rejected.identity();
            assert!(resolver.load_replay(&mut rejected, before.guard(), 8839,
                &serde_json::to_vec(&invalid).unwrap()).is_err());
            assert_eq!(rejected.identity(), before);
            assert_eq!(live.identity(), live_identity);
            assert_eq!(resolver.save_replay(&live).unwrap(), live_before);
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(id + 10).unwrap();
            let title = cold.identity();
            resolver.load_replay(&mut cold, title.guard(), id + 10, &saved).unwrap();
            assert_eq!(cold.session().unwrap().backend().snapshot(), expected);
            assert_eq!(cold.session().unwrap().backend().help_enabled(), enabled);
            assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        }
    }

    #[test]
    fn source_top_status_admission_replays_current_frames_after_verified_v9_prefix() {
        use crate::game_runtime::GameRuntime;
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8917).unwrap();
        let title = runtime.identity();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8917).unwrap();
        runtime.advance_player_with_preferences(runtime.session().unwrap().identity().guard(), GameCommand::default()).unwrap();
        let identity = runtime.identity();
        let nested = runtime.session().unwrap().identity().guard();
        let saved = resolver.save_replay(&runtime).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
        assert_eq!(packet.hud_admission_changes, vec![Mc2HudAdmissionChange { before_operation: 0, top_bar: true }]);
        for _ in 0..3 {
            let backend = runtime.session().unwrap().backend();
            assert_eq!(backend.snapshot().source_top_status, backend.render_observation().source_top_status);
        }
        assert_eq!(resolver.save_replay(&runtime).unwrap(), saved);
        assert_eq!(runtime.identity(), identity);
        let mut stale = nested;
        stale.generation += 1;
        assert!(runtime.advance_player_with_preferences(stale, GameCommand::default()).is_err());
        assert_eq!(resolver.save_replay(&runtime).unwrap(), saved,
            "rejected input cannot prepare or publish a HUD policy boundary");
        runtime.toggle_icons_and_map(identity.guard(), nested).unwrap();
        runtime.advance_player_with_preferences(nested, GameCommand::default()).unwrap();
        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        let nested = runtime.session().unwrap().identity().guard();
        runtime.paused_frame(paused.guard(), nested).unwrap();
        let saved = resolver.save_replay(&runtime).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
        assert_eq!(packet.hud_admission_changes.iter().map(|row| row.top_bar).collect::<Vec<_>>(), [true, false]);
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8918).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8918, &saved).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), runtime.session().unwrap().backend().snapshot());
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        for invalid in [
            Mc2HudAdmissionChange { before_operation: packet.operations.len(), top_bar: true },
            Mc2HudAdmissionChange { before_operation: 0, top_bar: false },
        ] {
            let mut bad = packet.clone();
            bad.hud_admission_changes.push(invalid);
            bad.receipt_sha256 = bad.compute_receipt_sha256();
            let before = cold.identity();
            assert!(resolver.load_replay(&mut cold, before.guard(), 8918, &serde_json::to_vec(&bad).unwrap()).is_err());
            assert_eq!(cold.identity(), before);
            assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        }

        // Authentic released875c writer: unchanged actual fresh-Pav v8 input,
        // one real paused frame, then a v9 save. No retagged fixture/history.
        let generated = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"), PathBuf::from,
        ).join("generated");
        let resource_override = std::env::var_os("MC_SECRET_RETURN_RESOURCES").map(PathBuf::from)
            .or_else(|| std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT")
                .map(|_| generated.join("campaign-original-environments/installed-campaign-resources.json")));
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs_from_path(resource_override);
        let full = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let path = std::env::var_os("MC_TOP_STATUS_V9_SAVE").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("top-status-20261116/released-v9-after-paused-frame.mcs"));
        let old_bytes = fs::read(path).expect("genuine released v9 receipt");
        let old: Mc2CampaignReplaySave = serde_json::from_slice(&old_bytes).unwrap();
        assert_eq!(old.save_contract, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);
        assert!(old.hud_admission_changes.is_empty() && old.verify());
        let mut migrated = GameRuntime::<Mc2CampaignBackend>::title(8919).unwrap();
        let title = migrated.identity();
        full.load_replay(&mut migrated, title.guard(), 8919, &old_bytes).unwrap();
        let initial = migrated.session().unwrap().backend().snapshot();
        let unchanged = full.save_replay(&migrated).unwrap();
        let verified: Mc2CampaignReplaySave = serde_json::from_slice(&unchanged).unwrap();
        assert_eq!(verified.expected_state_hash, old.expected_state_hash);
        assert_eq!(verified.expected_tick, old.expected_tick);
        assert_eq!(verified.expected_terrain_hash, old.expected_terrain_hash);
        assert_eq!(verified.expected_effect_head, old.expected_effect_head);
        assert_eq!(verified.expected_effect_journal_sha256, old.expected_effect_journal_sha256);
        assert!(verified.hud_admission_changes.is_empty());
        let outer = migrated.identity();
        let nested = migrated.session().unwrap().identity().guard();
        migrated.paused_frame(outer.guard(), nested).unwrap();
        let updated = full.save_replay(&migrated).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&updated).unwrap();
        assert_eq!(packet.hud_admission_changes,
            vec![Mc2HudAdmissionChange { before_operation: old.operations.len(), top_bar: outer.display_settings.top_bar }]);
        assert_eq!(migrated.session().unwrap().backend().snapshot().tick, initial.tick);
        let mut replay = GameRuntime::<Mc2CampaignBackend>::title(8920).unwrap();
        let title = replay.identity();
        full.load_replay(&mut replay, title.guard(), 8920, &updated).unwrap();
        assert_eq!(replay.session().unwrap().backend().snapshot(), migrated.session().unwrap().backend().snapshot());
        assert_eq!(full.save_replay(&replay).unwrap(), updated,
            "old prefix stays historical; only the recorded accepted boundary uses source HUD admission");
    }

    #[test]
    fn runtime_hand_selection_flash_follows_source_passes_and_replays_global_lifetime() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime};
        use crate::game_session::{SpellAssignment, SpellAssignmentHand, SpellMark, SpellMarkHand};
        fn assignment(hand: SpellAssignmentHand) -> GameCommand {
            GameCommand { assign_spell: Some(SpellAssignment {
                spell_id: SemanticId::parse("spell.fireball").unwrap(), tier: 0,
                hand, holder_actor: None,
            }), ..Default::default() }
        }
        fn step(runtime: &mut GameRuntime<Mc2CampaignBackend>, command: GameCommand) {
            let session = runtime.session_mut().unwrap();
            session.step(guard(session), command).unwrap();
        }
        fn ticks(runtime: &GameRuntime<Mc2CampaignBackend>) -> [u8; 2] {
            let backend = runtime.session().unwrap().backend();
            let full = backend.snapshot();
            let render = backend.render_observation();
            assert_eq!(full.player_hand_selection_flash_ticks, render.player_hand_selection_flash_ticks);
            assert_eq!(serde_json::to_value(render).unwrap()["player_hand_selection_flash_ticks"],
                serde_json::json!(full.player_hand_selection_flash_ticks));
            full.player_hand_selection_flash_ticks
        }
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8897).unwrap();
        let title = runtime.identity();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8897).unwrap();
        assert_eq!(ticks(&runtime), [0, 0]);
        assert!(runtime.session().unwrap().backend().snapshot().player_spells.iter()
            .any(|row| row.id.as_str() == "spell.fireball" && row.acquired));
        step(&mut runtime, assignment(SpellAssignmentHand::Left));
        assert_eq!(ticks(&runtime), [8, 0], "assignment follows this pass's decrement");
        step(&mut runtime, GameCommand::default());
        assert_eq!(ticks(&runtime), [7, 0]);
        step(&mut runtime, assignment(SpellAssignmentHand::Left));
        assert_eq!(ticks(&runtime), [8, 0], "accepted same-value assignment retriggers");
        step(&mut runtime, assignment(SpellAssignmentHand::Right));
        assert_eq!(ticks(&runtime), [7, 8]);
        step(&mut runtime, GameCommand { select_spell: Some(SemanticId::parse("spell.fireball").unwrap()), ..Default::default() });
        assert_eq!(ticks(&runtime), [6, 7], "selection preview does not assign a hand");
        step(&mut runtime, GameCommand { mark_spell: Some(SpellMark {
            spell_id: SemanticId::parse("spell.fireball").unwrap(), hand: SpellMarkHand::Left, holder_actor: None,
        }), ..Default::default() });
        assert_eq!(ticks(&runtime), [5, 6], "mark sound14 does not retrigger");
        let before = resolver.save_replay(&runtime).unwrap();
        let session = runtime.session_mut().unwrap();
        let mut invalid = assignment(SpellAssignmentHand::Left);
        invalid.assign_spell.as_mut().unwrap().spell_id = SemanticId::parse("spell.volcano").unwrap();
        assert!(session.step(guard(session), invalid).is_err());
        assert_eq!(resolver.save_replay(&runtime).unwrap(), before, "rejected assignment is atomic");
        for _ in 0..3 { assert_eq!(ticks(&runtime), [5, 6]); }
        assert_eq!(resolver.save_replay(&runtime).unwrap(), before, "queries do not clock source globals");
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8898).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8898, &before).unwrap();
        assert_eq!(ticks(&cold), [5, 6]);
        assert_eq!(resolver.save_replay(&cold).unwrap(), before);
        let paused = cold.pause(cold.identity().guard()).unwrap();
        let nested = cold.session().unwrap().identity().guard();
        for pass in 1u8..=8 {
            cold.paused_frame(paused.guard(), nested).unwrap();
            assert_eq!(ticks(&cold), [5u8.saturating_sub(pass), 6u8.saturating_sub(pass)]);
            assert_eq!(cold.identity(), paused, "paused PlayerEvents does not advance flight tick");
        }
        cold.resume(cold.identity().guard()).unwrap();
        step(&mut cold, assignment(SpellAssignmentHand::Left));
        for remaining in (0..8).rev() {
            step(&mut cold, GameCommand::default());
            assert_eq!(ticks(&cold), [remaining, 0]);
        }
        step(&mut cold, assignment(SpellAssignmentHand::Right));
        let session = cold.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert_eq!(ticks(&cold), [0, 8], "retry retains source process globals");
        let reset_bytes = resolver.save_replay(&cold).unwrap();
        let mut reset_cold = GameRuntime::<Mc2CampaignBackend>::title(8899).unwrap();
        let title = reset_cold.identity();
        resolver.load_replay(&mut reset_cold, title.guard(), 8899, &reset_bytes).unwrap();
        assert_eq!(ticks(&reset_cold), [0, 8]);
        assert_eq!(resolver.save_replay(&reset_cold).unwrap(), reset_bytes);
        let outer = cold.identity().guard();
        let nested = cold.session().unwrap().identity().guard();
        resolver.close_to_title(&mut cold, outer, nested).unwrap();
        let map_bytes = resolver.save_replay(&cold).unwrap();
        let receiver = cold.identity();
        let shared = resolver.source_process_context(&cold).unwrap();
        let mut bad: Mc2CampaignReplaySave = serde_json::from_slice(&before).unwrap();
        bad.expected_state_hash ^= 1;
        bad.receipt_sha256 = bad.compute_receipt_sha256();
        assert!(resolver.load_replay_with_source_context(&mut cold, receiver.guard(), 8898,
            &serde_json::to_vec(&bad).unwrap(), shared).is_err());
        assert_eq!(cold.identity(), receiver);
        assert_eq!(resolver.save_replay(&cold).unwrap(), map_bytes,
            "failed saved receipt cannot replace warm receiver globals");
        resolver.load_replay_with_source_context(&mut cold, receiver.guard(), 8898, &before, shared).unwrap();
        assert_eq!(ticks(&cold), [0, 8], "warm SLEV retains receiver pair after verifying saved[5,6]");
        let warm_bytes = resolver.save_replay(&cold).unwrap();
        let warm: Mc2CampaignReplaySave = serde_json::from_slice(&warm_bytes).unwrap();
        assert_eq!(warm.global_context_changes.last().unwrap().hand_selection_flash_ticks, Some([0, 8]));
        let mut warm_cold = GameRuntime::<Mc2CampaignBackend>::title(8901).unwrap();
        let title = warm_cold.identity();
        resolver.load_replay(&mut warm_cold, title.guard(), 8901, &warm_bytes).unwrap();
        assert_eq!(ticks(&warm_cold), [0, 8]);
        assert_eq!(resolver.save_replay(&warm_cold).unwrap(), warm_bytes,
            "the accepted warm change is replayed at its actual operation boundary");
        let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8900).unwrap();
        let title = map_cold.identity();
        let map = resolver.load_replay(&mut map_cold, title.guard(), 8900, &map_bytes).unwrap();
        assert_eq!(resolver.save_replay(&map_cold).unwrap(), map_bytes);
        let loading = resolver.campaign_menu_command(&mut map_cold, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut map_cold, loading.guard(), 8900).unwrap();
        assert_eq!(ticks(&map_cold), [0, 8], "new mission owner retains process globals");
        step(&mut map_cold, GameCommand::default());
        assert_eq!(ticks(&map_cold), [0, 7]);

        // Explicit historical-engine control, not a captured old save: run
        // real assignments with the published v8 producer policy, then encode
        // its unchanged receipt. Migration cannot reinterpret those commands.
        let mut historical = GameRuntime::<Mc2CampaignBackend>::title(8902).unwrap();
        let title = historical.identity();
        let loading = resolver.new_game(&mut historical, title.guard()).unwrap();
        resolver.open_pending(&mut historical, loading.guard(), 8902).unwrap();
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_historical_hand_selection_flash(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_goat_audio(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_wind_audio(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_building_audio(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_economy_audio(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_possession_audio(true);
        historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .set_replay_legacy_spell_pickup(true);
        historical.session_mut().unwrap().backend_mut().hud_admission = None;
        step(&mut historical, assignment(SpellAssignmentHand::Left));
        step(&mut historical, GameCommand::default());
        assert_eq!(ticks(&historical), [0, 0]);
        let mut old: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&historical).unwrap()).unwrap();
        old.save_contract = PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT.to_owned();
        old.goat_audio_start_operation = None;
        old.wind_audio_start_operation = None;
        old.building_audio_start_operation = None;
        old.switch_occupancy_start_operation = None;
        old.worm_body_health_start_operation = None;
        old.economy_audio_start_operation = None;
        old.possession_audio_start_operation = None;
        old.source_results_start_operation = None;
        old.spell_pickup_source_start_operation = None;
        old.objective_result_start_operation = None;
        old.authored_effect_tiers_start_operation = None;
        old.recovery_admission_start_operation = None;
        old.castle_revival_music_start_operation = None;
        old.cave_physics_start_operation = None;
        old.cave_flight_clearance_start_operation = None;
        old.castle_economy_history = None;
        old.receipt_sha256 = old.compute_receipt_sha256();
        assert!(old.verify());
        let old_bytes = serde_json::to_vec(&old).unwrap();
        let mut injected_audio = old.clone();
        injected_audio.goat_audio_start_operation = Some(0);
        injected_audio.receipt_sha256 = injected_audio.compute_receipt_sha256();
        assert!(!injected_audio.verify(), "v8 cannot declare a new Goat audio history");
        let mut injected_wind = old.clone();
        injected_wind.wind_audio_start_operation = Some(0);
        injected_wind.receipt_sha256 = injected_wind.compute_receipt_sha256();
        assert!(!injected_wind.verify(), "v8 cannot declare a new Wind audio history");
        let mut injected = old.clone();
        injected.global_context_changes.push(Mc2GlobalContextChange {
            before_operation: injected.operations.len(), context: GlobalSpecialState::default(),
            hand_selection_flash_ticks: Some([8, 0]),
            source_speed_index: None,
            speed_action: None,
        });
        injected.receipt_sha256 = injected.compute_receipt_sha256();
        assert!(!injected.verify(), "a rehashed v8 envelope cannot invent a new hand-flash history");
        let mut migrated = GameRuntime::<Mc2CampaignBackend>::title(8903).unwrap();
        let title = migrated.identity();
        resolver.load_replay(&mut migrated, title.guard(), 8903, &old_bytes).unwrap();
        assert_eq!(migrated.session().unwrap().backend().snapshot(), historical.session().unwrap().backend().snapshot());
        let migrated_bytes = resolver.save_replay(&migrated).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&migrated_bytes).unwrap();
        assert_eq!(packet.save_contract, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);
        assert_eq!(packet.operations, old.operations);
        assert_eq!(packet.expected_state_hash, old.expected_state_hash);
        assert_eq!(packet.hand_selection_flash_start_operation, Some(old.operations.len()));
        step(&mut migrated, assignment(SpellAssignmentHand::Left));
        assert_eq!(ticks(&migrated), [8, 0], "only new accepted input activates new source behavior");
        let current = resolver.save_replay(&migrated).unwrap();
        let mut replay = GameRuntime::<Mc2CampaignBackend>::title(8904).unwrap();
        let title = replay.identity();
        resolver.load_replay(&mut replay, title.guard(), 8904, &current).unwrap();
        assert_eq!(ticks(&replay), [8, 0]);
        assert_eq!(resolver.save_replay(&replay).unwrap(), current);
        let mut bad: Mc2CampaignReplaySave = serde_json::from_slice(&current).unwrap();
        bad.hand_selection_flash_start_operation = Some(bad.operations.len() + 1);
        bad.receipt_sha256 = bad.compute_receipt_sha256();
        let mut refused = GameRuntime::<Mc2CampaignBackend>::title(8905).unwrap();
        let title = refused.identity();
        assert!(resolver.load_replay(&mut refused, title.guard(), 8905, &serde_json::to_vec(&bad).unwrap()).is_err());
        assert_eq!(refused.identity(), title);

        // Authentic pre-feature v8 input, retained byte-for-byte from the
        // real controlled Jaleen constructor/return path (not earned gameplay).
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_SECRET_RETURN_RESOURCES"));
        let full_resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let path = std::env::var_os("MC_HAND_FLASH_V8_SAVE").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("secret-announcement-20261115/fresh-pav-3.mcs"));
        let actual_bytes = fs::read(&path).unwrap();
        let actual: Mc2CampaignReplaySave = serde_json::from_slice(&actual_bytes).unwrap();
        assert_eq!(actual.save_contract, PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);
        assert!(actual.verify());
        let mut actual_cold = GameRuntime::<Mc2CampaignBackend>::title(8906).unwrap();
        let title = actual_cold.identity();
        full_resolver.load_replay(&mut actual_cold, title.guard(), 8906, &actual_bytes).unwrap();
        let snapshot = actual_cold.session().unwrap().backend().snapshot();
        assert_eq!((snapshot.tick, snapshot.state_hash, snapshot.terrain_hash, snapshot.effect_head,
            &snapshot.effect_journal_sha256), (actual.expected_tick, actual.expected_state_hash,
            actual.expected_terrain_hash, actual.expected_effect_head, &actual.expected_effect_journal_sha256));
        assert_eq!(ticks(&actual_cold), [0, 0]);
        assert_eq!(fs::read(path).unwrap(), actual_bytes, "historical input is never rewritten");
    }

    #[test]
    #[ignore = "requires retained earned NightSpire exit and installed owner packages"]
    fn earned_night_exit_replay_retains_historical_economy_audio_and_resumes() {
        use crate::game_runtime::GameRuntime;
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(None);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let path = std::env::var_os("MC_NIGHT_SPIRE_EXIT_TRACE").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("night-day-music-replacement-20261118/current-night-exit-entry.mcs"));
        let bytes = fs::read(&path).unwrap();
        let old: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        assert!(old.verify());
        assert_eq!(old.economy_audio_start_operation, None);
        assert_eq!(old.possession_audio_start_operation, None);
        let load = |id, payload: &[u8]| {
            let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(id).unwrap();
            let guard = runtime.identity().guard();
            resolver.load_replay(&mut runtime, guard, id, payload).unwrap();
            runtime
        };
        let mut runtime = load(8911, &bytes);
        let snapshot = runtime.session().unwrap().backend().snapshot();
        assert_eq!((snapshot.tick, snapshot.state_hash, snapshot.terrain_hash, snapshot.effect_head,
            &snapshot.effect_journal_sha256), (old.expected_tick, old.expected_state_hash,
            old.expected_terrain_hash, old.expected_effect_head, &old.expected_effect_journal_sha256));
        let session = runtime.session_mut().unwrap();
        session.step(session.identity().guard(), GameCommand::default()).unwrap();
        let continued = resolver.save_replay(&runtime).unwrap();
        let current: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        assert_eq!(current.economy_audio_start_operation, Some(old.operations.len()));
        assert_eq!(current.possession_audio_start_operation, Some(old.operations.len()));
        assert_eq!(&current.operations[..old.operations.len()], old.operations.as_slice());
        let cold = load(8912, &continued);
        assert_eq!(cold.session().unwrap().backend().snapshot(), runtime.session().unwrap().backend().snapshot());
        assert_eq!(resolver.save_replay(&cold).unwrap(), continued);
        assert_eq!(fs::read(path).unwrap(), bytes, "the earned input is never rewritten");
    }

    #[test]
    #[ignore = "requires retained pre-marker SDL flight and installed owner packages"]
    fn unmarked_post_bridge_sdl_flight_keeps_its_full_audio_history() {
        use crate::game_runtime::GameRuntime;
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(None);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let path = std::env::var_os("MC_POST_BRIDGE_SLOT").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("astra-20261129/earned-exit-check/postbridge/unmarked-d8ca-slot.json"));
        let slot: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let bytes = slot["replay"].as_str().unwrap().as_bytes();
        let old: Mc2CampaignReplaySave = serde_json::from_slice(bytes).unwrap();
        assert!(old.verify() && old.paused);
        assert_eq!((old.economy_audio_start_operation, old.possession_audio_start_operation), (None, None));
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8913).unwrap();
        let guard = runtime.identity().guard();
        resolver.load_replay(&mut runtime, guard, 8913, bytes).unwrap();
        let actual = runtime.session().unwrap().backend().snapshot();
        assert_eq!((actual.tick, actual.state_hash, actual.terrain_hash, actual.effect_head,
            &actual.effect_journal_sha256), (old.expected_tick, old.expected_state_hash,
            old.expected_terrain_hash, old.expected_effect_head, &old.expected_effect_journal_sha256));
        let continued = resolver.save_replay(&runtime).unwrap();
        let current: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        assert_eq!((current.economy_audio_start_operation, current.possession_audio_start_operation),
            (Some(0), Some(0)));
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8914).unwrap();
        let guard = cold.identity().guard();
        resolver.load_replay(&mut cold, guard, 8914, &continued).unwrap();
        assert_eq!(cold.session().unwrap().backend().snapshot(), actual);
    }

    #[test]
    #[ignore = "requires the original-native qualified NightSpire prefix"]
    fn controlled_intermediate_audio_prefix_selects_the_matching_replay_policy() {
        use crate::game_runtime::GameRuntime;
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(None);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let prefix = fs::read(generated.join("astra-20261129/earned-exit-check/prefix-536-qualified.mcs")).unwrap();
        let original: Mc2CampaignReplaySave = serde_json::from_slice(&prefix).unwrap();
        assert!(original.verify());
        assert_eq!(original.operations.len(), 536);
        let input: Mc2CampaignReplaySave = serde_json::from_slice(&fs::read(
            generated.join("night-objective-boundaries-20261118-1pf9u4iq/objective-5.mcs")
        ).unwrap()).unwrap();
        assert_eq!(&input.operations[..536], original.operations.as_slice());
        let open = |id| {
            let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(id).unwrap();
            let guard = runtime.identity().guard();
            resolver.load_replay(&mut runtime, guard, id, &prefix).unwrap();
            runtime
        };
        let mut old = open(8915);
        let mut middle = open(8916);
        for (runtime, oldest) in [(&mut old, true), (&mut middle, false)] {
            let backend = runtime.session_mut().unwrap().backend_mut();
            let simulation = backend.campaign.simulation_mut();
            // Controlled policy history after a genuine, exact source prefix:
            // both cases predate the bridge; only the older case predates f0.
            simulation.set_replay_legacy_building_audio(true);
            simulation.set_replay_legacy_economy_audio(true);
            simulation.set_replay_legacy_possession_audio(oldest);
            for operation in &input.operations[536..540] {
                let crate::game_runtime::ReplayOperation::Step { command } = operation else {
                    panic!("the retained segment contains source steps");
                };
                let session = runtime.session_mut().unwrap();
                session.step(session.identity().guard(), command.clone()).unwrap();
            }
        }
        let before = old.session().unwrap().backend().snapshot();
        let intermediate = middle.session().unwrap().backend().snapshot();
        assert_eq!((before.tick, before.state_hash, before.terrain_hash),
            (intermediate.tick, intermediate.state_hash, intermediate.terrain_hash));
        assert_ne!(before.effect_journal_sha256, intermediate.effect_journal_sha256,
            "the actual Possession cast distinguishes pre-f0 and f0 audio policy");
        let mut packet: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&middle).unwrap()).unwrap();
        packet.building_audio_start_operation = None;
        packet.economy_audio_start_operation = None;
        packet.possession_audio_start_operation = None;
        packet.receipt_sha256 = packet.compute_receipt_sha256();
        let wire = serde_json::to_vec(&packet).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(8917).unwrap();
        let guard = restored.identity().guard();
        resolver.load_replay(&mut restored, guard, 8917, &wire).unwrap();
        assert_eq!(restored.session().unwrap().backend().snapshot(), intermediate);
        let persisted: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&restored).unwrap()).unwrap();
        assert_eq!((persisted.economy_audio_start_operation, persisted.possession_audio_start_operation),
            (Some(packet.operations.len()), Some(0)));
    }

    #[test]
    #[ignore = "requires retained pre-fix NightSpire replay and installed owner package roles"]
    fn released_night_replay_keeps_history_and_prepares_goat_audio_only_after_restore() {
        use crate::campaign::journal::CampaignEffect;
        use crate::game_runtime::GameRuntime;

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(None);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().take(3).map(|row| {
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"])
        }))
        .unwrap();
        let path = generated.join("gameplay-audio-20261118/night1-creature/private-save.mcs");
        let bytes = fs::read(path).unwrap();
        assert_eq!(hex_digest(Sha256::digest(&bytes).into()),
            "503a41b5fe44ff9bee03d40200456d4d0b0658460274e475c984c9c1d75dad66");
        let old: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        assert!(old.verify());
        assert_eq!(old.goat_audio_start_operation, None);
        assert_eq!(old.wind_audio_start_operation, None);
        assert_eq!(old.building_audio_start_operation, None);
        assert_eq!(old.economy_audio_start_operation, None);
        assert_eq!(old.possession_audio_start_operation, None);
        assert_eq!(serde_json::to_vec(&old).unwrap(), bytes);

        let load = |id, bytes: &[u8]| {
            let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(id).unwrap();
            let guard = runtime.identity().guard();
            resolver.load_replay(&mut runtime, guard, id, bytes).unwrap();
            runtime
        };
        let mut resumed = load(8907, &bytes);
        let snapshot = resumed.session().unwrap().backend().snapshot();
        assert_eq!((snapshot.tick, snapshot.state_hash, snapshot.terrain_hash, snapshot.effect_head,
            &snapshot.effect_journal_sha256), (old.expected_tick, old.expected_state_hash,
            old.expected_terrain_hash, old.expected_effect_head, &old.expected_effect_journal_sha256));
        let guard = resumed.identity().guard();
        resumed.resume(guard).unwrap();
        for _ in 0..28 {
            let session = resumed.session_mut().unwrap();
            session.step(session.identity().guard(), GameCommand::default()).unwrap();
        }
        let backend = resumed.session().unwrap().backend();
        let new_bleats = backend.campaign.simulation().effect_journal().records().iter()
            .filter(|record| matches!(record.effect, CampaignEffect::Flight(FlightEvent::PrepareSound {
                sound_id: 46, player_index: -1, ..
            })))
            .collect::<Vec<_>>();
        assert!(new_bleats.iter().any(|record| record.audio.is_some_and(|audio| audio.command.audible)));
        assert!(new_bleats.iter().all(|record| record.sequence >= old.expected_effect_head));
        let continued = resolver.save_replay(&resumed).unwrap();
        let current: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
        assert_eq!(current.goat_audio_start_operation, Some(old.operations.len()));
        assert_eq!(current.wind_audio_start_operation, Some(old.operations.len()));
        assert_eq!(current.building_audio_start_operation, Some(old.operations.len()));
        assert_eq!(current.economy_audio_start_operation, Some(old.operations.len()));
        assert_eq!(current.possession_audio_start_operation, Some(old.operations.len()));
        assert_eq!(&current.operations[..old.operations.len()], old.operations.as_slice());
        let cold = load(8908, &continued);
        assert_eq!(cold.session().unwrap().backend().snapshot(), backend.snapshot());
        assert_eq!(resolver.save_replay(&cold).unwrap(), continued);

        let mut bad_building = current.clone();
        bad_building.building_audio_start_operation = Some(bad_building.operations.len() + 1);
        assert!(!bad_building.verify(), "the receipt covers the building audio boundary");
        bad_building.receipt_sha256 = bad_building.compute_receipt_sha256();
        let mut refused_building = GameRuntime::<Mc2CampaignBackend>::title(8910).unwrap();
        let title = refused_building.identity();
        assert!(matches!(resolver.load_replay(&mut refused_building, title.guard(), 8910,
            &serde_json::to_vec(&bad_building).unwrap()), Err(Mc2CampaignReplaySaveError::InvalidSave { message })
                if message == "source building audio has an invalid replay boundary"));
        assert_eq!(refused_building.identity(), title);

        let mut bad_economy = current.clone();
        bad_economy.economy_audio_start_operation = Some(bad_economy.operations.len() + 1);
        assert!(!bad_economy.verify(), "the receipt covers the economy audio boundary");
        bad_economy.receipt_sha256 = bad_economy.compute_receipt_sha256();
        assert!(matches!(resolver.load_replay(&mut refused_building, title.guard(), 8910,
            &serde_json::to_vec(&bad_economy).unwrap()), Err(Mc2CampaignReplaySaveError::InvalidSave { message })
                if message == "source economy audio has an invalid replay boundary"));
        assert_eq!(refused_building.identity(), title);

        let mut bad_possession = current.clone();
        bad_possession.possession_audio_start_operation = Some(bad_possession.operations.len() + 1);
        assert!(!bad_possession.verify(), "the receipt covers the Possession audio boundary");
        bad_possession.receipt_sha256 = bad_possession.compute_receipt_sha256();
        assert!(matches!(resolver.load_replay(&mut refused_building, title.guard(), 8910,
            &serde_json::to_vec(&bad_possession).unwrap()), Err(Mc2CampaignReplaySaveError::InvalidSave { message })
                if message == "source possession audio has an invalid replay boundary"));
        assert_eq!(refused_building.identity(), title);

        let mut bad_wind = current.clone();
        bad_wind.wind_audio_start_operation = Some(bad_wind.operations.len() + 1);
        assert!(!bad_wind.verify(), "the receipt covers the Wind audio boundary");
        bad_wind.receipt_sha256 = bad_wind.compute_receipt_sha256();
        let mut refused = GameRuntime::<Mc2CampaignBackend>::title(8909).unwrap();
        let title = refused.identity();
        assert!(matches!(resolver.load_replay(&mut refused, title.guard(), 8909,
            &serde_json::to_vec(&bad_wind).unwrap()), Err(Mc2CampaignReplaySaveError::InvalidSave { message })
                if message == "source Wind audio has an invalid replay boundary"));
        assert_eq!(refused.identity(), title);

        let mut bad = current;
        bad.goat_audio_start_operation = Some(bad.operations.len() + 1);
        assert!(!bad.verify(), "the receipt covers the Goat audio boundary");
        bad.receipt_sha256 = bad.compute_receipt_sha256();
        assert!(matches!(resolver.load_replay(&mut refused, title.guard(), 8909,
            &serde_json::to_vec(&bad).unwrap()), Err(Mc2CampaignReplaySaveError::InvalidSave { message })
                if message == "source Goat audio has an invalid replay boundary"));
        assert_eq!(refused.identity(), title);
    }

    #[test]
    fn source_graphics_game_authority_notices_and_lifetime_roundtrip() {
        use crate::game_runtime::{GameRuntime,SourceGraphicsAction,DisplaySettings,RuntimeGuard,preferences::PreferencesCommand};
        let resolver=Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path())]).unwrap();
        let profile=std::env::temp_dir().join(format!("mc-game-graphics-{}-{}",std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let mut runtime=GameRuntime::<Mc2CampaignBackend>::title(8980).unwrap();
        runtime.preferences_command(runtime.identity().guard(),PreferencesCommand::Install {
            profile_dir:profile.to_string_lossy().into_owned()}).unwrap();
        let mut preferences=runtime.identity().player_preferences.preferences;preferences.player_name="OLIVER".into();
        runtime.preferences_command(runtime.identity().guard(),PreferencesCommand::Apply {preferences}).unwrap();
        let bytes=fs::read(profile.join("player-preferences.json")).unwrap();
        let title=runtime.identity();let invalid=sim_session::SessionGuard {session_id:8980,generation:0,expected_tick:0};
        assert!(runtime.source_graphics(title.guard(),invalid,SourceGraphicsAction::Sky).is_err());assert_eq!(runtime.identity(),title);
        let loading=resolver.new_game(&mut runtime,title.guard()).unwrap();
        resolver.open_pending(&mut runtime,loading.guard(),8980).unwrap();
        let before=runtime.identity();let nested=runtime.session().unwrap().identity().guard();let original=resolver.save_replay(&runtime).unwrap();
        for (outer,inner) in [(RuntimeGuard {generation:before.generation+1,..before.guard()},nested),
            (before.guard(),sim_session::SessionGuard {generation:nested.generation+1,..nested}),
            (before.guard(),sim_session::SessionGuard {expected_tick:nested.expected_tick+1,..nested})] {
            assert!(runtime.source_graphics(outer,inner,SourceGraphicsAction::Reflections).is_err());
            assert_eq!(runtime.identity(),before);assert_eq!(resolver.save_replay(&runtime).unwrap(),original);
        }
        assert!(runtime.preferences_command(before.guard(),PreferencesCommand::Apply {
            preferences:before.player_preferences.preferences.clone()}).is_err());
        for (action,name) in [(SourceGraphicsAction::Reflections,"participant.reflections_off"),
            (SourceGraphicsAction::Shadows,"participant.shadows_off"),(SourceGraphicsAction::Sky,"participant.sky_off"),
            (SourceGraphicsAction::DynamicLighting,"participant.dynamic_lighting_off")] {
            assert!(runtime.source_graphics(before.guard(),nested,action).unwrap());
            assert_eq!(runtime.identity().session,before.session);
            assert_eq!(runtime.identity().player_preferences,before.player_preferences);
            assert_eq!(fs::read(profile.join("player-preferences.json")).unwrap(),bytes);
            let notices=runtime.session().unwrap().backend().participant_notifications();
            assert_eq!(notices.len(),1);assert_eq!((notices[0].kind.as_str(),notices[0].remaining_frames),(name,50));
        }
        let off=DisplaySettings {reflections:false,shadows:false,sky:false,dynamic_lighting:false,..before.display_settings};
        assert_eq!(runtime.identity().display_settings,off);assert!(!runtime.session().unwrap().backend().dynamic_lighting_enabled());
        let saved=resolver.save_replay(&runtime).unwrap();let packet:Mc2CampaignReplaySave=serde_json::from_slice(&saved).unwrap();
        assert!(packet.initial_display_settings.dynamic_lighting.is_none());
        assert_eq!(packet.initial_display_settings.reflections,Some(false));
        let mut cold=GameRuntime::<Mc2CampaignBackend>::title(8981).unwrap();let title=cold.identity();
        resolver.load_replay(&mut cold,title.guard(),8981,&saved).unwrap();
        assert_eq!(cold.identity().display_settings,off);assert_eq!(resolver.save_replay(&cold).unwrap(),saved);
        let mut duplicate=packet.clone();duplicate.initial_display_settings.dynamic_lighting=Some(false);
        duplicate.receipt_sha256=duplicate.compute_receipt_sha256();
        let mut rejected=GameRuntime::<Mc2CampaignBackend>::title(8982).unwrap();let title=rejected.identity();
        assert!(resolver.load_replay(&mut rejected,title.guard(),8982,&serde_json::to_vec(&duplicate).unwrap()).is_err());assert_eq!(rejected.identity(),title);
        let paused=runtime.pause(before.guard()).unwrap();let nested=runtime.session().unwrap().identity().guard();
        runtime.paused_campaign_frame_timed(paused.guard(),nested,0,false).unwrap();
        assert_eq!(runtime.identity().display_settings,off);assert!(!runtime.session().unwrap().backend().dynamic_lighting_enabled());
        runtime.resume(paused.guard()).unwrap();let session=runtime.session_mut().unwrap();session.reset(session.identity().guard()).unwrap();
        assert_eq!(runtime.identity().display_settings,off);assert!(!runtime.session().unwrap().backend().dynamic_lighting_enabled());
        let nested=runtime.session().unwrap().identity().guard();
        runtime.close(runtime.identity().guard(),nested).unwrap();let title=runtime.identity();
        assert_eq!(title.display_settings,off,"same-process Title retains all four GAME flags");
        let loading=resolver.new_game(&mut runtime,title.guard()).unwrap();resolver.open_pending(&mut runtime,loading.guard(),8980).unwrap();
        assert_eq!(runtime.identity().display_settings,off);assert!(!runtime.session().unwrap().backend().dynamic_lighting_enabled());
        let current=runtime.identity();let nested=runtime.session().unwrap().identity().guard();
        resolver.close_to_title(&mut runtime,current.guard(),nested).unwrap();
        let map=resolver.save_replay(&runtime).unwrap();let json:serde_json::Value=serde_json::from_slice(&map).unwrap();
        assert_eq!(json["display_settings"]["dynamic_lighting"],false);
        let mut map_cold=GameRuntime::<Mc2CampaignBackend>::title(8983).unwrap();let title=map_cold.identity();
        resolver.load_replay(&mut map_cold,title.guard(),8983,&map).unwrap();assert_eq!(map_cold.identity().display_settings,off);
        assert_eq!(resolver.save_replay(&map_cold).unwrap(),map);
        let title=map_cold.identity();let loading=resolver.campaign_menu_command(&mut map_cold,title.guard(),crate::game_runtime::CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut map_cold,loading.guard(),8983).unwrap();assert_eq!(map_cold.identity().display_settings,off);
        assert!(!map_cold.session().unwrap().backend().dynamic_lighting_enabled());
        assert_eq!(GameRuntime::<Mc2CampaignBackend>::title(8984).unwrap().identity().display_settings,DisplaySettings::default());
        if let Some(path)=std::env::var_os("MC_GRAPHICS_OLD_ACTIVE_SAVE") {
            let old_bytes=fs::read(&path).unwrap();let old:Mc2CampaignReplaySave=serde_json::from_slice(&old_bytes).unwrap();
            assert_eq!(old.save_contract,MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT);assert!(old.verify());
            assert!(old.initial_display_settings.dynamic_lighting.is_none());
            // The immutable released writer bootstrapped the first three
            // installed resources WITH their authoritative owner caches.
            // Generic no-owner fixtures are a different animation/hash role.
            #[derive(Deserialize)]
            struct RecordedResource {package_dir:PathBuf,owner_cache_path:Option<PathBuf>}
            let resource_path=std::env::var_os("MC_CAMPAIGN_SAVE_RESOURCES")
                .expect("old writer proof requires its installed resource catalog");
            let rows:Vec<RecordedResource>=serde_json::from_slice(&fs::read(resource_path).unwrap()).unwrap();
            assert!(rows.len()>=3);
            assert_eq!(old.definition.runtime_flow().unwrap().entries().len(),3);
            let old_resolver=Mc2RuntimePackageResolver::load(rows.iter().take(3).map(|row|
                row.owner_cache_path.as_ref().map_or_else(||Mc2CampaignInputs::new(&row.package_dir),
                    |owner|Mc2CampaignInputs::with_owner_cache(&row.package_dir,owner)))).unwrap();
            let mut receiver=GameRuntime::<Mc2CampaignBackend>::title(8985).unwrap();let title=receiver.identity();
            old_resolver.load_replay(&mut receiver,title.guard(),8985,&old_bytes).unwrap();
            assert!(!receiver.identity().display_settings.dynamic_lighting);assert!(!receiver.session().unwrap().backend().dynamic_lighting_enabled());
            assert!(receiver.identity().display_settings.reflections&&receiver.identity().display_settings.shadows&&receiver.identity().display_settings.sky);
            assert_eq!(old_resolver.save_replay(&receiver).unwrap(),old_bytes,"verified old false policy adds no redundant header");
            assert_eq!(fs::read(path).unwrap(),old_bytes);
        }
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn source_graphics_light_toggle_gates_real_fireball_admission_without_retirement() {
        use crate::game_runtime::{GameRuntime,SourceGraphicsAction};
        let night=std::env::var_os("MC_FLIGHT_ASSISTANCE_PACKAGE").map(PathBuf::from).unwrap_or_else(||
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated/mc-bhq8-level1-collision-v5-night"));
        let resolver=Mc2RuntimePackageResolver::load([Mc2CampaignInputs::new(&night),Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path())]).unwrap();
        for enabled in [false,true] {
            let mut runtime=GameRuntime::<Mc2CampaignBackend>::title(8986+u64::from(enabled)).unwrap();let title=runtime.identity();
            let loading=resolver.new_game(&mut runtime,title.guard()).unwrap();resolver.open_pending(&mut runtime,loading.guard(),8986+u64::from(enabled)).unwrap();
            let outer=runtime.identity().guard();let nested=runtime.session().unwrap().identity().guard();
            runtime.source_graphics(outer,nested,SourceGraphicsAction::DynamicLighting).unwrap();
            if enabled {runtime.source_graphics(outer,nested,SourceGraphicsAction::DynamicLighting).unwrap();}
            runtime.advance_player_with_preferences(nested,GameCommand {cast_left:true,..GameCommand::default()}).unwrap();
            let session=runtime.session().unwrap();assert!(player_spell_projectile_count(session)>0);
            let count=session.backend().campaign.simulation().source_arena().dynamic_lighting.active_count();
            assert_eq!(count>0,enabled,"actual ordinary Fireball constructor obeys accepted source GAME policy");
            if enabled {
                let nested=session.identity().guard();let projectile_count=player_spell_projectile_count(session);
                runtime.source_graphics(outer,nested,SourceGraphicsAction::DynamicLighting).unwrap();
                assert_eq!(runtime.session().unwrap().backend().campaign.simulation().source_arena().dynamic_lighting.active_count(),count);
                assert_eq!(player_spell_projectile_count(runtime.session().unwrap()),projectile_count);
            }
        }
    }

    #[test]
    fn source_help_mode_commits_policy_notice_and_immediate_cold_replay() {
        use crate::game_runtime::{GameRuntime,RuntimeGuard,preferences::PreferencesCommand};
        let resolver=Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let profile=std::env::temp_dir().join(format!("mc-help-mode-runtime-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install=||PreferencesCommand::Install { profile_dir:profile.to_string_lossy().into_owned() };
        let mut runtime=GameRuntime::<Mc2CampaignBackend>::title(8970).unwrap();
        runtime.preferences_command(runtime.identity().guard(),install()).unwrap();
        let title=runtime.identity();
        let invalid=sim_session::SessionGuard {session_id:8970,generation:0,expected_tick:0};
        assert!(runtime.source_help_mode_preferences(title.guard(),invalid).is_err());
        assert_eq!(runtime.identity(),title);
        let loading=resolver.new_game(&mut runtime,title.guard()).unwrap();
        assert!(runtime.source_help_mode_preferences(loading.guard(),invalid).is_err());
        assert_eq!(runtime.identity(),loading);
        resolver.open_pending(&mut runtime,loading.guard(),8970).unwrap();
        let before=runtime.identity(); let nested=runtime.session().unwrap().identity().guard();
        let saved_before=resolver.save_replay(&runtime).unwrap();
        for (outer,inner) in [(RuntimeGuard {generation:before.generation+1,..before.guard()},nested),
            (before.guard(),sim_session::SessionGuard {generation:nested.generation+1,..nested}),
            (before.guard(),sim_session::SessionGuard {expected_tick:nested.expected_tick+1,..nested})] {
            assert!(runtime.source_help_mode_preferences(outer,inner).is_err());
            assert_eq!(runtime.identity(),before);
            assert_eq!(resolver.save_replay(&runtime).unwrap(),saved_before);
            assert!(!profile.join("player-preferences.json").exists());
        }
        assert!(runtime.preferences_command(before.guard(),PreferencesCommand::Apply {
            preferences:before.player_preferences.preferences.clone() }).is_err());
        let snapshot_before=runtime.session().unwrap().backend().snapshot();
        let (reset_before,conformance_before)={
            let simulation=runtime.session().unwrap().backend().campaign.simulation();
            let core=&simulation.session.state.live.core;
            (ResetReceipt::from_state(&ResetState::from_simulation(simulation)).digest(),
                crate::conformance_hash_v2(&core.state,&core.context))
        };
        assert!(runtime.session().unwrap().backend().help_enabled());
        let accepted=runtime.source_help_mode_preferences(before.guard(),nested).unwrap();
        assert_eq!(accepted.source_help_mode_admitted,Some(true));
        assert!(!accepted.preferences.show_help);
        let after=runtime.identity();
        let mut expected_preferences=before.player_preferences.preferences.clone(); expected_preferences.show_help=false;
        assert_eq!(after.player_preferences.preferences,expected_preferences);
        assert_eq!(after.session,before.session); assert_eq!(after.display_settings,before.display_settings);
        let backend=runtime.session().unwrap().backend(); assert!(!backend.help_enabled());
        let snapshot=backend.snapshot();
        assert_eq!(snapshot.state_hash,snapshot_before.state_hash,
            "the public campaign hash excludes the source HELP policy and notice domains");
        let simulation=backend.campaign.simulation(); let core=&simulation.session.state.live.core;
        assert_ne!(ResetReceipt::from_state(&ResetState::from_simulation(simulation)).digest(),reset_before,
            "the full native receipt includes actual help policy and local notice");
        assert_ne!(crate::conformance_hash_v2(&core.state,&core.context),conformance_before,
            "HELP changes the flight-context conformance hash independently of the separate notice owner");
        let notice=backend.participant_notifications();
        assert_eq!(notice.len(),1);
        assert_eq!((notice[0].kind.as_str(),notice[0].remaining_frames),("participant.help_mode_off",50));
        let mut expected_snapshot=snapshot_before;
        expected_snapshot.participant_notifications=notice.clone();
        assert_eq!(snapshot,expected_snapshot,"only the independently checked local notice changes the public observation");
        let disabled=resolver.save_replay(&runtime).unwrap();
        let packet:Mc2CampaignReplaySave=serde_json::from_slice(&disabled).unwrap();
        assert!(matches!(packet.operations.last(),Some(crate::game_runtime::ReplayOperation::HelpModeNotice {enabled:false})));
        assert_eq!(packet.help_preference_changes.last().unwrap().before_operation,packet.operations.len()-1);
        assert!(!packet.help_preference_changes.last().unwrap().enabled);
        let mut cold=GameRuntime::<Mc2CampaignBackend>::title(8971).unwrap();
        cold.preferences_command(cold.identity().guard(),install()).unwrap(); let title=cold.identity();
        resolver.load_replay(&mut cold,title.guard(),8971,&disabled).unwrap();
        assert!(!cold.identity().player_preferences.preferences.show_help);
        assert!(!cold.session().unwrap().backend().help_enabled());
        assert_eq!(cold.session().unwrap().backend().snapshot(),snapshot);
        assert_eq!(resolver.save_replay(&cold).unwrap(),disabled);
        let bytes=fs::read(profile.join("player-preferences.json")).unwrap();
        let path=profile.join("player-preferences.json"); let retained=profile.join("retained.json");
        fs::rename(&path,&retained).unwrap(); fs::create_dir(&path).unwrap();
        assert!(runtime.source_help_mode_preferences(after.guard(),nested).is_err());
        assert_eq!(runtime.identity(),after); assert_eq!(resolver.save_replay(&runtime).unwrap(),disabled);
        assert_eq!(fs::read(&retained).unwrap(),bytes);
        fs::remove_dir(&path).unwrap(); fs::rename(&retained,&path).unwrap();
        let paused=runtime.pause(after.guard()).unwrap(); let nested=runtime.session().unwrap().identity().guard();
        runtime.preferences_command(paused.guard(),PreferencesCommand::PreviewAudio {
            sound_enabled:false,music_enabled:false,speech_enabled:false,sound_volume:0,music_volume:0 }).unwrap();
        let preview=runtime.identity(); let preview_save=resolver.save_replay(&runtime).unwrap();
        assert_eq!(runtime.source_help_mode_preferences(paused.guard(),nested).unwrap().source_help_mode_admitted,Some(false));
        assert_eq!(runtime.identity(),preview); assert_eq!(resolver.save_replay(&runtime).unwrap(),preview_save);
        assert_eq!(fs::read(&path).unwrap(),bytes);
        runtime.preferences_command(paused.guard(),PreferencesCommand::Cancel).unwrap();
        let enabled=runtime.source_help_mode_preferences(paused.guard(),nested).unwrap();
        assert!(enabled.preferences.show_help); assert!(runtime.session().unwrap().backend().help_enabled());
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(),"participant.help_mode_on");
        let enabled_save=resolver.save_replay(&runtime).unwrap();
        let mut enabled_cold=GameRuntime::<Mc2CampaignBackend>::title(8972).unwrap();
        enabled_cold.preferences_command(enabled_cold.identity().guard(),install()).unwrap(); let title=enabled_cold.identity();
        resolver.load_replay(&mut enabled_cold,title.guard(),8972,&enabled_save).unwrap();
        assert!(enabled_cold.session().unwrap().backend().help_enabled());
        assert_eq!(resolver.save_replay(&enabled_cold).unwrap(),enabled_save);
        runtime.presentation_frame(paused.guard(),nested,false).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames,50);
        for remaining in (0..50).rev() {
            runtime.presentation_frame(paused.guard(),nested,true).unwrap();
            assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames,remaining);
        }
        runtime.presentation_frame(paused.guard(),nested,true).unwrap();
        assert!(runtime.session().unwrap().backend().participant_notifications().is_empty());
        runtime.resume(paused.guard()).unwrap(); let session=runtime.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert!(runtime.identity().player_preferences.preferences.show_help);
        assert!(runtime.session().unwrap().backend().help_enabled());
        assert!(runtime.session().unwrap().backend().participant_notifications().is_empty());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn source_flight_assistance_commits_notice_profile_and_exact_replay() {
        use crate::game_runtime::{GameRuntime, RuntimeGuard, RuntimeMode,
            preferences::{PreferenceStore, PreferencesCommand}};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let profile = std::env::temp_dir().join(format!("mc-flight-assist-runtime-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let install = || PreferencesCommand::Install { profile_dir: profile.to_string_lossy().into_owned() };
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8960).unwrap();
        runtime.preferences_command(runtime.identity().guard(), install()).unwrap();
        let title = runtime.identity();
        let invalid = sim_session::SessionGuard { session_id:8960,generation:0,expected_tick:0 };
        assert!(runtime.source_flight_assistance_preferences(title.guard(), invalid).is_err());
        assert_eq!(runtime.identity(), title);
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(runtime.source_flight_assistance_preferences(loading.guard(), invalid).is_err());
        assert_eq!(runtime.identity(), loading);
        resolver.open_pending(&mut runtime, loading.guard(), 8960).unwrap();
        let before = runtime.identity();
        let nested = runtime.session().unwrap().identity().guard();
        let original_save = resolver.save_replay(&runtime).unwrap();
        for (outer, inner) in [
            (RuntimeGuard { generation:before.generation+1,..before.guard() }, nested),
            (before.guard(),sim_session::SessionGuard {generation:nested.generation+1,..nested}),
            (before.guard(),sim_session::SessionGuard {expected_tick:nested.expected_tick+1,..nested}),
        ] {
            assert!(runtime.source_flight_assistance_preferences(outer, inner).is_err());
            assert_eq!(runtime.identity(), before);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), original_save);
            assert!(!profile.join("player-preferences.json").exists());
        }
        assert!(runtime.preferences_command(before.guard(), PreferencesCommand::Apply {
            preferences: before.player_preferences.preferences.clone(),
        }).is_err(), "generic Playing preference edits remain refused");
        let before_snapshot = runtime.session().unwrap().backend().snapshot();
        let before_reset = ResetReceipt::from_state(&ResetState::from_simulation(
            runtime.session().unwrap().backend().campaign.simulation()));
        let accepted = runtime.source_flight_assistance_preferences(before.guard(), nested).unwrap();
        assert_eq!(accepted.source_flight_assistance_admitted, Some(true));
        assert!(accepted.preferences.flight_assistance);
        let after = runtime.identity();
        assert_eq!(after.session, before.session);
        assert_eq!(after.display_settings, before.display_settings);
        assert_ne!(ResetReceipt::from_state(&ResetState::from_simulation(
            runtime.session().unwrap().backend().campaign.simulation())).digest(), before_reset.digest());
        let notice = runtime.session().unwrap().backend().participant_notifications();
        assert_eq!(notice.len(), 1);
        assert_eq!((notice[0].kind.as_str(),notice[0].remaining_frames),
            ("participant.flight_assistance_on",50));
        let mut expected_snapshot = before_snapshot;
        expected_snapshot.participant_notifications = notice.clone();
        assert_eq!(runtime.session().unwrap().backend().snapshot(), expected_snapshot,
            "the only full observation change is the independently checked local notice");
        assert!(runtime.session().unwrap().backend().campaign.simulation().session.state.live
            .player_lifecycle_notifications.entries().iter().any(|entry| entry.state == 3
                && entry.kind == Some(crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind::FlightAssistanceOn)));
        let saved = resolver.save_replay(&runtime).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
        assert!(matches!(packet.operations.last(), Some(crate::game_runtime::ReplayOperation::FlightAssistanceNotice { enabled:true })));
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8961).unwrap();
        cold.preferences_command(cold.identity().guard(), install()).unwrap();
        assert!(cold.identity().player_preferences.preferences.flight_assistance);
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8961, &saved).unwrap();
        assert_eq!(cold.session().unwrap().backend().participant_notifications(), notice);
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved, "immediate save replays the same notice at the same boundary");
        let profile_bytes = fs::read(profile.join("player-preferences.json")).unwrap();
        let profile_path = profile.join("player-preferences.json");
        let retained_path = profile.join("retained-preferences.json");
        fs::rename(&profile_path, &retained_path).unwrap();
        fs::create_dir(&profile_path).unwrap();
        assert!(runtime.source_flight_assistance_preferences(after.guard(), nested).is_err(),
            "an actual profile publication failure cannot commit the prepared notice");
        assert_eq!(runtime.identity(), after);
        assert_eq!(runtime.session().unwrap().backend().participant_notifications(), notice);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), saved);
        assert_eq!(fs::read(&retained_path).unwrap(), profile_bytes);
        fs::remove_dir(&profile_path).unwrap();
        fs::rename(&retained_path, &profile_path).unwrap();
        for _ in 0..3 {
            assert_eq!(runtime.identity(), after);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), saved);
        }
        let paused = runtime.pause(after.guard()).unwrap();
        let nested = runtime.session().unwrap().identity().guard();
        runtime.preferences_command(paused.guard(), PreferencesCommand::PreviewAudio {
            sound_enabled:false,music_enabled:false,speech_enabled:false,sound_volume:0,music_volume:0,
        }).unwrap();
        let preview = runtime.identity();
        let preview_save = resolver.save_replay(&runtime).unwrap();
        assert_eq!(runtime.source_flight_assistance_preferences(paused.guard(), nested).unwrap()
            .source_flight_assistance_admitted, Some(false));
        assert_eq!(runtime.identity(), preview);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), preview_save);
        assert_eq!(fs::read(profile.join("player-preferences.json")).unwrap(), profile_bytes);
        runtime.preferences_command(paused.guard(), PreferencesCommand::Cancel).unwrap();
        let disabled = runtime.source_flight_assistance_preferences(paused.guard(), nested).unwrap();
        assert!(!disabled.preferences.flight_assistance);
        assert_eq!(runtime.identity().mode, RuntimeMode::Paused);
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(),
            "participant.flight_assistance_off");
        runtime.presentation_frame(paused.guard(), nested, false).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames, 50);
        for remaining in (0..50).rev() {
            runtime.presentation_frame(paused.guard(), nested, true).unwrap();
            assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames, remaining);
        }
        runtime.presentation_frame(paused.guard(), nested, true).unwrap();
        assert!(runtime.session().unwrap().backend().participant_notifications().is_empty());
        let expired = resolver.save_replay(&runtime).unwrap();
        let mut replay = GameRuntime::<Mc2CampaignBackend>::title(8962).unwrap();
        replay.preferences_command(replay.identity().guard(), install()).unwrap();
        assert!(!replay.identity().player_preferences.preferences.flight_assistance);
        let title = replay.identity();
        resolver.load_replay(&mut replay, title.guard(), 8962, &expired).unwrap();
        assert_eq!(resolver.save_replay(&replay).unwrap(), expired);
        let mut profile_cold = PreferenceStore::default();
        assert!(!profile_cold.command(install()).unwrap().preferences.flight_assistance);
        runtime.resume(paused.guard()).unwrap();
        let session = runtime.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert!(!runtime.identity().player_preferences.preferences.flight_assistance);
        assert!(runtime.session().unwrap().backend().participant_notifications().is_empty());
        let outer = runtime.identity().guard();
        let nested = runtime.session().unwrap().identity().guard();
        runtime.source_flight_assistance_preferences(outer,nested).unwrap();
        let precise = sim_session::SteeringObservation::try_from([0.45_f32.to_bits(),0]).unwrap();
        for index in 0..100 {
            let guard = runtime.session().unwrap().identity().guard();
            runtime.advance_player_with_preferences(guard,GameCommand {
                steering_observation:Some(if index%2==0 { sim_session::SteeringObservation::default() } else { precise }),
                ..GameCommand::default()
            }).unwrap();
            assert_eq!(runtime.identity().player_preferences.assistance_sequence,0,
                "real sub-axis activity never qualifies as49 unchanged source samples");
        }
        for index in 0..49 {
            let guard = runtime.session().unwrap().identity().guard();
            runtime.advance_player_with_preferences(guard,GameCommand {
                steering_observation:Some(precise), ..GameCommand::default()
            }).unwrap();
            assert_eq!(runtime.identity().player_preferences.assistance_sequence,if index==48 {1} else {0});
        }
        let observed = runtime.session().unwrap().backend();
        let commands: Vec<_> = observed.replay_operations.iter().filter_map(|operation| match operation {
            crate::game_runtime::ReplayOperation::Step { command } => Some(command), _ => None,
        }).collect();
        assert_eq!(commands.len(),149);
        assert!(commands.iter().all(|command|command.steering_observation.is_none()));
        assert!(commands[..148].iter().all(|command|!command.recenter));
        assert!(commands[148].recenter,"only the actual49th stationary sample becomes recorded recenter");
        let derived = resolver.save_replay(&runtime).unwrap();
        assert!(!String::from_utf8(derived.clone()).unwrap().contains("steering_observation"));
        let mut derived_cold = GameRuntime::<Mc2CampaignBackend>::title(8963).unwrap();
        derived_cold.preferences_command(derived_cold.identity().guard(),install()).unwrap();
        let title = derived_cold.identity();
        resolver.load_replay(&mut derived_cold,title.guard(),8963,&derived).unwrap();
        assert_eq!(derived_cold.session().unwrap().backend().snapshot(),observed.snapshot());
        assert_eq!(resolver.save_replay(&derived_cold).unwrap(),derived);
        assert_eq!(derived_cold.identity().player_preferences.assistance_sequence,0);
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn paused_source_display_actions_replay_through_cold_load() {
        use crate::game_runtime::{GameRuntime, RuntimeMode, SourceGraphicsAction};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8911).unwrap();
        let title = runtime.identity();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8911).unwrap();
        let before_pause = runtime.identity();
        let paused = runtime.pause(before_pause.guard()).unwrap();
        let nested = runtime.session().unwrap().identity().guard();
        let initial = resolver.save_replay(&runtime).unwrap();
        let stale = sim_session::SessionGuard { generation: nested.generation + 1, ..nested };
        assert!(runtime.toggle_flat_shading(paused.guard(), stale).is_err());
        assert_eq!(resolver.save_replay(&runtime).unwrap(), initial);
        for action in [SourceGraphicsAction::Reflections, SourceGraphicsAction::Sky,
            SourceGraphicsAction::Shadows, SourceGraphicsAction::DynamicLighting] {
            assert!(runtime.source_graphics(paused.guard(), nested, action).unwrap());
        }
        runtime.toggle_icons_and_map(paused.guard(), nested).unwrap();
        runtime.toggle_panel_transparency(paused.guard(), nested).unwrap();
        runtime.toggle_flat_shading(paused.guard(), nested).unwrap();
        runtime.toggle_player_names(paused.guard(), nested).unwrap();
        let changed = runtime.identity();
        assert_eq!(changed.mode, RuntimeMode::Paused);
        assert_ne!(changed.display_settings, paused.display_settings);
        assert!(!changed.source_player_names_visible);
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8912).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8912, &saved).unwrap();
        assert_eq!(cold.identity().mode, RuntimeMode::Paused);
        assert_eq!(cold.identity().display_settings, changed.display_settings);
        assert!(cold.identity().source_player_names_visible, "names retain their source process lifetime");
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
    }

    #[test]
    fn player_names_notice_replays_but_visibility_keeps_source_process_lifetime() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime, RuntimeGuard, RuntimeMode};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8950).unwrap();
        let title = runtime.identity();
        assert!(title.source_player_names_visible);
        let invalid = sim_session::SessionGuard { session_id: 8950, generation: 0, expected_tick: 0 };
        assert!(runtime.toggle_player_names(title.guard(), invalid).is_err());
        assert_eq!(runtime.identity(), title);
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(runtime.toggle_player_names(loading.guard(), invalid).is_err());
        assert_eq!(runtime.identity(), loading);
        resolver.open_pending(&mut runtime, loading.guard(), 8950).unwrap();
        let guard = runtime.session().unwrap().identity().guard();
        runtime.advance_player_with_preferences(guard, GameCommand::default()).unwrap();
        let before = runtime.identity();
        let flight = runtime.session().unwrap().backend().campaign.simulation().state;
        let snapshot = runtime.session().unwrap().backend().snapshot();
        let source_context = runtime.session().unwrap().backend().campaign.source_global_context();
        let nested = runtime.session().unwrap().identity().guard();
        let read_bytes = resolver.save_replay(&runtime).unwrap();
        let sim = runtime.session().unwrap().backend().campaign.simulation();
        let label = sim.campaign_player_label(flight.entity_index).unwrap().unwrap();
        assert_eq!(label.player_color_index, flight.player_color_index);
        assert_eq!(&label.name_bytes[..usize::from(label.name_len)], b"PLAYER");
        assert_eq!(label.life, sim.session.state.live.player_life);
        assert_eq!(label.max_life, sim.entities()[usize::from(flight.entity_index)].max_life);
        let rows = sim.campaign_entity_presentations(flight.yaw).unwrap();
        let before_notice_receipt = ResetReceipt::from_state(&ResetState::from_simulation(sim));
        for _ in 0..3 {
            assert_eq!(sim.campaign_player_label(flight.entity_index).unwrap(), Some(label));
            assert_eq!(sim.campaign_entity_presentations(flight.yaw).unwrap(), rows);
        }
        assert_eq!(resolver.save_replay(&runtime).unwrap(), read_bytes, "name/actor queries never clock or mutate");
        for (outer, inner) in [
            (RuntimeGuard { generation: before.generation + 1, ..before.guard() }, nested),
            (before.guard(), sim_session::SessionGuard { generation: nested.generation + 1, ..nested }),
            (before.guard(), sim_session::SessionGuard { expected_tick: nested.expected_tick + 1, ..nested }),
        ] {
            assert!(runtime.toggle_player_names(outer, inner).is_err());
            assert_eq!(runtime.identity(), before);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), read_bytes);
        }
        assert!(runtime.toggle_player_names(before.guard(), nested).unwrap());
        assert!(!runtime.identity().source_player_names_visible);
        assert_eq!(runtime.identity().session, before.session);
        assert_eq!(runtime.identity().display_settings, before.display_settings);
        assert_eq!(runtime.identity().player_preferences, before.player_preferences);
        let backend = runtime.session().unwrap().backend();
        assert_eq!(backend.campaign.simulation().state, flight);
        assert_eq!(backend.campaign.source_global_context(), source_context);
        let after = backend.snapshot();
        assert_eq!((after.tick, after.terrain_hash, after.effect_head, &after.effect_journal_sha256),
            (snapshot.tick, snapshot.terrain_hash, snapshot.effect_head, &snapshot.effect_journal_sha256));
        assert_eq!(after.state_hash, snapshot.state_hash,
            "the historical public campaign hash excludes the presentation notice domain");
        let after_notice_receipt = ResetReceipt::from_state(
            &ResetState::from_simulation(backend.campaign.simulation()));
        assert_ne!(after_notice_receipt.digest(), before_notice_receipt.digest(),
            "the canonical reset receipt hashes the actual source notice payload and lifetime");
        let notice = backend.participant_notifications();
        assert_eq!(notice.len(), 1);
        assert_eq!(notice[0].kind.as_str(), "participant.player_names_off");
        assert_eq!(notice[0].remaining_frames, 50);
        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        let saved = resolver.save_replay(&runtime).unwrap();
        assert!(!String::from_utf8(saved.clone()).unwrap().contains("source_player_names_visible"),
            "auxiliary byte207 is never a saved GAME/header value");
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8951).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8951, &saved).unwrap();
        assert_eq!(cold.identity().mode, RuntimeMode::Paused);
        assert!(cold.identity().source_player_names_visible, "cold defaults visible after verifying the notice history");
        assert_eq!(cold.session().unwrap().backend().participant_notifications(), notice);
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        let receiver = resolver.source_process_context(&runtime).unwrap();
        assert!(!receiver.source_player_names_visible);
        let mut warm = GameRuntime::<Mc2CampaignBackend>::title(8952).unwrap();
        let title = warm.identity();
        let mut bad: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
        bad.expected_state_hash ^= 1;
        bad.receipt_sha256 = bad.compute_receipt_sha256();
        assert!(resolver.load_replay_with_source_context(&mut warm, title.guard(), 8952,
            &serde_json::to_vec(&bad).unwrap(), receiver).is_err());
        assert_eq!(warm.identity(), title, "a failed receipt never installs receiver visibility");
        resolver.load_replay_with_source_context(&mut warm, title.guard(), 8952, &saved, receiver).unwrap();
        assert!(!warm.identity().source_player_names_visible);
        assert_eq!(resolver.save_replay(&warm).unwrap(), saved);
        let nested = runtime.session().unwrap().identity().guard();
        runtime.toggle_player_names(paused.guard(), nested).unwrap();
        assert!(runtime.identity().source_player_names_visible);
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(), "participant.player_names_on");
        runtime.toggle_player_names(paused.guard(), nested).unwrap();
        assert!(!runtime.identity().source_player_names_visible);
        let hidden = resolver.save_replay(&runtime).unwrap();
        runtime.presentation_frame(paused.guard(), nested, false).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames, 50);
        for remaining in (0..50).rev() {
            runtime.presentation_frame(paused.guard(), nested, true).unwrap();
            assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames, remaining);
        }
        runtime.presentation_frame(paused.guard(), nested, true).unwrap();
        assert!(runtime.session().unwrap().backend().participant_notifications().is_empty());
        assert!(!runtime.identity().source_player_names_visible, "notice expiry never changes the process setting");
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().state, flight);
        assert_ne!(resolver.save_replay(&runtime).unwrap(), hidden, "only real presentation operations clock the notice");
        let id = warm.identity(); warm.resume(id.guard()).unwrap();
        let session = warm.session_mut().unwrap(); session.reset(session.identity().guard()).unwrap();
        warm.reset_panel_transparency_to_level_default();
        assert!(!warm.identity().source_player_names_visible, "retry retains byte207");
        let reset = resolver.save_replay(&warm).unwrap();
        let mut reset_cold = GameRuntime::<Mc2CampaignBackend>::title(8953).unwrap();
        let title = reset_cold.identity();
        resolver.load_replay(&mut reset_cold, title.guard(), 8953, &reset).unwrap();
        assert!(reset_cold.identity().source_player_names_visible);
        let id = warm.identity(); let nested = warm.session().unwrap().identity().guard();
        resolver.close_to_title(&mut warm, id.guard(), nested).unwrap();
        let map = warm.identity();
        let receiver = resolver.source_process_context(&warm).unwrap();
        assert!(!receiver.source_player_names_visible, "detached campaign context uses the actual process flag");
        let map_bytes = resolver.save_replay(&warm).unwrap();
        assert!(warm.toggle_player_names(map.guard(), invalid).is_err());
        assert_eq!(warm.identity(), map);
        assert_eq!(resolver.save_replay(&warm).unwrap(), map_bytes);
        let mut map_warm = GameRuntime::<Mc2CampaignBackend>::title(8954).unwrap();
        let title = map_warm.identity();
        resolver.load_replay_with_source_context(&mut map_warm, title.guard(), 8954, &map_bytes, receiver).unwrap();
        assert!(!map_warm.identity().source_player_names_visible);
        let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8955).unwrap();
        let title = map_cold.identity();
        resolver.load_replay(&mut map_cold, title.guard(), 8955, &map_bytes).unwrap();
        assert!(map_cold.identity().source_player_names_visible);
        assert_eq!(resolver.save_replay(&map_cold).unwrap(), map_bytes);
        let id = map_warm.identity();
        let loading = resolver.campaign_menu_command(&mut map_warm, id.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut map_warm, loading.guard(), 8954).unwrap();
        assert!(!map_warm.identity().source_player_names_visible, "ordinary mission entry retains byte207");
        if let Some(output) = std::env::var_os("MC_PLAYER_NAMES_NYPHUR_REPLAY_OUTPUT") {
            export_public_nyphur_label_replay_for_test(PathBuf::from(output));
        }
    }

    fn export_public_nyphur_label_replay_for_test(output: PathBuf) {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime};
        use crate::goat_sprite_raster::{Mode20SpriteCamera, Mode20SpriteDefinition, Mode20SpriteEntity,
            project_fixed_sprite_with_depth_adjustment};
        use crate::day_indexed_frame::{DayIndexedFrameAssets, DayIndexedFrameState};
        use std::io::Write;
        let generated = std::env::var_os("MC_CAPI_FIXTURE_PRIVATE_ROOT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private"), PathBuf::from,
        ).join("generated");
        let resource_path = std::env::var_os("MC_SECRET_RETURN_RESOURCES").map(PathBuf::from)
            .unwrap_or_else(|| generated.join("continuity-20261115/installed-full-resources.json"));
        let resource_bytes = fs::read(&resource_path).unwrap();
        let resources: Vec<BTreeMap<String, String>> = serde_json::from_slice(&resource_bytes).unwrap();
        assert_eq!(resources.len(), 30);
        let inputs = resources.iter().map(|row| Mc2CampaignInputs::with_owner_cache(&row["package_dir"], &row["owner_cache_path"])).collect::<Vec<_>>();
        let resolver = Mc2RuntimePackageResolver::load(inputs).unwrap();
        let entries = resolver.flow().entries();
        let level2 = entries[1].level_id().clone();
        let first = resolver.package(resolver.flow().entry_level_id()).unwrap();
        let package = resolver.package(&level2).unwrap();
        assert_eq!(package.selection, CampaignSelection::LEVEL2);
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8956).unwrap();
        let title = runtime.identity();
        // Declared completed Level1 frontier only. No incoming inventory,
        // pose, actor, holder or encounter state is staged.
        let map = runtime.restore_campaign_resolved(title.guard(), CampaignSaveState {
            definition: first.definition.as_ref().clone(), phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None, selected_level_id: Some(level2.clone()),
            completed_levels: vec![resolver.flow().entry_level_id().clone()], level_statistics: Vec::new(),
        }, Default::default(), false, |definition, selected| {
            resolver.exact_package_for_definition(definition)?;
            Ok(Arc::clone(&resolver.package(selected).unwrap().definition))
        }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8956).unwrap();
        let entry = runtime.session().unwrap().backend().campaign.simulation().state;
        let initial_target = runtime.session().unwrap().backend().campaign.simulation().entities()[112].clone();
        assert!(initial_target.active && (initial_target.class, initial_target.model) == (3, 1));
        let target_handle = runtime.session().unwrap().backend().campaign.simulation().source_arena().handle(112).unwrap();
        let mut public_commands = Vec::new();
        // Reuse the existing public flight helper; its Fireball-specific
        // approach/cast predicate is intentionally not used by this route.
        for _ in 0..1_280 {
            let session = runtime.session().unwrap();
            let sim = session.backend().campaign.simulation();
            let target = &sim.entities()[112];
            assert!(target.active && (target.class, target.model) == (3, 1));
            assert_eq!(sim.source_arena().handle(112), Some(target_handle));
            assert!(sim.session.state.live.player_life >= 0);
            if crate::distance_3d_wrapped(sim.state.position, target.position) <= 4_000 { break; }
            let command = source_public_creature_pursuit_command_for_test(session, target.position);
            assert!(command.select_spell.is_none() && !command.cast_selected && !command.cast_left && !command.cast_right);
            let guard = session.identity().guard();
            public_commands.push(command.clone());
            runtime.advance_player_with_preferences(guard, command).unwrap();
        }
        let sim = runtime.session().unwrap().backend().campaign.simulation();
        assert!(crate::distance_3d_wrapped(sim.state.position, sim.entities()[112].position) <= 4_000,
            "bounded public approach did not reach the real source sprite range");
        // Match RuntimeRecord's real world-frame role. The separate
        // presentation cache supplies audio/UI, not source terrain authority.
        let assets = DayIndexedFrameAssets::load(&resources[1]["owner_cache_path"]).unwrap();
        let mut admitted = None;
        // Fixed public look controls, after real approach. The yaw offset
        // places the rival on the left, as required by literal lowres labels.
        for look_pitch in [32_i16, 64, 96, 0, -32] {
            let session = runtime.session().unwrap();
            let sim = session.backend().campaign.simulation();
            let target = &sim.entities()[112];
            let look_yaw = (crate::heading_for_positions(sim.state.position, target.position) as i16)
                .wrapping_add(64).wrapping_sub(sim.state.yaw);
            let command = GameCommand { full_stop: true,
                look_yaw, look_pitch, ..GameCommand::default() };
            let guard = session.identity().guard();
            public_commands.push(command.clone());
            runtime.advance_player_with_preferences(guard, command).unwrap();
            let session = runtime.session().unwrap();
            let sim = session.backend().campaign.simulation();
            assert_eq!(sim.source_arena().handle(112), Some(target_handle));
            let view = sim.source_camera_pose();
            let row = sim.campaign_entity_presentations(view.yaw).unwrap().into_iter()
                .find(|row| row.entity_index == 112).expect("current real Nyphur source draw row");
            let label = row.player_label.expect("real class3/model1 A4 label");
            assert_eq!(&label.name_bytes[..usize::from(label.name_len)], b"Nyphur");
            let frame = assets.environment_resources().source_tmaps().unwrap().frame(row.selected_tmap).unwrap();
            let camera = crate::terrain_frame::Level1TerrainFrameCamera { render_x: view.x, render_y: view.y,
                eye_z: i32::from(view.z), yaw: view.yaw, pitch: view.pitch, roll: view.roll,
                fov: 128, source_turn: sim.shared_spells().local_player().turn, reflections: true };
            let placement = project_fixed_sprite_with_depth_adjustment(
                Mode20SpriteDefinition { base_selector: row.selected_tmap, logical_height: i32::from(row.logical_height) },
                matches!(row.render_mode, 11 | 36).then_some(0), matches!(row.render_mode, 21 | 36),
                Mode20SpriteCamera { render_x: view.x, render_y: view.y, eye_z: i32::from(view.z), yaw: view.yaw,
                    projection: crate::terrain_frame::level1_projection(camera) },
                Mode20SpriteEntity { x: row.position.x, y: row.position.y, z: row.position.z, yaw: row.yaw },
                frame.width, frame.height, row.primary_depth_adjustment,
            ).expect("actual current primary projection is admitted");
            if placement.quarter_sum_anchor { continue; }
            let sin = crate::SIN_16_16[usize::from(view.roll as u16 & 2047)];
            let cos = crate::SIN_16_16[512 + usize::from(view.roll as u16 & 2047)];
            let top_y = placement.bottom_y - ((cos.wrapping_mul(placement.projected_height)
                - (sin.wrapping_mul(placement.projected_width) >> 1)) >> 16);
            let top_x = placement.bottom_x - (((cos.wrapping_mul(placement.projected_width) >> 1)
                + sin.wrapping_mul(placement.projected_height)) >> 16);
            let label_x = ((top_x + (placement.projected_width >> 1)) as i16).wrapping_mul(2);
            let label_y = top_y.wrapping_mul(2) - 20;
            if label_x >= 0 && i32::from(label_x) + 52 <= 316 && (0..178).contains(&label_y) {
                admitted = Some((row, placement, label_x, label_y, look_yaw, look_pitch));
                break;
            }
        }
        let (row, placement, label_x, label_y, look_yaw, look_pitch) = admitted.expect("fixed public look controls must admit the real full Nyphur label");
        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        let save = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8957).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8957, &save).unwrap();
        assert_eq!(cold.session().unwrap().snapshot().value, runtime.session().unwrap().snapshot().value);
        assert_eq!(resolver.save_replay(&cold).unwrap(), save, "all real receipt fields and input history cold-replay exactly");
        let locale = crate::game_runtime::preferences::installed_locale::InstalledLanguages::load(
            PathBuf::from(std::env::var_os("MC_LANGUAGE_CACHE").expect("actual selected source locale cache")))
            .unwrap().binding(None).unwrap();
        let session = cold.session().unwrap();
        let sim = session.backend().campaign.simulation();
        let generation = session.identity().generation;
        let mut off = DayIndexedFrameState::new(generation);
        off.bind_player_names(false, None, "PLAYER").unwrap();
        let base = off.render_current(session.backend().campaign.inspection(), sim, &assets, generation).unwrap();
        let mut on = DayIndexedFrameState::new(generation);
        on.bind_player_names(true, Some(locale.clone()), "PLAYER").unwrap();
        let named = on.render_current(session.backend().campaign.inspection(), sim, &assets, generation).unwrap();
        let changed = base.scene_indices.iter().zip(&named.scene_indices).filter(|(a,b)| a != b).count();
        assert!(changed > 0, "actual selected FONT1/current-frame label changes real native indexed pixels");
        assert_eq!(resolver.save_replay(&cold).unwrap(), save, "actual font/world renders are pure");
        let target = &sim.entities()[112];
        let metadata = serde_json::json!({ "proof_boundary": "declared Level2 entry; public approach and look only; no inventory/cast/pose staging",
            "resources": resources, "resource_list": resource_path, "locale": locale.identity,
            "source_package": resources[1]["package_dir"], "source_owner": resources[1]["owner_cache_path"],
            "source_presentation": resources[1]["presentation_cache_path"],
            "entry_player": {"x": entry.position.x,"y": entry.position.y,"z": entry.position.z,"yaw":entry.yaw,"pitch":entry.pitch_accumulator},
            "entry_target": {"x": initial_target.position.x,"y": initial_target.position.y,"z": initial_target.position.z},
            "tick": session.identity().tick, "runtime_mode": paused.mode.as_str(),
            "target": {"slot":112,"class":target.class,"model":target.model,"life":target.life,"max_life":target.max_life,
                "a4":format!("{:?}",target.special_relation),"color":row.player_label.unwrap().player_color_index},
            "public_look": {"yaw":look_yaw,"pitch":look_pitch},
            "public_commands": public_commands,
            "primary": {"x":placement.bottom_x,"y":placement.bottom_y,"width":placement.projected_width,"height":placement.projected_height,
                "selector":row.selected_tmap,"logical_height":row.logical_height,"render_mode":row.render_mode},
            "label": {"x":label_x,"y":label_y,"changed_pixels":changed},
            "state_hash":session.backend().snapshot().state_hash,"terrain_hash":session.backend().snapshot().terrain_hash });
        let mut metadata_file = fs::OpenOptions::new().write(true).create_new(true).open(output.with_extension("json")).unwrap();
        metadata_file.write_all(&serde_json::to_vec_pretty(&metadata).unwrap()).unwrap();
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(output).unwrap();
        file.write_all(&save).unwrap();
    }

    #[test]
    fn source_viewport_preserves_game_header_across_cold_warm_retry_and_mission_entry() {
        use crate::game_runtime::{CampaignMenuCommand, DisplaySettings, GameRuntime, RuntimeGuard,
            RuntimeMode, SourceViewportAction, preferences::PreferencesCommand};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8980).unwrap();
        let title = runtime.identity();
        let invalid = sim_session::SessionGuard { session_id: 8980, generation: 0, expected_tick: 0 };
        assert_eq!(title.display_settings.viewport_size, 40);
        assert!(runtime.source_viewport(title.guard(), invalid, SourceViewportAction::MenuDecrease).is_err());
        assert_eq!(runtime.identity(), title);
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(runtime.source_viewport(loading.guard(), invalid, SourceViewportAction::MenuDecrease).is_err());
        assert_eq!(runtime.identity(), loading);
        resolver.open_pending(&mut runtime, loading.guard(), 8980).unwrap();
        let request = |runtime: &mut GameRuntime<Mc2CampaignBackend>, action, expected| {
            let before = runtime.identity();
            let snapshot = runtime.session().unwrap().snapshot();
            let operations = runtime.session().unwrap().backend().replay_operation_count();
            let notices = runtime.session().unwrap().backend().participant_notifications();
            let guard = runtime.session().unwrap().identity().guard();
            assert!(runtime.source_viewport(before.guard(), guard, action).unwrap());
            assert_eq!(runtime.identity().display_settings,
                DisplaySettings { viewport_size: expected, ..before.display_settings });
            assert_eq!(runtime.identity().session, before.session);
            assert_eq!(runtime.identity().generation, before.generation);
            assert_eq!(runtime.identity().player_preferences, before.player_preferences);
            assert_eq!(runtime.session().unwrap().snapshot(), snapshot,
                "viewport does not dispatch gameplay, RNG, objective or presentation clocks");
            assert_eq!(runtime.session().unwrap().backend().replay_operation_count(), operations);
            assert_eq!(runtime.session().unwrap().backend().participant_notifications(), notices,
                "source case8 has no notification");
        };
        let original = resolver.save_replay(&runtime).unwrap();
        let original_json: serde_json::Value = serde_json::from_slice(&original).unwrap();
        assert!(original_json["initial_display_settings"].get("viewport_size").is_none(),
            "the historical default40 field remains omitted");
        let mut old_cold = GameRuntime::<Mc2CampaignBackend>::title(8981).unwrap();
        let title = old_cold.identity();
        resolver.load_replay(&mut old_cold, title.guard(), 8981, &original).unwrap();
        assert_eq!(old_cold.identity().display_settings.viewport_size, 40);
        assert_eq!(resolver.save_replay(&old_cold).unwrap(), original,
            "an omitted viewport preserves every original receipt byte");
        request(&mut runtime, SourceViewportAction::KeyboardEnlarge, 40);
        request(&mut runtime, SourceViewportAction::MenuIncrease, 40);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), original);
        request(&mut runtime, SourceViewportAction::MenuDecrease, 39);
        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        let nested = runtime.session().unwrap().identity().guard();
        let saved = resolver.save_replay(&runtime).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&saved).unwrap();
        assert!(packet.verify());
        assert_eq!(packet.initial_display_settings.viewport_size, Some(39));
        for (outer, inner) in [
            (RuntimeGuard { generation: paused.generation + 1, ..paused.guard() }, nested),
            (paused.guard(), sim_session::SessionGuard { generation: nested.generation + 1, ..nested }),
            (paused.guard(), sim_session::SessionGuard { expected_tick: nested.expected_tick + 1, ..nested }),
        ] {
            assert!(runtime.source_viewport(outer, inner, SourceViewportAction::MenuDecrease).is_err());
            assert_eq!(runtime.identity(), paused);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), saved);
        }
        // No ordinary or paused frame occurs between the setting and save.
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8982).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8982, &saved).unwrap();
        assert_eq!(cold.identity().mode, RuntimeMode::Paused);
        assert_eq!(cold.identity().display_settings, paused.display_settings);
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        for bad_size in [0, 15, 41, 255] {
            let mut bad = packet.clone();
            bad.initial_display_settings.viewport_size = Some(bad_size);
            bad.receipt_sha256 = bad.compute_receipt_sha256();
            let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(9100 + u64::from(bad_size)).unwrap();
            let title = rejected.identity();
            assert!(resolver.load_replay(&mut rejected, title.guard(), title.runtime_id,
                &serde_json::to_vec(&bad).unwrap()).is_err(), "a rehashed invalid GAME size is refused");
            assert_eq!(rejected.identity(), title);
        }
        for size in (16..39).rev() {
            request(&mut runtime, SourceViewportAction::MenuDecrease, size);
        }
        let smallest = resolver.save_replay(&runtime).unwrap();
        request(&mut runtime, SourceViewportAction::MenuDecrease, 16);
        request(&mut runtime, SourceViewportAction::KeyboardShrink, 16);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), smallest);
        request(&mut runtime, SourceViewportAction::MenuIncrease, 17);
        let keyboard_limit = resolver.save_replay(&runtime).unwrap();
        request(&mut runtime, SourceViewportAction::KeyboardShrink, 17);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), keyboard_limit);
        request(&mut runtime, SourceViewportAction::MenuIncrease, 18);
        request(&mut runtime, SourceViewportAction::KeyboardShrink, 17);
        request(&mut runtime, SourceViewportAction::KeyboardEnlarge, 18);
        for size in 19..=40 { request(&mut runtime, SourceViewportAction::MenuIncrease, size); }
        request(&mut runtime, SourceViewportAction::MenuDecrease, 39);
        request(&mut runtime, SourceViewportAction::MenuIncrease, 40);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), {
            let mut full = packet.clone();
            full.initial_display_settings.viewport_size = None;
            full.receipt_sha256 = full.compute_receipt_sha256();
            serde_json::to_vec(&full).unwrap()
        }, "returning to40 removes only the optional renderer header field");
        // Receiver globals are real current source inputs, but GAME viewport
        // belongs to the loaded file, unlike the nonserialized Speed value.
        request(&mut runtime, SourceViewportAction::MenuDecrease, 39);
        request(&mut runtime, SourceViewportAction::MenuDecrease, 38);
        let receiver = resolver.source_process_context(&runtime).unwrap();
        let mut warm = GameRuntime::<Mc2CampaignBackend>::title(8983).unwrap();
        let title = warm.identity();
        resolver.load_replay_with_source_context(&mut warm, title.guard(), 8983, &saved, receiver).unwrap();
        assert_eq!(warm.identity().display_settings.viewport_size, 39, "warm restore uses saved GAME size, not receiver38");
        assert_eq!(resolver.save_replay(&warm).unwrap(), saved);
        let id = warm.identity(); warm.resume(id.guard()).unwrap();
        let session = warm.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        warm.reset_panel_transparency_to_level_default();
        assert_eq!(warm.identity().display_settings.viewport_size, 39, "retry retains viewport GAME byte");
        let reset_bytes = resolver.save_replay(&warm).unwrap();
        let mut reset_cold = GameRuntime::<Mc2CampaignBackend>::title(8984).unwrap();
        let title = reset_cold.identity();
        resolver.load_replay(&mut reset_cold, title.guard(), 8984, &reset_bytes).unwrap();
        assert_eq!(reset_cold.identity().display_settings.viewport_size, 39);
        assert_eq!(resolver.save_replay(&reset_cold).unwrap(), reset_bytes);
        assert!(warm.preferences_command(warm.identity().guard(), PreferencesCommand::Cancel).is_err(),
            "viewport control does not relax generic Playing preference gates");
        let id = warm.identity(); let nested = warm.session().unwrap().identity().guard();
        resolver.close_to_title(&mut warm, id.guard(), nested).unwrap();
        let map_bytes = resolver.save_replay(&warm).unwrap();
        let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8985).unwrap();
        let title = map_cold.identity();
        resolver.load_replay(&mut map_cold, title.guard(), 8985, &map_bytes).unwrap();
        assert_eq!(map_cold.identity().display_settings.viewport_size, 39);
        let map = map_cold.identity();
        assert!(map_cold.source_viewport(map.guard(), invalid, SourceViewportAction::MenuDecrease).is_err());
        assert_eq!(map_cold.identity(), map);
        assert_eq!(resolver.save_replay(&map_cold).unwrap(), map_bytes);
        for bad_size in [15, 41] {
            let mut bad: Mc2CampaignMapSave = serde_json::from_slice(&map_bytes).unwrap();
            bad.display_settings.viewport_size = Some(bad_size);
            bad.receipt_sha256 = bad.compute_receipt_sha256();
            let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(9200 + u64::from(bad_size)).unwrap();
            let title = rejected.identity();
            assert!(resolver.load_replay(&mut rejected, title.guard(), title.runtime_id,
                &serde_json::to_vec(&bad).unwrap()).is_err());
            assert_eq!(rejected.identity(), title);
        }
        let loading = resolver.campaign_menu_command(&mut map_cold, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        assert_eq!(loading.display_settings.viewport_size, 39);
        resolver.open_pending(&mut map_cold, loading.guard(), 8985).unwrap();
        assert_eq!(map_cold.identity().display_settings.viewport_size, 39, "real mission entry retains viewport");
    }

    #[test]
    fn source_speed_runs_real_passes_and_orders_process_restore_with_same_tick_actions() {
        use crate::game_runtime::{GameRuntime, RuntimeGuard, RuntimeMode, preferences::PreferencesCommand};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8994).unwrap();
        let title = runtime.identity();
        let invalid = sim_session::SessionGuard { session_id: 8994, generation: 0, expected_tick: 0 };
        assert!(runtime.source_speed(title.guard(), invalid, false).is_err());
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(runtime.source_speed(loading.guard(), invalid, false).is_err());
        resolver.open_pending(&mut runtime, loading.guard(), 8994).unwrap();
        // Detached refusal controls only: no dead/inactive actor is offered
        // as the positive production path below.
        for inactive in [false, true] {
            let mut rejected = runtime.session().unwrap().backend().campaign.clone();
            let slot = usize::from(rejected.simulation().state.entity_index);
            if inactive { rejected.simulation_mut().session.state.live.arena.entities[slot].active = false; }
            else { rejected.simulation_mut().session.state.live.arena.entities[slot].life = -1; }
            let hash = rejected.state_hash();
            assert!(!rejected.simulation_mut().source_speed_action(false).unwrap());
            assert_eq!(rejected.state_hash(), hash);
        }
        let turn = |runtime: &GameRuntime<Mc2CampaignBackend>| runtime.session().unwrap().backend().campaign.simulation().shared_spells().local_player().turn;
        let step = |runtime: &mut GameRuntime<Mc2CampaignBackend>, command: GameCommand, passes: u64| {
            let before = runtime.session().unwrap().backend().campaign.simulation().state;
            let before_turn = turn(runtime);
            let handle = runtime.session().unwrap().backend().campaign.simulation().source_arena().handle(before.entity_index).unwrap();
            let frame = runtime.session().unwrap().backend().campaign.simulation().session.state.live.source_frame_timing_index;
            let inner = runtime.session().unwrap().identity().guard();
            runtime.advance_player_with_preferences(inner, command).unwrap();
            let simulation = runtime.session().unwrap().backend().campaign.simulation();
            assert_eq!(simulation.source_arena().handle(before.entity_index), Some(handle), "same current source player generation");
            assert!(simulation.session.state.live.arena.entities[usize::from(before.entity_index)].life >= 0);
            assert_eq!(simulation.state.tick, before.tick + passes);
            assert_eq!(simulation.state.entity_phase, before.entity_phase.wrapping_add(passes as u8),
                "the actual local player callback visits every UpdateEntities pass");
            assert_eq!(turn(runtime), before_turn.wrapping_add(1), "PlayerEvents executes once");
            assert_eq!(simulation.session.state.live.source_frame_timing_index, frame.wrapping_add(1));
        };
        step(&mut runtime, GameCommand { roll_axis: 90, pitch_axis: 25, ..GameCommand::default() }, 1);
        assert_ne!(runtime.session().unwrap().backend().campaign.simulation().state.roll_accumulator, 0,
            "real input supplies the steering that case7 subsequently clears");
        let source = runtime.identity();
        let inner = runtime.session().unwrap().identity().guard();
        for (outer, nested) in [
            (RuntimeGuard { generation: source.generation + 1, ..source.guard() }, inner),
            (source.guard(), sim_session::SessionGuard { generation: inner.generation + 1, ..inner }),
            (source.guard(), sim_session::SessionGuard { expected_tick: inner.expected_tick + 1, ..inner }),
        ] {
            let bytes = resolver.save_replay(&runtime).unwrap();
            assert!(runtime.source_speed(outer, nested, false).is_err());
            assert_eq!(runtime.identity(), source);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), bytes);
        }
        assert!(runtime.source_speed(source.guard(), inner, false).unwrap());
        assert_eq!(runtime.identity().source_speed_index, 1);
        assert_eq!(runtime.identity().session, source.session, "settings do not dispatch an entity pass");
        let state = runtime.session().unwrap().backend().campaign.simulation().state;
        assert_eq!((state.roll_accumulator, state.pitch_accumulator), (0, 0));
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(), "participant.game_speed_fast");
        let saved = resolver.save_replay(&runtime).unwrap();
        for _ in 0..3 { let _ = runtime.session().unwrap().snapshot(); assert_eq!(resolver.save_replay(&runtime).unwrap(), saved); }
        step(&mut runtime, GameCommand::default(), 4);
        let id = runtime.identity(); let inner = runtime.session().unwrap().identity().guard();
        assert!(runtime.source_speed(id.guard(), inner, true).unwrap());
        assert_eq!(runtime.identity().source_speed_index, 0, "either button leaves a nonzero speed");
        assert!(runtime.source_speed(id.guard(), inner, true).unwrap());
        assert_eq!(runtime.identity().source_speed_index, 2);
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(), "participant.game_speed_super_fast");
        step(&mut runtime, GameCommand::default(), 8);
        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        let inner = runtime.session().unwrap().identity().guard();
        let before = runtime.session().unwrap().backend().campaign.simulation().state;
        let before_turn = turn(&runtime);
        runtime.paused_campaign_frame_timed(paused.guard(), inner, 0, false).unwrap();
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().state.tick, before.tick);
        assert_eq!(turn(&runtime), before_turn.wrapping_add(1));
        assert_eq!(runtime.identity().source_speed_index, 2);
        let original = resolver.save_replay(&runtime).unwrap();
        let packet: Mc2CampaignReplaySave = serde_json::from_slice(&original).unwrap();
        assert!(packet.verify());
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8995).unwrap();
        let cold_title = cold.identity();
        resolver.load_replay(&mut cold, cold_title.guard(), 8995, &original).unwrap();
        assert_eq!(cold.identity().mode, RuntimeMode::Paused);
        assert_eq!(cold.identity().source_speed_index, 0, "cold process does not import auxiliary speed from SLEV");
        assert_eq!(cold.identity().session.as_ref().unwrap().tick, before.tick);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().state, runtime.session().unwrap().backend().campaign.simulation().state);
        let cold_bytes = resolver.save_replay(&cold).unwrap();
        let mut cold_again = GameRuntime::<Mc2CampaignBackend>::title(8996).unwrap();
        let id = cold_again.identity();
        resolver.load_replay(&mut cold_again, id.guard(), 8996, &cold_bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold_again).unwrap(), cold_bytes);
        // Actual receiver control establishes1. Load verifies saved2 first,
        // retains receiver1, then a same-tick input must execute AFTER restore.
        let id = runtime.identity(); let inner = runtime.session().unwrap().identity().guard();
        runtime.source_speed(id.guard(), inner, false).unwrap();
        runtime.source_speed(id.guard(), inner, false).unwrap();
        let receiver = resolver.source_process_context(&runtime).unwrap();
        assert_eq!(receiver.source_speed_index, 1);
        // The public warm-load path captures a live receiver's globals and
        // restores into a distinct fresh Title owner.
        let mut warm = GameRuntime::<Mc2CampaignBackend>::title(8997).unwrap();
        let title = warm.identity();
        resolver.load_replay_with_source_context(&mut warm, title.guard(), 8997, &original, receiver).unwrap();
        assert_eq!(warm.identity().source_speed_index, 1);
        let id = warm.identity(); let inner = warm.session().unwrap().identity().guard();
        warm.source_speed(id.guard(), inner, true).unwrap();
        assert_eq!(warm.identity().source_speed_index, 0);
        let ordered = resolver.save_replay(&warm).unwrap();
        let mut ordered_cold = GameRuntime::<Mc2CampaignBackend>::title(8998).unwrap();
        let title = ordered_cold.identity();
        resolver.load_replay(&mut ordered_cold, title.guard(), 8998, &ordered).unwrap();
        assert_eq!(resolver.save_replay(&ordered_cold).unwrap(), ordered);
        assert_eq!(ordered_cold.identity().source_speed_index, 0);
        // Reset source state rather than persisting this auxiliary in CONFIG.
        let id = warm.identity(); warm.resume(id.guard()).unwrap();
        let id = warm.identity(); let inner = warm.session().unwrap().identity().guard();
        warm.source_speed(id.guard(), inner, true).unwrap();
        assert_eq!(warm.identity().source_speed_index, 2);
        warm.session_mut().unwrap().reset(inner).unwrap();
        assert_eq!(warm.identity().source_speed_index, 0);
        assert!(warm.preferences_command(warm.identity().guard(), PreferencesCommand::Cancel).is_err(), "source control did not relax generic Playing preferences");
    }

    #[test]
    fn source_brightness_guard_fade_config_and_immediate_cold_save_are_atomic() {
        use crate::game_runtime::{GameRuntime, RuntimeGuard, preferences::{PreferenceStore, PreferencesCommand, SourceBrightnessAction}};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let tag = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let profile = std::env::temp_dir().join(format!("mc-source-brightness-{}-{tag}", std::process::id()));
        let path = profile.join("player-preferences.json");
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8990).unwrap();
        let outer = runtime.identity().guard();
        runtime.preferences_command(outer, PreferencesCommand::Install { profile_dir: profile.to_string_lossy().into_owned() }).unwrap();
        let mut preferences = runtime.identity().player_preferences.preferences;
        preferences.brightness = [2, 0, 3];
        // A real CONFIG choice isolates startup brightness from objective
        // speech flashes. The ordinary objective textbox may remain active.
        preferences.speech_enabled = false;
        preferences.show_help = false;
        runtime.preferences_command(outer, PreferencesCommand::Apply { preferences: preferences.clone() }).unwrap();
        let invalid = sim_session::SessionGuard { session_id: 8990, generation: 0, expected_tick: 0 };
        assert!(runtime.source_brightness_preferences(outer, invalid, SourceBrightnessAction::Cycle).is_err());
        let loading = resolver.new_game(&mut runtime, outer).unwrap();
        assert!(runtime.source_brightness_preferences(loading.guard(), invalid, SourceBrightnessAction::Cycle).is_err());
        resolver.open_pending(&mut runtime, loading.guard(), 8990).unwrap();
        runtime.pause(runtime.identity().guard()).unwrap();
        let draw = |runtime: &mut GameRuntime<Mc2CampaignBackend>| {
            let outer = runtime.identity().guard();
            let inner = runtime.session().unwrap().identity().guard();
            runtime.paused_campaign_frame_timed(outer, inner, 0, false).unwrap();
            assert_eq!(runtime.session().unwrap().identity().tick, 0);
        };
        let blocked = |runtime: &mut GameRuntime<Mc2CampaignBackend>| {
            let before = runtime.identity();
            let bytes = resolver.save_replay(runtime).unwrap();
            let file = fs::read(&path).unwrap();
            let inner = runtime.session().unwrap().identity().guard();
            let result = runtime.source_brightness_preferences(before.guard(), inner, SourceBrightnessAction::Cycle).unwrap();
            assert_eq!(result.source_brightness_admitted, Some(false));
            assert_eq!(runtime.identity(), before);
            assert_eq!(resolver.save_replay(runtime).unwrap(), bytes);
            assert_eq!(fs::read(&path).unwrap(), file);
        };
        blocked(&mut runtime);
        for _ in 0..3 { draw(&mut runtime); blocked(&mut runtime); }
        for step in 0..5 { draw(&mut runtime); if step < 4 { blocked(&mut runtime); } }
        assert!(runtime.session().unwrap().backend().source_brightness_admitted());
        assert_eq!(runtime.session().unwrap().backend().source_brightness_slot(), 1, "actual Night owner selects CONFIG byte12");
        let ready = runtime.identity();
        let inner = runtime.session().unwrap().identity().guard();
        let bytes = resolver.save_replay(&runtime).unwrap();
        for (outer, nested) in [
            (RuntimeGuard { generation: ready.generation + 1, ..ready.guard() }, inner),
            (ready.guard(), sim_session::SessionGuard { generation: inner.generation + 1, ..inner }),
            (ready.guard(), sim_session::SessionGuard { expected_tick: inner.expected_tick + 1, ..inner }),
        ] {
            assert!(runtime.source_brightness_preferences(outer, nested, SourceBrightnessAction::Cycle).is_err());
            assert_eq!(runtime.identity(), ready);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), bytes);
        }
        let retained = profile.join("retained.json");
        fs::rename(&path, &retained).unwrap(); fs::create_dir(&path).unwrap();
        assert!(runtime.source_brightness_preferences(ready.guard(), inner, SourceBrightnessAction::Cycle).is_err());
        assert_eq!(runtime.identity(), ready);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), bytes);
        fs::remove_dir(&path).unwrap(); fs::rename(retained, &path).unwrap();
        for action in [SourceBrightnessAction::Decrement, SourceBrightnessAction::Cycle,
            SourceBrightnessAction::Cycle, SourceBrightnessAction::Cycle, SourceBrightnessAction::Cycle,
            SourceBrightnessAction::Increment, SourceBrightnessAction::Cycle] {
            let identity = runtime.identity();
            let before = identity.player_preferences.preferences.clone();
            let inner = runtime.session().unwrap().identity().guard();
            let accepted = runtime.source_brightness_preferences(identity.guard(), inner, action).unwrap();
            assert_eq!(accepted.source_brightness_admitted, Some(true));
            let expected = match action { SourceBrightnessAction::Cycle => (before.brightness[1] + 1) % 5,
                SourceBrightnessAction::Increment => before.brightness[1].saturating_add(1).min(4),
                SourceBrightnessAction::Decrement => before.brightness[1].saturating_sub(1) };
            let mut unchanged = before; unchanged.brightness[1] = expected;
            assert_eq!(accepted.preferences, unchanged);
            assert_eq!(runtime.identity().session, identity.session);
            // Save at the SAME operation boundary, before even one fade draw.
            let saved = resolver.save_replay(&runtime).unwrap();
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8991).unwrap();
            let title = cold.identity();
            resolver.load_replay(&mut cold, title.guard(), 8991, &saved).unwrap();
            assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
            assert_eq!(cold.session().unwrap().snapshot().value, runtime.session().unwrap().snapshot().value);
            assert!(!cold.session().unwrap().backend().source_brightness_admitted());
            let mut reopened = PreferenceStore::default();
            assert_eq!(reopened.command(PreferencesCommand::Install { profile_dir: profile.to_string_lossy().into_owned() }).unwrap().preferences, unchanged);
            blocked(&mut runtime);
            for _ in 0..5 { draw(&mut runtime); }
            assert!(runtime.session().unwrap().backend().source_brightness_admitted());
        }
        // Ordinary Playing does not grant the generic Apply mutation path.
        let id = runtime.identity(); runtime.resume(id.guard()).unwrap();
        assert!(runtime.preferences_command(runtime.identity().guard(), PreferencesCommand::Apply { preferences }).is_err());
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn runtime_panel_transparency_keeps_game_save_and_level_init_lifetimes() {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime, RuntimeMode};
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let ordinary = std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES")
            .map(PathBuf::from).unwrap_or_else(|| generated.join("mc-bhq6-ordinary-20261025-zclu5fjj"));
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
            Mc2CampaignInputs::new(ordinary.join("level4")),
        ]).unwrap();
        let start = |runtime: &mut GameRuntime<Mc2CampaignBackend>, index: usize| {
            let title = runtime.identity();
            let loading = if index == 0 {
                resolver.new_game(runtime, title.guard()).unwrap()
            } else {
                // Declared completed frontier only; no earned playthrough.
                // The real resolver/open/LevelInit uses the unchanged Cave owner.
                let map = runtime.restore_campaign_resolved(title.guard(), CampaignSaveState {
                    definition: resolver.package(resolver.flow.entry_level_id()).unwrap().definition.as_ref().clone(),
                    phase: CampaignMenuPhase::MissionSelect, completed_level_id: None,
                    selected_level_id: Some(resolver.flow.entries()[index].level_id().clone()),
                    completed_levels: resolver.flow.entries()[..index].iter().map(|entry| entry.level_id().clone()).collect(),
                    level_statistics: Vec::new(),
                }, Default::default(), false, |definition, selected| {
                    resolver.exact_package_for_definition(definition)?;
                    Ok(Arc::clone(&resolver.package(selected).unwrap().definition))
                }).unwrap();
                resolver.campaign_menu_command(runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap()
            };
            let invalid = sim_session::SessionGuard { session_id: title.runtime_id, generation: 1, expected_tick: 0 };
            assert!(runtime.toggle_panel_transparency(loading.guard(), invalid).is_err());
            assert!(runtime.toggle_flat_shading(loading.guard(), invalid).is_err());
            assert_eq!(runtime.identity(), loading);
            resolver.open_pending(runtime, loading.guard(), title.runtime_id).unwrap()
        };
        for (index, map_default) in [(0, false), (3, true)] {
            let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8890 + index as u64).unwrap();
            let title = runtime.identity();
            let invalid = sim_session::SessionGuard { session_id: title.runtime_id, generation: 1, expected_tick: 0 };
            assert!(runtime.toggle_panel_transparency(title.guard(), invalid).is_err());
            assert!(runtime.toggle_flat_shading(title.guard(), invalid).is_err());
            assert_eq!(runtime.identity(), title);
            let playing = start(&mut runtime, index);
            assert_eq!(playing.display_settings.panels_opaque, map_default);
            assert!(!playing.display_settings.flat_shading);
            let initial_save = resolver.save_replay(&runtime).unwrap();
            // Format control for an old omitted panel field: retain all real
            // owner bytes/receipts except the new optional header field.
            let mut legacy: Mc2CampaignReplaySave = serde_json::from_slice(&initial_save).unwrap();
            legacy.initial_display_settings.panels_opaque = None;
            legacy.receipt_sha256 = legacy.compute_receipt_sha256();
            let mut old_cold = GameRuntime::<Mc2CampaignBackend>::title(8900 + index as u64).unwrap();
            let title = old_cold.identity();
            resolver.load_replay(&mut old_cold, title.guard(), title.runtime_id, &serde_json::to_vec(&legacy).unwrap()).unwrap();
            assert_eq!(old_cold.identity().display_settings.panels_opaque, map_default);
            assert!(!old_cold.identity().display_settings.flat_shading);
            let nested = runtime.session().unwrap().identity().guard();
            runtime.toggle_flat_shading(playing.guard(), nested).unwrap();
            assert!(runtime.identity().display_settings.flat_shading);
            assert_eq!(runtime.identity().session, playing.session);
            let flat_notice = runtime.session().unwrap().backend().participant_notifications();
            assert_eq!(flat_notice.len(), 1);
            assert_eq!(flat_notice[0].kind.as_str(), "participant.flat_shading_on");
            assert_eq!(flat_notice[0].remaining_frames, 50);
            runtime.toggle_icons_and_map(playing.guard(), nested).unwrap();
            let icons = runtime.identity().display_settings;
            runtime.toggle_panel_transparency(playing.guard(), nested).unwrap();
            assert_eq!(runtime.identity().session, playing.session);
            assert_eq!(runtime.identity().display_settings.panels_opaque, !map_default);
            assert_eq!((runtime.identity().display_settings.minimap, runtime.identity().display_settings.top_bar),
                (icons.minimap, icons.top_bar));
            let notice = runtime.session().unwrap().backend().participant_notifications();
            assert_eq!(notice.len(), 1);
            assert_eq!(notice[0].kind.as_str(), if map_default { "participant.panel_transparency_on" } else { "participant.panel_transparency_off" });
            assert_eq!(notice[0].remaining_frames, 50);
            let simulation = runtime.session().unwrap().backend().campaign.simulation();
            let color = usize::from(simulation.shared_spells().local_player().player_color_index());
            assert_eq!(simulation.player_lifecycle_notifications().entries()[color].state, 3);
            let paused = runtime.pause(playing.guard()).unwrap();
            let nested = runtime.session().unwrap().identity().guard();
            runtime.toggle_flat_shading(paused.guard(), nested).unwrap();
            assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(), "participant.flat_shading_off");
            runtime.toggle_flat_shading(paused.guard(), nested).unwrap();
            runtime.toggle_panel_transparency(paused.guard(), nested).unwrap();
            runtime.toggle_panel_transparency(paused.guard(), nested).unwrap();
            let before = runtime.identity();
            let bytes = resolver.save_replay(&runtime).unwrap();
            let mut bad: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
            bad.initial_display_settings.panels_opaque = Some(!map_default);
            bad.receipt_sha256 = bad.compute_receipt_sha256();
            let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(8940 + index as u64).unwrap();
            let title = rejected.identity();
            let title_bytes = resolver.save_replay(&rejected).unwrap();
            assert!(resolver.load_replay(&mut rejected, title.guard(), title.runtime_id,
                &serde_json::to_vec(&bad).unwrap()).is_err(), "rehashed header cannot change LevelInit policy");
            assert_eq!(rejected.identity(), title);
            assert_eq!(resolver.save_replay(&rejected).unwrap(), title_bytes);
            for (outer, inner) in [
                (crate::game_runtime::RuntimeGuard { generation: before.generation + 1, ..before.guard() }, nested),
                (before.guard(), sim_session::SessionGuard { generation: nested.generation + 1, ..nested }),
                (before.guard(), sim_session::SessionGuard { expected_tick: nested.expected_tick + 1, ..nested }),
            ] {
                assert!(runtime.toggle_panel_transparency(outer, inner).is_err());
                assert!(runtime.toggle_flat_shading(outer, inner).is_err());
                assert_eq!(runtime.identity(), before);
                assert_eq!(resolver.save_replay(&runtime).unwrap(), bytes);
            }
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8910 + index as u64).unwrap();
            let title = cold.identity();
            resolver.load_replay(&mut cold, title.guard(), title.runtime_id, &bytes).unwrap();
            assert_eq!(cold.identity().mode, RuntimeMode::Paused);
            assert_eq!(cold.identity().display_settings, before.display_settings);
            assert_eq!(cold.session().unwrap().backend().participant_notifications(), runtime.session().unwrap().backend().participant_notifications());
            assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
            let session_guard = cold.session().unwrap().identity().guard();
            cold.presentation_frame(cold.identity().guard(), session_guard, false).unwrap();
            assert_eq!(cold.session().unwrap().backend().participant_notifications()[0].remaining_frames, 50);
            for remaining in (0..50).rev() {
                cold.presentation_frame(cold.identity().guard(), session_guard, true).unwrap();
                assert_eq!(cold.session().unwrap().backend().participant_notifications()[0].remaining_frames, remaining);
            }
            cold.presentation_frame(cold.identity().guard(), session_guard, true).unwrap();
            assert!(cold.session().unwrap().backend().participant_notifications().is_empty());
            let identity = cold.identity();
            cold.resume(identity.guard()).unwrap();
            let session = cold.session_mut().unwrap();
            session.reset(session.identity().guard()).unwrap();
            cold.reset_panel_transparency_to_level_default();
            assert_eq!(cold.identity().display_settings.panels_opaque, map_default);
            assert!(cold.identity().display_settings.flat_shading, "LevelInit/retry preserves flat GAME byte");
            assert_eq!((cold.identity().display_settings.minimap, cold.identity().display_settings.top_bar),
                (icons.minimap, icons.top_bar));
            assert_eq!(cold.identity().session.as_ref().unwrap().tick, 0);
            let reset_save = resolver.save_replay(&cold).unwrap();
            let mut restored = GameRuntime::<Mc2CampaignBackend>::title(8920 + index as u64).unwrap();
            let title = restored.identity();
            resolver.load_replay(&mut restored, title.guard(), title.runtime_id, &reset_save).unwrap();
            assert_eq!(restored.identity().display_settings, cold.identity().display_settings);
            // A detached GAME map retains the accepted flag. Its next real
            // entry runs LevelInit and restores that destination's default.
            let id = cold.identity();
            let nested = cold.session().unwrap().identity().guard();
            cold.toggle_panel_transparency(id.guard(), nested).unwrap();
            cold.close(id.guard(), nested).unwrap();
            let map_bytes = resolver.save_replay(&cold).unwrap();
            let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8930 + index as u64).unwrap();
            let title = map_cold.identity();
            resolver.load_replay(&mut map_cold, title.guard(), title.runtime_id, &map_bytes).unwrap();
            assert_eq!(map_cold.identity().display_settings.panels_opaque, !map_default);
            let map = map_cold.identity();
            assert!(map_cold.toggle_panel_transparency(map.guard(), invalid).is_err());
            assert!(map_cold.toggle_flat_shading(map.guard(), invalid).is_err());
            assert_eq!(map_cold.identity(), map);
            assert_eq!(resolver.save_replay(&map_cold).unwrap(), map_bytes);
            let loading = resolver.campaign_menu_command(&mut map_cold, map.guard(), CampaignMenuCommand::StartMission).unwrap();
            resolver.open_pending(&mut map_cold, loading.guard(), map.runtime_id).unwrap();
            assert_eq!(map_cold.identity().display_settings.panels_opaque, map_default);
            assert!(map_cold.identity().display_settings.flat_shading, "mission entry preserves flat GAME byte");
        }
    }

    #[test]
    fn runtime_display_toggle_replays_same_slot_notice_and_saved_global_flags() {
        use crate::game_runtime::{DisplaySettings, GameRuntime, RuntimeMode};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8860).unwrap();
        assert_eq!(runtime.identity().display_settings, DisplaySettings::default());
        let title = runtime.identity();
        let invalid_session = sim_session::SessionGuard { session_id: 8860, generation: 1, expected_tick: 0 };
        let title_save = resolver.save_replay(&runtime).unwrap();
        assert!(runtime.toggle_icons_and_map(title.guard(), invalid_session).is_err());
        assert_eq!(runtime.identity(), title);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), title_save);
        assert!(serde_json::from_slice::<serde_json::Value>(&title_save).unwrap().get("display_settings").is_none());
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(runtime.toggle_icons_and_map(loading.guard(), invalid_session).is_err());
        assert_eq!(runtime.identity(), loading);
        resolver.open_pending(&mut runtime, loading.guard(), 8860).unwrap();
        let initial = runtime.identity();
        let initial_save = resolver.save_replay(&runtime).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&initial_save).unwrap()["initial_display_settings"],
            serde_json::json!({"minimap": true, "top_bar": true, "panels_opaque": false}));
        let session_guard = runtime.session().unwrap().identity().guard();
        runtime.toggle_icons_and_map(initial.guard(), session_guard).unwrap();
        assert_eq!(runtime.identity().generation, initial.generation);
        assert_eq!(runtime.identity().session, initial.session);
        assert_eq!(runtime.identity().display_settings, DisplaySettings { minimap: false, top_bar: false, panels_opaque: false, flat_shading: false, viewport_size: 40,..DisplaySettings::default() });
        let notices = runtime.session().unwrap().backend().participant_notifications();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].is_local);
        assert_eq!(notices[0].kind.as_str(), "participant.icons_map_hidden");
        assert_eq!(notices[0].remaining_frames, 50);
        let before = runtime.identity();
        let before_save = resolver.save_replay(&runtime).unwrap();
        for (outer, nested) in [
            (initial.guard(), sim_session::SessionGuard { generation: session_guard.generation + 1, ..session_guard }),
            (initial.guard(), sim_session::SessionGuard { expected_tick: session_guard.expected_tick + 1, ..session_guard }),
            (crate::game_runtime::RuntimeGuard { generation: initial.generation + 1, ..initial.guard() }, session_guard),
        ] {
            assert!(runtime.toggle_icons_and_map(outer, nested).is_err());
            assert_eq!(runtime.identity(), before);
            assert_eq!(resolver.save_replay(&runtime).unwrap(), before_save);
        }
        runtime.presentation_frame(before.guard(), session_guard, false).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications(), notices);
        let paused = runtime.pause(before.guard()).unwrap();
        let session_guard = runtime.session().unwrap().identity().guard();
        runtime.toggle_icons_and_map(paused.guard(), session_guard).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].kind.as_str(), "participant.icons_map_visible");
        runtime.toggle_icons_and_map(paused.guard(), session_guard).unwrap();
        assert_eq!(runtime.session().unwrap().backend().participant_notifications().len(), 1);
        for _ in 0..7 {
            runtime.presentation_frame(paused.guard(), session_guard, true).unwrap();
        }
        assert_eq!(runtime.session().unwrap().backend().participant_notifications()[0].remaining_frames, 43);
        let saved = resolver.save_replay(&runtime).unwrap();
        let saved_hash = runtime.session().unwrap().snapshot().value.state_hash;
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8861).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8861, &saved).unwrap();
        assert_eq!(cold.identity().mode, RuntimeMode::Paused);
        assert_eq!(cold.identity().display_settings, runtime.identity().display_settings);
        assert_eq!(cold.session().unwrap().snapshot().value.state_hash, saved_hash);
        assert_eq!(cold.session().unwrap().backend().participant_notifications(), runtime.session().unwrap().backend().participant_notifications());
        assert_eq!(resolver.save_replay(&cold).unwrap(), saved);
        let cold_identity = cold.identity();
        let cold_guard = cold.session().unwrap().identity().guard();
        for remaining in (0..43).rev() {
            cold.presentation_frame(cold_identity.guard(), cold_guard, true).unwrap();
            assert_eq!(cold.session().unwrap().backend().participant_notifications()[0].remaining_frames, remaining);
        }
        cold.presentation_frame(cold_identity.guard(), cold_guard, true).unwrap();
        assert!(cold.session().unwrap().backend().participant_notifications().is_empty());
        assert_eq!(cold.identity(), cold_identity, "presentation does not advance either guarded owner");
        cold.resume(cold_identity.guard()).unwrap();
        let session = cold.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert!(!cold.identity().display_settings.minimap, "retry does not run source SetKeysDefault");
        let reset_save = resolver.save_replay(&cold).unwrap();
        let reset_json: serde_json::Value = serde_json::from_slice(&reset_save).unwrap();
        assert_eq!(reset_json["initial_display_settings"], serde_json::json!({"minimap": false, "top_bar": false, "panels_opaque": false}));
        let mut reset_cold = GameRuntime::<Mc2CampaignBackend>::title(8862).unwrap();
        let title = reset_cold.identity();
        resolver.load_replay(&mut reset_cold, title.guard(), 8862, &reset_save).unwrap();
        assert_eq!(reset_cold.identity().display_settings, cold.identity().display_settings);
        assert_eq!(resolver.save_replay(&reset_cold).unwrap(), reset_save);

        // Source GAME settings also survive detached map/Title saves. This
        // retained display carrier is not a profile/CONFIG setting.
        let outer = cold.identity().guard();
        let nested = cold.session().unwrap().identity().guard();
        cold.close(outer, nested).unwrap();
        let map_save = resolver.save_replay(&cold).unwrap();
        let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8863).unwrap();
        let title = map_cold.identity();
        resolver.load_replay(&mut map_cold, title.guard(), 8863, &map_save).unwrap();
        assert_eq!(map_cold.identity().mode, RuntimeMode::Campaign);
        assert_eq!(map_cold.identity().display_settings, cold.identity().display_settings);
        let map_identity = map_cold.identity();
        assert!(map_cold.toggle_icons_and_map(map_identity.guard(), invalid_session).is_err());
        assert_eq!(map_cold.identity(), map_identity);
        assert_eq!(resolver.save_replay(&map_cold).unwrap(), map_save);
        let mut bad: serde_json::Value = serde_json::from_slice(&map_save).unwrap();
        bad["display_settings"]["minimap"] = serde_json::json!(true);
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(8864).unwrap();
        let before = rejected.identity();
        let before_save = resolver.save_replay(&rejected).unwrap();
        assert!(resolver.load_replay(&mut rejected, before.guard(), 8864, &serde_json::to_vec(&bad).unwrap()).is_err());
        assert_eq!(rejected.identity(), before);
        assert_eq!(resolver.save_replay(&rejected).unwrap(), before_save);
    }

    #[test]
    fn fresh_help_preference_matches_reset_baseline_and_replays_at_operation_zero() {
        use crate::game_runtime::GameRuntime;
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8849).unwrap();
        let title = runtime.identity();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8849).unwrap();
        let zero_save = resolver.save_replay(&runtime).unwrap();
        let mut zero_cold = GameRuntime::<Mc2CampaignBackend>::title(8851).unwrap();
        let title = zero_cold.identity();
        resolver.load_replay(&mut zero_cold, title.guard(), 8851, &zero_save).unwrap();
        zero_cold.session_mut().unwrap().backend_mut().hydrate_fresh_help_preference(false);
        assert!(zero_cold.session().unwrap().backend().help_enabled(), "cold v8 is never a fresh owner");
        assert_eq!(resolver.save_replay(&zero_cold).unwrap(), zero_save);
        let mut invalid: Mc2CampaignReplaySave = serde_json::from_slice(&zero_save).unwrap();
        invalid.help_preference_changes.extend([
            Mc2HelpPreferenceChange { before_operation: 0, enabled: false },
            Mc2HelpPreferenceChange { before_operation: 0, enabled: true },
        ]);
        invalid.receipt_sha256 = invalid.compute_receipt_sha256();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(8852).unwrap();
        let before = rejected.identity();
        let before_save = resolver.save_replay(&rejected).unwrap();
        assert!(resolver.load_replay(&mut rejected, before.guard(), 8852,
            &serde_json::to_vec(&invalid).unwrap()).is_err(), "third zero-operation help change exceeds source boundary");
        assert_eq!(rejected.identity(), before);
        assert_eq!(resolver.save_replay(&rejected).unwrap(), before_save);
        let session = runtime.session_mut().unwrap();
        assert!(session.backend().help_enabled());
        assert_eq!(session.backend().help_preference_changes,
            [Mc2HelpPreferenceChange { before_operation: 0, enabled: true }]);
        let baseline = session.snapshot().value;
        session.step(guard(session), GameCommand::default()).unwrap();
        session.reset(guard(session)).unwrap();
        assert_eq!(session.snapshot().value.state_hash, baseline.state_hash);
        assert_eq!(session.snapshot().value.terrain_hash, baseline.terrain_hash);
        assert!(session.backend().help_enabled());
        assert_eq!(session.backend().help_preference_changes,
            [Mc2HelpPreferenceChange { before_operation: 0, enabled: true }]);
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8850).unwrap();
        let title = cold.identity();
        resolver.load_replay(&mut cold, title.guard(), 8850, &saved).unwrap();
        assert_eq!(cold.session().unwrap().snapshot().value.state_hash, baseline.state_hash);
        assert!(cold.session().unwrap().backend().help_enabled());
    }

    #[test]
    fn cave_and_actor_collision_history_replays_verified_prefix_and_reopens_new_boundary() {
        use crate::game_runtime::GameRuntime;

        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        for prefix in [0, 2] {
            let mut historical = GameRuntime::<Mc2CampaignBackend>::title(9700 + prefix).unwrap();
            let guard = historical.identity().guard();
            let loading = resolver.new_game(&mut historical, guard).unwrap();
            resolver.open_pending(&mut historical, loading.guard(), 9700 + prefix).unwrap();
            historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
                .set_replay_legacy_cave_physics(true);
            historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
                .set_replay_legacy_cave_collision_extent(true);
            historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
                .set_replay_legacy_actor_collision_height(true);
            historical.session_mut().unwrap().backend_mut().campaign.simulation_mut()
                .set_replay_legacy_house_demolition_source_order(true);
            for _ in 0..prefix {
                let session = historical.session_mut().unwrap();
                session.step(session.identity().guard(), GameCommand::default()).unwrap();
            }
            let expected = historical.session().unwrap().backend().snapshot();
            let mut old: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&historical).unwrap()).unwrap();
            assert_eq!(old.operations.len(), prefix as usize);
            old.cave_physics_start_operation = None;
            old.cave_flight_clearance_start_operation = None;
            old.actor_collision_height_start_operation = None;
            old.house_demolition_source_order_start_operation = None;
            old.receipt_sha256 = old.compute_receipt_sha256();
            assert!(old.verify(), "an unmarked historical envelope retains its receipt");
            let mut restored = GameRuntime::<Mc2CampaignBackend>::title(9800 + prefix).unwrap();
            let title = restored.identity();
            resolver.load_replay(&mut restored, title.guard(), 9800 + prefix,
                &serde_json::to_vec(&old).unwrap()).unwrap();
            assert_eq!(restored.session().unwrap().backend().snapshot(), expected);
            let resumed: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&restored).unwrap()).unwrap();
            assert_eq!(resumed.cave_physics_start_operation, Some(prefix as usize));
            assert_eq!(resumed.cave_flight_clearance_start_operation, Some(prefix as usize));
            assert_eq!(resumed.actor_collision_height_start_operation, Some(prefix as usize));
            assert_eq!(resumed.house_demolition_source_order_start_operation, Some(prefix as usize));
            assert!(!restored.session().unwrap().backend().campaign.simulation().session.replay_policy.legacy_actor_collision_height);
            assert!(!restored.session().unwrap().backend().campaign.simulation().session.replay_policy.legacy_house_demolition_source_order);
            let session = restored.session_mut().unwrap();
            session.step(session.identity().guard(), GameCommand::default()).unwrap();
            let continued = resolver.save_replay(&restored).unwrap();
            let packet: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
            assert_eq!(packet.cave_physics_start_operation, Some(prefix as usize));
            assert_eq!(packet.cave_flight_clearance_start_operation, Some(prefix as usize));
            assert_eq!(packet.actor_collision_height_start_operation, Some(prefix as usize));
            assert_eq!(packet.house_demolition_source_order_start_operation, Some(prefix as usize));
            assert_eq!(&packet.operations[..prefix as usize], old.operations.as_slice());
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(9900 + prefix).unwrap();
            let title = cold.identity();
            resolver.load_replay(&mut cold, title.guard(), 9900 + prefix, &continued).unwrap();
            assert_eq!(cold.session().unwrap().backend().snapshot(), restored.session().unwrap().backend().snapshot());
            let mut bad = packet;
            bad.actor_collision_height_start_operation = Some(bad.operations.len() + 1);
            bad.receipt_sha256 = bad.compute_receipt_sha256();
            let before = cold.identity();
            assert!(resolver.load_replay(&mut cold, before.guard(), 9900 + prefix,
                &serde_json::to_vec(&bad).unwrap()).is_err());
            assert_eq!(cold.identity(), before, "invalid boundary cannot replace the receiver");
        }
    }

    #[test]
    fn exact_replay_checkpoint_matches_independent_cold_replay_and_next_turn() {
        use crate::game_runtime::GameRuntime;
        let inputs = || [
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ];
        let resolver = Mc2RuntimePackageResolver::load(inputs()).unwrap();
        let independent = Mc2RuntimePackageResolver::load(inputs()).unwrap();
        let mut source = GameRuntime::<Mc2CampaignBackend>::title(10001).unwrap();
        let source_guard = source.identity().guard();
        let loading = resolver.new_game(&mut source, source_guard).unwrap();
        resolver.open_pending(&mut source, loading.guard(), 10001).unwrap();
        {
            let session = source.session_mut().unwrap();
            session.reset(session.identity().guard()).unwrap();
            assert_ne!(session.backend().campaign.generation(), 0);
        }
        for _ in 0..3 {
            let session = source.session_mut().unwrap();
            session.step(session.identity().guard(), GameCommand::default()).unwrap();
        }
        let saved = resolver.save_replay(&source).unwrap();
        assert!(resolver.replay_checkpoint(&saved).is_some(), "a quiescent local save has an exact checkpoint");
        assert!(independent.replay_checkpoint(&saved).is_none());
        let mut changed = saved.clone();
        changed.push(b' ');
        assert!(resolver.replay_checkpoint(&changed).is_none(), "only exact bytes hit");
        let mut fast = GameRuntime::<Mc2CampaignBackend>::title(10002).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(10003).unwrap();
        let fast_guard = fast.identity().guard();
        let cold_guard = cold.identity().guard();
        resolver.load_replay(&mut fast, fast_guard, 10002, &saved).unwrap();
        independent.load_replay(&mut cold, cold_guard, 10003, &saved).unwrap();
        assert_eq!(fast.session().unwrap().backend().snapshot(), cold.session().unwrap().backend().snapshot());
        for runtime in [&mut fast, &mut cold] {
            let session = runtime.session_mut().unwrap();
            session.step(session.identity().guard(), GameCommand::default()).unwrap();
        }
        assert_eq!(fast.session().unwrap().backend().snapshot(), cold.session().unwrap().backend().snapshot());
        assert_eq!(resolver.save_replay(&fast).unwrap(), independent.save_replay(&cold).unwrap());

        // A corrupt in-process candidate must not block a valid disk save.
        resolver.forget_replay_checkpoint(&saved);
        resolver.remember_replay_checkpoint(&saved, fast.session().unwrap().backend().clone(), source.identity().display_settings);
        let mut retried = GameRuntime::<Mc2CampaignBackend>::title(10004).unwrap();
        let guard = retried.identity().guard();
        resolver.load_replay(&mut retried, guard, 10004, &saved).unwrap();
        assert!(resolver.replay_checkpoint(&saved).is_none(), "a failed cached receipt is evicted");
        assert_eq!(retried.session().unwrap().backend().snapshot(), source.session().unwrap().backend().snapshot());
    }
