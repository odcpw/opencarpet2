

    #[test]
    fn runtime_loading_presentation_binds_installed_identity_and_cancel() {
        use crate::game_runtime::{GameRuntime, RuntimeMode, RuntimeTransitionError};
        let mut resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq8-level1-collision-v5-night"),
            ),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(195).unwrap();
        let title = runtime.identity();
        assert!(matches!(
            resolver.loading_presentation(&runtime, title.guard()),
            Err(RuntimeTransitionError::InvalidMode { .. })
        ));
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, title.guard()),
            Err(RuntimeTransitionError::InvalidMode { .. })
        ));
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, loading.guard()),
            Err(RuntimeTransitionError::InvalidMode { .. })
        ));
        let first = resolver
            .loading_presentation(&runtime, loading.guard())
            .unwrap();
        assert_eq!(first.environment, "night");
        assert_eq!(first.artwork_profile, "ordinary");
        assert_eq!(first.source_selection, CampaignSelection::LEVEL1);
        assert_eq!(
            serde_json::to_value(&first).unwrap()["source_selection"],
            serde_json::json!({"external_level":1,"internal_level":0,"map_type_id":1})
        );
        assert_eq!(first.cue_id, loading.presentation.cue_id);
        let manifest: serde_json::Value = serde_json::from_slice(
            &fs::read(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq8-level1-collision-v5-night/manifest.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            first.source_package_sha256,
            manifest["package_sha256"].as_str().unwrap()
        );
        assert_eq!(
            first.runtime_capture_sha256,
            manifest["files"]["runtime.bin"]["sha256"].as_str().unwrap()
        );
        assert_eq!(
            serde_json::to_value(&first).unwrap()["definition_revision"],
            first.definition_revision.to_string()
        );
        assert_eq!(runtime.identity(), loading);
        assert!(runtime.session().is_none());
        assert!(matches!(
            resolver.loading_presentation(&runtime, title.guard()),
            Err(RuntimeTransitionError::Guard(_))
        ));
        assert!(matches!(
            resolver.cancel_loading(&mut runtime, title.guard()),
            Err(RuntimeTransitionError::Guard(_))
        ));
        assert_eq!(runtime.identity(), loading);

        let entry = resolver.flow.entry_level_id().clone();
        let original = Arc::clone(&resolver.by_level[&entry].definition);
        resolver.by_level.get_mut(&entry).unwrap().definition =
            Arc::new(reissue_at_revision(&original, original.revision() + 1).unwrap());
        assert!(matches!(
            resolver.loading_presentation(&runtime, loading.guard()),
            Err(RuntimeTransitionError::InvalidRuntimeFlow { .. })
        ));
        assert_eq!(runtime.identity(), loading);
        resolver.by_level.get_mut(&entry).unwrap().definition = original;
        assert_eq!(
            resolver
                .loading_presentation(&runtime, loading.guard())
                .unwrap(),
            first
        );

        let title = resolver
            .cancel_loading(&mut runtime, loading.guard())
            .unwrap();
        assert_eq!(title.mode, RuntimeMode::Title);
        assert!(runtime.session().is_none());
        let retry = resolver.new_game(&mut runtime, title.guard()).unwrap();
        assert_eq!(
            resolver
                .loading_presentation(&runtime, retry.guard())
                .unwrap(),
            first
        );
        let playing = resolver
            .open_pending(&mut runtime, retry.guard(), 195)
            .unwrap();
        assert_eq!(playing.mode, RuntimeMode::Playing);
        let active = resolver
            .active_entry_presentation(&runtime, playing.guard())
            .unwrap();
        assert_eq!(active.level_id, first.level_id);
        assert_eq!(active.source_selection, first.source_selection);
        assert_eq!(active.package_graph_hash, first.package_graph_hash);
        assert_eq!(active.definition_hash, first.definition_hash);
        assert_eq!(active.environment, first.environment);
        assert_eq!(active.artwork_profile, first.artwork_profile);
        assert_eq!(active.cue_id, playing.presentation.cue_id);
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, retry.guard()),
            Err(RuntimeTransitionError::Guard(_))
        ));
        let original = Arc::clone(&resolver.by_level[&entry].definition);
        resolver.by_level.get_mut(&entry).unwrap().definition =
            Arc::new(reissue_at_revision(&original, original.revision() + 1).unwrap());
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, playing.guard()),
            Err(RuntimeTransitionError::InvalidRuntimeFlow { .. })
        ));
        assert_eq!(runtime.identity(), playing);
        resolver.by_level.get_mut(&entry).unwrap().definition = original;
        {
            let session = runtime.session_mut().unwrap();
            session.step(guard(session), GameCommand::default()).unwrap();
        }
        let advanced = runtime.identity();
        assert!(advanced.session.as_ref().unwrap().tick > 0);
        let paused = runtime.pause(advanced.guard()).unwrap();
        let before = resolver.save_replay(&runtime).unwrap();
        let paused_binding = resolver.active_entry_presentation(&runtime, paused.guard()).unwrap();
        assert_eq!(paused_binding, active);
        assert_eq!(runtime.identity(), paused);
        assert_eq!(resolver.save_replay(&runtime).unwrap(), before,
            "observing the paused active binding changes no replay or state");
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, advanced.guard()),
            Err(RuntimeTransitionError::Guard(_))
        ));
        let original = Arc::clone(&resolver.by_level[&entry].definition);
        resolver.by_level.get_mut(&entry).unwrap().definition =
            Arc::new(reissue_at_revision(&original, original.revision() + 1).unwrap());
        assert!(matches!(
            resolver.active_entry_presentation(&runtime, paused.guard()),
            Err(RuntimeTransitionError::InvalidRuntimeFlow { .. })
        ));
        assert_eq!(runtime.identity(), paused);
        resolver.by_level.get_mut(&entry).unwrap().definition = original;
        assert_eq!(resolver.save_replay(&runtime).unwrap(), before);
    }

    #[test]
    fn actual_source_thirty_package_opens_with_its_canonical_secret_selection() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-paj2-source30-campaign-package");
        let definition =
            Arc::new(load_mc2_campaign(&package, &default_catalog().unwrap()).unwrap());
        let flow = definition.runtime_flow().unwrap();
        assert_eq!(
            flow.bound_level_id().as_str(),
            "level.magic_carpet_2.karakir"
        );
        assert_eq!(flow.secret_entries().len(), 1);
        assert_eq!(
            flow.secret_entries()[0].origin_level_id().as_str(),
            "level.magic_carpet_2.t_klom"
        );
        assert_eq!(
            CampaignDescriptor::declared_selection(&package).unwrap(),
            CampaignSelection::secret_destination(30).unwrap()
        );
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&definition),
            7190,
            Mc2CampaignInputs::new(&package),
        )
        .unwrap();
        assert_eq!(
            session.definition().definition_hash(),
            definition.definition_hash()
        );
        let before = session.identity();
        session
            .step(before.guard(), GameCommand::default())
            .unwrap();
        assert!(session.identity().tick > before.tick);
        // Preserve the real secret package, default actor, and ordinary
        // scheduling. These menu commands do not grant a parent frontier,
        // portal entry, objective completion, or outer return frame.
        use sim_session::AbandonAction;
        let player = session.backend().campaign.simulation().state.entity_index;
        let local = session
            .backend()
            .campaign
            .simulation()
            .runtime()
            .local_player_slot;
        let player_handle = session
            .backend()
            .campaign
            .simulation()
            .source_arena()
            .handle(player)
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .source_player_result
                .raw_word(),
            0
        );
        let mut confirm_guard = None;
        for (action, admitted, result_word) in [
            (AbandonAction::ConfirmAbandon, false, 0_u16),
            (AbandonAction::OpenAbandonConfirmation, true, 0),
            (AbandonAction::ConfirmAbandon, true, 0x0018),
        ] {
            let command_guard = session.identity().guard();
            if result_word == 0x0018 {
                confirm_guard = Some(command_guard);
            }
            let before_header = session
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .source_player_result
                .raw_headers()[usize::from(local)];
            let observed = session
                .step(
                    command_guard,
                    GameCommand {
                        abandon_action: Some(action),
                        ..Default::default()
                    },
                )
                .unwrap();
            let menu = observed.value.source_menu_admission.unwrap();
            assert_eq!(
                (menu.action, menu.admitted, menu.tick),
                (action, admitted, observed.identity.tick)
            );
            assert!(!observed.value.return_to_title_requested);
            let sim = session.backend().campaign.simulation();
            let result = sim.session.state.live.source_player_result;
            assert_eq!(result.source_player_slot(), u16::from(local));
            assert_eq!(result.raw_word(), result_word);
            assert_eq!(
                result.raw_headers()[usize::from(local)] & 0xffff,
                before_header & 0xffff
            );
            assert_eq!(sim.secret_banishment_result(), result_word == 0x0018);
            assert!(!sim.ordinary_banishment_result());
            assert!(!result.is_secret_banishment_for(u16::from(local) + 1));
            assert_eq!(sim.source_arena().handle(player), Some(player_handle));
            assert_eq!(sim.runtime().player_inputs[usize::from(local)].opcode, 0);
            assert!(!sim.level_exit_sequence().complete);
            // Source PlayerEvents1D produces18; it is neither the normal
            // action12 exit10 nor the action11 entry/continuation26. The
            // separate portal carrier must not acquire a fabricated result.
            assert_eq!(sim.level_exit_sequence().result_code, 0);
        }
        let before_duplicate = session.snapshot();
        assert!(
            session
                .step(
                    confirm_guard.unwrap(),
                    GameCommand {
                        abandon_action: Some(AbandonAction::ConfirmAbandon),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert_eq!(session.snapshot(), before_duplicate);
        let confirmed_word = session
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .source_player_result
            .raw_word();
        // Reading the result never consumes it. The guarded outer secret-frame
        // owner performs that transfer; a stale request cannot publish it twice.
        for _ in 0..2 {
            assert!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .secret_banishment_result()
            );
        }
        let old_identity = session.identity();
        session.reset(old_identity.guard()).unwrap();
        assert!(session.identity().generation > old_identity.generation);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .source_player_result
                .raw_word(),
            0
        );
        assert!(
            !session
                .backend()
                .campaign
                .simulation()
                .secret_banishment_result()
        );
        let reset = session.snapshot();
        assert!(
            session
                .step(old_identity.guard(), GameCommand::default())
                .is_err()
        );
        assert_eq!(session.snapshot(), reset);
        eprintln!(
            "source30publicbanish: player={player_handle:?} sourceplayer={local} confirmed_raw={confirmed_word:#06x} stale-request=refused reset_raw=0 resetgeneration={}",
            session.identity().generation
        );
    }

    // The installed catalog and arriving parent frontier are declared inputs.
    // The mission completer must earn its last mana increment and use its real
    // exit; this helper cannot manufacture a completion or a portal entry.
    pub(crate) fn assert_actual_secret_completed_return(
        source: u16,
        complete: fn(&mut GameSession<Mc2CampaignBackend>) -> u8,
    ) {
        use crate::game_runtime::{
            CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime,
            RuntimeMode, RuntimeTransitionError, SecretTransitionKind,
        };
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let destination = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(source).unwrap(),
        ).unwrap();
        let secret_level = destination.definition.runtime_flow().unwrap().bound_level_id().clone();
        let entry = resolver.flow().secret_entry(&secret_level).unwrap();
        let origin = entry.origin_level_id().clone();
        let origin_index = resolver.flow().entries().iter()
            .position(|entry| entry.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|entry| entry.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap()
                .definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(origin.clone()),
            completed_levels,
            level_statistics: Vec::new(),
        };
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8200 + u64::from(source)).unwrap();
        let map = runtime.restore_campaign_resolved(
            runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "retained parent must be installed".to_owned(),
                    })
            },
        ).unwrap();
        let loading = resolver.campaign_menu_command(
            &mut runtime, map.guard(), CampaignMenuCommand::StartMission,
        ).unwrap();
        let playing = resolver.open_pending(
            &mut runtime, loading.guard(), 8200 + u64::from(source),
        ).unwrap();
        // Explicit arriving inventory fixture; no objective, HP, timer or
        // result is supplied. The exact resulting carry crosses the real seam.
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let inherited = runtime.session().unwrap().backend().transition_spell_carry().unwrap();
        let entered = runtime.enter_secret_resolved(
            playing.guard(), runtime.session().unwrap().identity().guard(), |parent_session| {
                let generation = parent_session.identity().generation.checked_add(1)
                    .and_then(std::num::NonZeroU64::new)
                    .ok_or(RuntimeTransitionError::GenerationExhausted)?;
                let mut secret = GameSession::open_with_generation(
                    &Mc2CampaignAdapter, Arc::clone(&destination.definition),
                    parent_session.identity().session_id, generation, destination.inputs.clone(),
                ).map_err(|error| RuntimeTransitionError::InvalidNextDefinition {
                    message: error.to_string(),
                })?;
                secret.backend_mut().apply_semantic_spell_carry(&inherited)?;
                secret.backend_mut().install_initial_source_context(
                    parent_session.backend().campaign.source_global_context(),
                )?;
                secret.backend_mut().install_initial_mission_rewards(
                    parent_session.backend().campaign.simulation().mission_rewards(),
                )?;
                secret.backend_mut().install_initial_exit_route(
                    OrdinaryExitRoute::SecretReturnFromParentContinuation,
                )?;
                Ok((secret_level.clone(), secret, destination.selection.map_type_id == 2))
            },
        ).unwrap();
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert!(resolver.advance_secret_if_ready(
            &mut runtime, entered.after.guard(), entered.after.session.as_ref().unwrap().guard(),
        ).unwrap().is_none(), "source return bit alone must not complete the mission");

        assert_eq!(complete(runtime.session_mut().unwrap()), 0x1a);
        let session = runtime.session().unwrap();
        let GameCompletionStatus::Completed { completion } = session.backend().completion_status()
            else { panic!("the real secret exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = session.backend().transition_spell_carry().unwrap();
        let session_guard = session.identity().guard();
        let outer_guard = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(
            &mut runtime, outer_guard, session_guard,
        ).unwrap().expect("actual secret1A must reach its retained-parent consumer");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_level));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_level);
        assert_eq!(results[0].statistics, statistics);
        assert!(runtime.secret_flow_state().return_frame().is_none());
        assert!(!runtime.campaign_return_active());

        // A cold map-save restore must retain the real mission's resulting
        // progression and pending parent carry, not the entry fixture's carry.
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(9200 + u64::from(source)).unwrap();
        let guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, guard, 9200 + u64::from(source), &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        assert_eq!(cold.secret_flow_state().completed_secret_statistics(), results);
        let loading = resolver.campaign_menu_command(
            &mut cold, restored.guard(), CampaignMenuCommand::StartMission,
        ).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 9200 + u64::from(source)).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation()
            .level_exit_sequence().ordinary_exit_route, OrdinaryExitRoute::CampaignMap);
        if source == 34 {
            // The real returned carry rematerializes Ammyridia before its
            // first frame. The ordinary renderer and feedback must still use
            // the exact installed parent catalog, including after replay/reset.
            let owner = resolver.package(&origin).unwrap().inputs.owner_cache.as_ref().unwrap();
            let assets = crate::day_indexed_frame::DayIndexedFrameAssets::load(owner).unwrap();
            let catalog = assets.source_animation_catalog().expect("qualified parent TMAP catalog");
            let session = cold.session().unwrap();
            let generation = session.identity().generation;
            let campaign = &session.backend().campaign;
            campaign.simulation().validate_source_animation_catalog(Some(catalog)).unwrap();
            assert!(campaign.simulation().validate_source_animation_catalog(None).is_err());
            let initial_animations = campaign.simulation().source_animations.clone();
            let frame = crate::day_indexed_frame::render_level2_day_indexed_frame(
                campaign.inspection(), campaign.simulation(), &assets, generation).unwrap();
            let before = resolver.save_replay(&cold).unwrap();
            assert!(cold.session_mut().unwrap().backend_mut()
                .acknowledge_primary_sprite_frame(&frame, generation.wrapping_add(1)).is_err());
            assert_eq!(resolver.save_replay(&cold).unwrap(), before, "stale frame is atomic");
            cold.acknowledge_primary_sprite_frame(&frame).unwrap();
            let observed = cold.session().unwrap().backend().snapshot();
            let animations = cold.session().unwrap().backend().campaign.simulation().source_animations.clone();
            let played = resolver.save_replay(&cold).unwrap();
            let mut replay = GameRuntime::<Mc2CampaignBackend>::title(10_234).unwrap();
            let guard = replay.identity().guard();
            resolver.load_replay(&mut replay, guard, 10_234, &played).unwrap();
            let restored = replay.session().unwrap().backend();
            assert_eq!(restored.snapshot(), observed);
            assert_eq!(restored.campaign.simulation().source_animations, animations);
            assert_eq!(restored.initial_semantic_spell_carry().unwrap(), carry);
            let restored = replay.session_mut().unwrap().backend_mut();
            restored.campaign.simulation_mut().reset();
            assert_eq!(restored.campaign.simulation().source_animations, initial_animations);
            restored.campaign.simulation().validate_source_animation_catalog(Some(catalog)).unwrap();
        }
        write_controlled_campaign_save("MC_COMPLETED_SECRET_SAVE_OUTPUT", &bytes);
    }

    #[test]
    fn actual_ymbul_completion_returns_to_its_parent_with_carry() {
        assert_actual_secret_completed_return(31, crate::native_world::tests::complete_ymbul_source31_for_test);
    }

    #[test]
    fn actual_pav_completion_returns_to_its_parent_with_carry() {
        assert_actual_secret_completed_return(32, crate::native_world::tests::complete_pav_source32_for_test);
    }

    #[test]
    fn actual_ommosyth_completion_returns_to_its_parent_with_carry() {
        assert_actual_secret_completed_return(34, crate::native_world::tests::complete_ommosyth_source34_for_test);
    }

    #[test]
    fn abandoned_secret_return_preserves_parent_and_entry_carry() {
        use crate::game_runtime::{
            CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime, RuntimeMode,
            RuntimeTransitionError, SecretTransitionKind,
        };
        use crate::game_session::{GameCompletionStatistics, SpellMark, SpellMarkHand};
        use crate::world::portals::OrdinaryExitRoute;

        // This boundary fixture supplies a retained Level-5 frontier and enters
        // its installed secret through the existing runtime boundary. Inventory
        // and XP use the genuine Level 1 package and award primitive; this does
        // not claim a played Level 1-4 frontier or source portal gameplay.
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resolver = Mc2RuntimePackageResolver::load(
            [
                "mc-bhq8-level1-collision-v5-night",
                "level2-day-block32-campaign-v2",
                "level3-day-block32-campaign-recipe-v2",
                "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
                "dragon-bee-20261105-integration/level5-owner-current/level5",
                "mc-paj2-source30-campaign-package",
            ]
            .map(|path| Mc2CampaignInputs::new(generated.join(path))),
        )
        .unwrap();
        let level1_root = generated.join("mc-bhq8-level1-collision-v5-night");
        let level1_package = resolver
            .package(resolver.flow().entry_level_id())
            .expect("resolver retains the genuine Level 1 package");
        let mut level1_session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&level1_package.definition),
            7434,
            Mc2CampaignInputs::new(level1_root),
        )
        .unwrap();
        let initial_inventory = level1_session.backend().semantic_spell_carry().unwrap();
        assert_eq!(
            initial_inventory.acquired,
            vec![SpellKind::Fireball, SpellKind::Possession]
        );
        let fireball_family = mc2_spell_family(SpellKind::Fireball).unwrap();
        let level1_player = level1_session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .entity_index;
        level1_session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_shared_spells_mut()
            .award_spell_experience(level1_player, fireball_family, 1);
        let inherited_carry = level1_session.backend().transition_spell_carry().unwrap();
        assert_eq!(inherited_carry.acquired, initial_inventory.acquired);
        assert_eq!(inherited_carry.selected, initial_inventory.selected);
        let inherited_fireball = inherited_carry
            .progression
            .iter()
            .find(|progress| progress.spell == SpellKind::Fireball)
            .expect("the source award adds Fireball to the genuine Level 1 carry");
        assert!(inherited_fireball.persistent_experience > 0);
        assert_eq!(inherited_fireball.runtime_experience, 0);
        let secret_entry = resolver.flow().secret_entries().first().unwrap();
        let origin = secret_entry.origin_level_id().clone();
        let secret_level = secret_entry.secret_level_id().clone();
        let origin_index = resolver
            .flow()
            .entries()
            .iter()
            .position(|entry| entry.level_id() == &origin)
            .unwrap();
        assert_eq!(origin_index, 4);
        let completed_levels = resolver
            .flow()
            .entries()
            .iter()
            .take(origin_index)
            .map(|entry| entry.level_id().clone())
            .collect::<Vec<_>>();
        let level_statistics = completed_levels
            .iter()
            .map(|level_id| crate::game_runtime::CompletedLevelStatistics {
                level_id: level_id.clone(),
                statistics: GameCompletionStatistics {
                    spells_found_percent: 15,
                    hit_accuracy_percent: 25,
                    creatures_killed_percent: 35,
                    mana_collected_percent: 45,
                    time_taken_seconds: 123,
                },
            })
            .collect::<Vec<_>>();
        let entry_definition = Arc::clone(
            &resolver
                .package(resolver.flow().entry_level_id())
                .unwrap()
                .definition,
        );
        let parent_save = CampaignSaveState {
            definition: entry_definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(origin.clone()),
            completed_levels: completed_levels.clone(),
            level_statistics: level_statistics.clone(),
        };
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(7433).unwrap();
        install_owner_return_media(&mut runtime);
        let title = runtime.identity();
        let map = runtime
            .restore_campaign_resolved(
                title.guard(),
                parent_save,
                Default::default(),
                false,
                |definition, selected| {
                    resolver.exact_package_for_definition(definition)?;
                    resolver
                        .package(selected)
                        .map(|package| Arc::clone(&package.definition))
                        .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                            message: "saved campaign selection is not installed".to_owned(),
                        })
                },
            )
            .unwrap();
        let loading = resolver
            .campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission)
            .unwrap();
        let playing = resolver
            .open_pending(&mut runtime, loading.guard(), 7433)
            .unwrap();
        let ordinary_session_guard = playing.session.as_ref().unwrap().guard();
        let ordinary_before = runtime.identity();
        assert!(
            resolver
                .abandon_secret_if_active(&mut runtime, playing.guard(), ordinary_session_guard)
                .unwrap()
                .is_none()
        );
        assert_eq!(runtime.identity(), ordinary_before);

        let stale_outer = crate::game_runtime::RuntimeGuard {
            runtime_id: playing.runtime_id,
            generation: playing.generation - 1,
        };
        assert!(matches!(
            resolver.abandon_secret_if_active(&mut runtime, stale_outer, ordinary_session_guard),
            Err(RuntimeTransitionError::Guard(_))
        ));
        let mut stale_session = ordinary_session_guard;
        stale_session.expected_tick += 1;
        assert!(matches!(
            resolver.abandon_secret_if_active(&mut runtime, playing.guard(), stale_session),
            Err(RuntimeTransitionError::SessionGuard(_))
        ));
        assert_eq!(runtime.identity(), ordinary_before);
        assert!(runtime.secret_flow_state().return_frame().is_none());

        runtime
            .session_mut()
            .unwrap()
            .backend_mut()
            .apply_semantic_spell_carry(&inherited_carry)
            .unwrap();
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .backend()
                .semantic_spell_carry()
                .unwrap(),
            inherited_carry
        );
        let retained_parent = runtime.retained_campaign().cloned().unwrap();
        assert_eq!(retained_parent.selected_level_id.as_ref(), Some(&origin));
        assert_eq!(retained_parent.completed_levels, completed_levels);
        assert_eq!(retained_parent.level_statistics, level_statistics);

        let prepare_fixture_secret =
            |parent_session: &GameSession<Mc2CampaignBackend>, exit_route| {
                resolver.exact_package_for_definition(parent_session.definition())?;
                let destination = resolver.package(&secret_level).ok_or_else(|| {
                    RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "installed secret package is unavailable".to_owned(),
                    }
                })?;
                let generation = parent_session
                    .identity()
                    .generation
                    .checked_add(1)
                    .and_then(std::num::NonZeroU64::new)
                    .ok_or(RuntimeTransitionError::GenerationExhausted)?;
                let mut candidate = GameSession::open_with_generation(
                    &Mc2CampaignAdapter,
                    Arc::clone(&destination.definition),
                    parent_session.identity().session_id,
                    generation,
                    destination.inputs.clone(),
                )
                .map_err(|error| {
                    RuntimeTransitionError::InvalidNextDefinition {
                        message: error.to_string(),
                    }
                })?;
                let carry = parent_session.backend().transition_spell_carry()?;
                let context = parent_session.backend().campaign.source_global_context();
                candidate.backend_mut().apply_semantic_spell_carry(&carry)?;
                candidate
                    .backend_mut()
                    .install_initial_source_context(context)?;
                candidate.backend_mut().install_initial_mission_rewards(
                    parent_session.backend().campaign.simulation().mission_rewards(),
                )?;
                candidate
                    .backend_mut()
                    .install_initial_exit_route(exit_route)?;
                Ok((secret_level.clone(), candidate, destination.selection.map_type_id == 2))
            };
        let parent_session_guard = runtime.session().unwrap().identity().guard();
        let secret_receipt = runtime
            .enter_secret_resolved(playing.guard(), parent_session_guard, |parent_session| {
                prepare_fixture_secret(parent_session, OrdinaryExitRoute::CampaignMap)
            })
            .unwrap();
        assert!(secret_receipt.verify());
        assert_eq!(secret_receipt.kind, SecretTransitionKind::Entry);
        assert!(!secret_receipt.before.display_settings.panels_opaque);
        assert_eq!(secret_receipt.after.display_settings, crate::game_runtime::DisplaySettings {
            panels_opaque: true, ..secret_receipt.before.display_settings
        });

        let entry_carry = runtime
            .session()
            .unwrap()
            .backend()
            .initial_semantic_spell_carry()
            .unwrap();
        assert_eq!(entry_carry, inherited_carry);
        let source_context = runtime
            .session()
            .unwrap()
            .backend()
            .campaign
            .source_global_context();
        let entry_fireball = entry_carry
            .progression
            .iter()
            .find(|progress| progress.spell == SpellKind::Fireball)
            .expect("the genuine inherited carry retains its Fireball XP baseline");
        let secret_player = runtime
            .session()
            .unwrap()
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .entity_index;
        runtime
            .session_mut()
            .unwrap()
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_shared_spells_mut()
            .award_spell_experience(secret_player, fireball_family, 777);
        assert_ne!(entry_carry.hand_marks[usize::from(fireball_family)], 2);
        let session = runtime.session_mut().unwrap();
        let marked = session.step(session.identity().guard(), GameCommand {
            mark_spell: Some(SpellMark {
                spell_id: SemanticId::parse("spell.fireball").unwrap(),
                hand: SpellMarkHand::Right,
                holder_actor: None,
            }),
            ..GameCommand::default()
        }).unwrap();
        assert_eq!(marked.value.player_spells.iter().find(|spell| spell.id.as_str() == "spell.fireball")
            .unwrap().marked_hand, SpellMarkHand::Right);
        let mission_carry = runtime
            .session()
            .unwrap()
            .backend()
            .semantic_spell_carry()
            .unwrap();
        assert_eq!(mission_carry.acquired, entry_carry.acquired);
        let mission_fireball = mission_carry
            .progression
            .iter()
            .find(|progress| progress.spell == SpellKind::Fireball)
            .expect("the secret's source XP award updates the carried Fireball");
        assert_eq!(
            mission_fireball.persistent_experience,
            entry_fireball.persistent_experience
        );
        assert_eq!(
            mission_fireball.runtime_experience,
            entry_fireball.runtime_experience.checked_add(777).unwrap()
        );
        assert_ne!(mission_carry, entry_carry);

        let secret_playing = runtime.identity();
        let paused = runtime.pause(secret_playing.guard()).unwrap();
        assert_eq!(paused.mode, RuntimeMode::Paused);
        let paused_session_guard = paused.session.as_ref().unwrap().guard();
        let paused_hand_flash = runtime.session().unwrap().backend().campaign.simulation().hand_selection_flash_ticks();
        let paused_context = runtime
            .session()
            .unwrap()
            .backend()
            .campaign
            .source_global_context();
        let receipt = resolver
            .abandon_secret_if_active(&mut runtime, paused.guard(), paused_session_guard)
            .unwrap()
            .unwrap();
        assert!(receipt.verify());
        assert_eq!(receipt.kind, SecretTransitionKind::AbandonedReturn);
        assert_eq!(receipt.before.mode, RuntimeMode::Paused);
        assert_eq!(receipt.after.mode, RuntimeMode::Campaign);
        assert_eq!(receipt.origin_level_id, origin);
        assert_eq!(
            receipt
                .after
                .campaign_menu
                .as_ref()
                .unwrap()
                .selected_level_id
                .as_ref(),
            Some(&origin)
        );
        let mut activated_parent = retained_parent;
        if !activated_parent.completed_levels.contains(&origin) {
            activated_parent.completed_levels.push(origin.clone());
        }
        assert_eq!(runtime.campaign_save_state().unwrap(), activated_parent);
        let secret_progress = receipt.after.secret_campaign.as_ref().unwrap();
        assert!(secret_progress.discovered_levels.contains(&secret_level));
        assert!(!secret_progress.completed_levels.contains(&secret_level));

        let pending = resolver
            .pending_spell_carries
            .lock()
            .unwrap()
            .get(&paused.runtime_id)
            .cloned()
            .unwrap();
        assert_eq!(pending.destination_level, origin);
        assert_eq!(
            pending.session_generation,
            runtime.campaign_session_generation().unwrap()
        );
        let mut expected_carry = entry_carry.clone();
        expected_carry.hand_marks[usize::from(fireball_family)] = 2;
        assert_eq!(pending.carry, expected_carry,
            "abandon retains the live mark and entry inventory, selection and XP");
        assert_eq!(
            resolver
                .detached_source_contexts
                .lock()
                .unwrap()
                .get(&paused.runtime_id),
            Some(&SourceProcessContext { shared: paused_context, hand_selection_flash_ticks: paused_hand_flash, source_speed_index: 0, source_player_names_visible: true })
        );
        assert_ne!(mission_carry, pending.carry);
        assert_eq!(source_context, paused_context);

        assert!(runtime.campaign_return_active(), "unseen parent queues CUT1");
        assert!(matches!(resolver.save_replay(&runtime), Err(Mc2CampaignReplaySaveError::InvalidMode)));
        play_owner_return_clip(&mut runtime, "cut1", 529, None);
        assert_eq!(runtime.played_cutscenes(), 1);
        let map_save = resolver.save_replay(&runtime).unwrap();

        let exit_route = |runtime: &GameRuntime<Mc2CampaignBackend>| {
            runtime
                .session()
                .unwrap()
                .backend()
                .campaign
                .simulation()
                .level_exit_sequence()
                .ordinary_exit_route
        };
        let selected_secret = resolver
            .campaign_menu_command(
                &mut runtime,
                receipt.after.guard(),
                CampaignMenuCommand::SelectMission {
                    level_id: secret_level.clone(),
                },
            )
            .unwrap();
        let loading = resolver
            .campaign_menu_command(
                &mut runtime,
                selected_secret.guard(),
                CampaignMenuCommand::StartMission,
            )
            .unwrap();
        let direct_revisit = resolver
            .open_pending(&mut runtime, loading.guard(), 7433)
            .unwrap();
        assert_eq!(exit_route(&runtime), OrdinaryExitRoute::CampaignMap);
        let direct_save: Mc2CampaignReplaySave =
            serde_json::from_slice(&resolver.save_replay(&runtime).unwrap()).unwrap();
        assert!(direct_save.initial_secret_continuation.is_none());
        let returned = resolver
            .abandon_secret_if_active(
                &mut runtime,
                direct_revisit.guard(),
                direct_revisit.session.as_ref().unwrap().guard(),
            )
            .unwrap()
            .unwrap();
        assert!(!runtime.campaign_return_active(), "revisit must not replay CUT1");
        assert_eq!(runtime.played_cutscenes(), 1);

        let mut cold_map = GameRuntime::<Mc2CampaignBackend>::title(7437).unwrap();
        install_owner_return_media(&mut cold_map);
        let guard = cold_map.identity().guard();
        let map = resolver.load_replay(&mut cold_map, guard, 7437, &map_save).unwrap();
        let selected = resolver.campaign_menu_command(&mut cold_map, map.guard(),
            CampaignMenuCommand::SelectMission { level_id: secret_level.clone() }).unwrap();
        let loading = resolver.campaign_menu_command(&mut cold_map, selected.guard(),
            CampaignMenuCommand::StartMission).unwrap();
        let playing = resolver.open_pending(&mut cold_map, loading.guard(), 7437).unwrap();
        assert_eq!(playing.session.as_ref().unwrap().tick, 0);
        assert_eq!(cold_map.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), expected_carry,
            "the retained mark and entry progression survive map save and cold re-entry");
        let cold_return = complete_source_thirty_castle_and_exit(&resolver, &mut cold_map);
        assert_eq!(cold_return.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(cold_return.origin_level_id, origin);
        assert_eq!(cold_map.campaign_save_state().unwrap(), activated_parent);
        assert!(!cold_map.campaign_return_active(), "cold revisit must not replay CUT1");
        assert_eq!(cold_map.played_cutscenes(), 1);
        let secret_progress = cold_return.after.secret_campaign.as_ref().unwrap();
        assert_eq!(secret_progress.completed_levels, [secret_level.clone()]);

        let selected = resolver.campaign_menu_command(&mut cold_map, cold_return.after.guard(),
            CampaignMenuCommand::SelectMission { level_id: secret_level.clone() }).unwrap();
        let loading = resolver.campaign_menu_command(&mut cold_map, selected.guard(),
            CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold_map, loading.guard(), 7437).unwrap();
        let won = complete_source_thirty_castle_and_exit(&resolver, &mut cold_map);
        assert_eq!(won.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(won.origin_level_id, origin);
        assert_eq!(cold_map.campaign_save_state().unwrap(), activated_parent);
        assert_eq!(cold_map.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_level));
        assert_eq!(cold_map.secret_flow_state().completed_secret_statistics().len(), 1);
        assert!(!cold_map.campaign_return_active(), "successful revisit must not replay CUT1");
        assert_eq!(cold_map.played_cutscenes(), 1);

        let loading = resolver
            .campaign_menu_command(
                &mut runtime,
                returned.after.guard(),
                CampaignMenuCommand::StartMission,
            )
            .unwrap();
        let parent_replay = resolver
            .open_pending(&mut runtime, loading.guard(), 7433)
            .unwrap();
        assert_eq!(
            exit_route(&runtime),
            OrdinaryExitRoute::UnfinishedSecretContinuation
        );

        // Stage the immediate load at the existing retained-parent fixture
        // seam. This proves a genuine package's constructor/restore policy,
        // independently of earning either portal in the live world.
        runtime
            .enter_secret_resolved(
                parent_replay.guard(),
                parent_replay.session.as_ref().unwrap().guard(),
                |parent_session| {
                    prepare_fixture_secret(
                        parent_session,
                        OrdinaryExitRoute::SecretReturnFromParentContinuation,
                    )
                },
            )
            .unwrap();
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut saved: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.initial_secret_continuation.as_ref(), Some(secret_entry));
        assert_eq!(saved.played_cutscenes, Some(1));
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7435).unwrap();
        let guard = restored.identity().guard();
        let resumed = resolver
            .load_replay(&mut restored, guard, 7435, &bytes)
            .unwrap();
        assert_eq!(
            exit_route(&restored),
            OrdinaryExitRoute::SecretReturnFromParentContinuation
        );
        assert_eq!(resolver.save_replay(&restored).unwrap(), bytes);
        assert_eq!(restored.played_cutscenes(), 1);
        assert!(
            resolver
                .advance_secret_if_ready(
                    &mut restored,
                    resumed.guard(),
                    resumed.session.as_ref().unwrap().guard(),
                )
                .unwrap()
                .is_none(),
            "inheriting the source bit does not complete the secret"
        );

        // The arriving parent/frontier remains the declared boundary fixture
        // above. Win this actual resumed Karakir through its earned final mana
        // increment and source exit, rather than changing any completion flag.
        let parent_before_win = restored.secret_flow_state().return_frame()
            .expect("resumed secret retains its parent").parent_campaign().clone();
        let actual_result = crate::native_world::tests::complete_karakir_earned_mana_and_exit(
            restored.session_mut().unwrap(),
        );
        assert_eq!(actual_result, 0x1a, "the retained source return bit reaches the real exit");
        let completed_carry = restored.session().unwrap().backend().transition_spell_carry().unwrap();
        let completed_guard = restored.session().unwrap().identity().guard();
        let outer_guard = restored.identity().guard();
        let won = resolver.advance_secret_if_ready(&mut restored, outer_guard, completed_guard)
            .unwrap().expect("actual source1A completion returns to its retained parent");
        assert!(won.verify());
        assert_eq!(won.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(won.origin_level_id, origin);
        assert_eq!(won.after.mode, RuntimeMode::Campaign);
        assert!(restored.session().is_none(), "the completed secret releases its live session");
        let returned_parent = restored.campaign_save_state().unwrap();
        assert_eq!(returned_parent.selected_level_id, parent_before_win.selected_level_id);
        assert_eq!(returned_parent.completed_levels, parent_before_win.completed_levels);
        assert_eq!(returned_parent.level_statistics, parent_before_win.level_statistics);
        assert_eq!(restored.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_level));
        assert_eq!(restored.secret_flow_state().completed_secret_statistics().len(), 1);
        assert!(restored.secret_flow_state().return_frame().is_none());
        assert_eq!(restored.played_cutscenes(), 1);
        assert!(!restored.campaign_return_active(), "source30 revisit does not replay CUT1");

        // Consume the successful secret's carry through the ordinary parent
        // loader, retaining the already-played cutscene and cleared source bit.
        let loading = resolver.campaign_menu_command(
            &mut restored, won.after.guard(), CampaignMenuCommand::StartMission,
        ).unwrap();
        resolver.open_pending(&mut restored, loading.guard(), 7435).unwrap();
        assert_eq!(exit_route(&restored), OrdinaryExitRoute::CampaignMap);
        assert_eq!(restored.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), completed_carry);
        assert_eq!(restored.session().unwrap().backend().semantic_spell_carry().unwrap(), completed_carry);

        saved.initial_secret_continuation = None;
        saved.receipt_sha256 = saved.compute_receipt_sha256();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(7436).unwrap();
        let before = rejected.identity();
        assert!(matches!(
            resolver.load_replay(
                &mut rejected,
                before.guard(),
                7436,
                &serde_json::to_vec(&saved).unwrap(),
            ),
            Err(Mc2CampaignReplaySaveError::Restore(_))
        ));
        assert_eq!(rejected.identity(), before);
    }

    fn complete_source_thirty_castle_and_exit(
        resolver: &Mc2RuntimePackageResolver,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
    ) -> crate::game_runtime::SecretTransitionReceipt {
        use crate::native_world::Mc2DispatchEvent;

        let session = runtime.session_mut().unwrap();
        assert!(matches!(session.backend().completion_status(), GameCompletionStatus::InProgress));
        let sim = session.backend_mut().campaign.simulation_mut();
        let player = sim.state.entity_index;
        assert_eq!(sim.runtime().stages[0].relation, crate::native_world::RuntimeRelation::Scalar(85));
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            sim.fixture_world_objects_mut().set_castle_stage_footprint(stage, footprint);
        }
        let site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x|
            crate::Position { x: x * 2048, y: y * 2048, z: 0 }))
            .find(|position| sim.castle_projectile_site_admitted_for_test(*position))
            .expect("valid Castle site in Karakir");
        let castle = sim.fixture_world_objects_mut().build_castle(site, player).unwrap();
        // Supply the Castle stock as a declared upstream prerequisite. The
        // unmodified objective, group publisher and exit own the win itself.
        let total = sim.world_objects().owner_mana_global();
        assert!(total > 0);
        // The next source mana scan includes the Castle stock in the global
        // denominator too. Solve 100 * (owned + stock) >= 85 * (total + stock).
        let owned = sim.world_objects().owner_mana_aggregate(player);
        let required = (85 * i64::from(total) - 100 * i64::from(owned)).max(0);
        let stock = i32::try_from((required + 14) / 15).unwrap();
        assert!(sim.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, stock));

        let mut exit = None;
        for _ in 0..32 {
            session.step(guard(session), GameCommand::default()).unwrap();
            let sim = session.backend().campaign.simulation();
            assert!(!sim.dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })));
            exit = sim.world_objects().authored_switch_producers().iter()
                .find(|row| row.active && row.authored_index == 65 && row.model == 12)
                .map(|row| row.position);
            if exit.is_some() { break; }
        }
        let exit = exit.unwrap_or_else(|| {
            let sim = session.backend().campaign.simulation();
            panic!("Karakir exit row 65 absent: objective={:?}, total={}, owned={}, stock={:?}",
                sim.runtime().objectives[0], sim.world_objects().owner_mana_global(),
                sim.world_objects().owner_mana_aggregate(player), sim.world_objects().castle().map(|row| row.mana));
        });
        let sim = session.backend_mut().campaign.simulation_mut();
        assert_eq!(sim.runtime().objectives[0].stage_selectors[0], 2);
        assert!(sim.world_objects().authored_class14().iter()
            .any(|row| row.active && row.authored_index == 64 && row.model == 3));
        sim.set_entity_position(player, exit).unwrap();
        for _ in 0..700 {
            if matches!(session.backend().completion_status(), GameCompletionStatus::Completed { .. }) {
                break;
            }
            session.step(guard(session), GameCommand::default()).unwrap();
            assert!(!session.backend().campaign.simulation().dispatch_events().iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        assert!(matches!(session.backend().completion_status(), GameCompletionStatus::Completed { .. }));
        assert_eq!(session.backend().campaign.simulation().source_exit_result_byte(), 0x0a);
        let session_guard = session.identity().guard();
        let runtime_guard = runtime.identity().guard();
        resolver.advance_secret_if_ready(runtime, runtime_guard, session_guard).unwrap().unwrap()
    }

    #[test]
    fn dynamic_light_constructor_option_and_live_changes_survive_replay_and_reset() {
        use crate::game_runtime::{GameRuntime, preferences::PreferencesCommand};

        let night=std::env::var_os("MC_FLIGHT_ASSISTANCE_PACKAGE").map(PathBuf::from).unwrap_or_else(||
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated/mc-bhq8-level1-collision-v5-night"));
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(&night),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let profile = std::env::temp_dir().join(format!(
            "mc-dynamic-light-replay-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(7130).unwrap();
        runtime
            .preferences_command(
                runtime.identity().guard(),
                PreferencesCommand::Install {
                    profile_dir: profile.to_string_lossy().into_owned(),
                },
            )
            .unwrap();
        runtime.preferences_command(runtime.identity().guard(),PreferencesCommand::Apply {
            preferences:runtime.identity().player_preferences.preferences }).unwrap();
        // Declared incoming GAME option, preserving this constructor-input
        // check. The connected graphics test exercises the real source action.
        runtime.restore_display_settings(crate::game_runtime::DisplaySettings {
            dynamic_lighting:false,..runtime.identity().display_settings });
        let title_guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, title_guard).unwrap();
        resolver
            .open_pending(&mut runtime, loading.guard(), 7130)
            .unwrap();
        let definition = Arc::clone(runtime.session().unwrap().definition());
        let cast = GameCommand {
            cast_left: true,
            ..GameCommand::default()
        };
        {
            let session = runtime.session_mut().unwrap();
            assert!(!session.backend().dynamic_lighting_enabled());
            session
                .step(session.identity().guard(), cast.clone())
                .unwrap();
            assert!(
                player_spell_projectile_count(session) > 0,
                "disabled lighting must retain the real ordinary Fireball producer"
            );
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .source_arena()
                    .dynamic_lighting
                    .active_count(),
                0
            );
            session.backend_mut().set_dynamic_lighting_enabled(true);
            session
                .step(session.identity().guard(), GameCommand::default())
                .unwrap();
            session.backend_mut().set_dynamic_lighting_enabled(false);
            session.backend_mut().set_dynamic_lighting_enabled(true);
            let checkpoint = session.backend().dynamic_lighting_change_count();
            session.backend_mut().set_dynamic_lighting_enabled(false);
            session
                .backend_mut()
                .restore_dynamic_lighting_after_rejection(true, checkpoint);
            assert_eq!(
                session.backend().dynamic_lighting_change_count(),
                checkpoint
            );
        }
        let mut enabled = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            7131,
            Mc2CampaignInputs::new(&night),
        )
        .unwrap();
        enabled.step(enabled.identity().guard(), cast).unwrap();
        assert!(player_spell_projectile_count(&enabled) > 0);
        assert!(
            enabled
                .backend()
                .campaign
                .simulation()
                .source_arena()
                .dynamic_lighting
                .active_count()
                > 0,
            "the same ordinary Fireball constructor must admit a real light when enabled"
        );

        let paused = runtime.pause(runtime.identity().guard()).unwrap();
        // The guarded GAME action now aligns the retained flag with the
        // actual native policy changes exercised above, without CONFIG.
        runtime.source_graphics(runtime.identity().guard(),runtime.session().unwrap().identity().guard(),
            crate::game_runtime::SourceGraphicsAction::DynamicLighting).unwrap();
        let session_guard = runtime.session().unwrap().identity().guard();
        runtime
            .paused_campaign_frame_timed(paused.guard(), session_guard, 13, false)
            .unwrap();
        let bytes = resolver.save_replay(&runtime).unwrap();
        let saved: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        assert!(!saved.initial_dynamic_lighting);
        assert_eq!(
            saved.dynamic_lighting_changes,
            vec![
                Mc2DynamicLightingChange {
                    before_operation: 1,
                    enabled: true
                },
                Mc2DynamicLightingChange {
                    before_operation: 2,
                    enabled: false
                },
                Mc2DynamicLightingChange {
                    before_operation: 2,
                    enabled: true
                },
            ]
        );
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7132).unwrap();
        let restore_guard = restored.identity().guard();
        resolver
            .load_replay(&mut restored, restore_guard, 7132, &bytes)
            .unwrap();
        assert!(
            restored
                .session()
                .unwrap()
                .backend()
                .dynamic_lighting_enabled()
        );
        assert_eq!(
            resolver.save_replay(&restored).unwrap(),
            bytes,
            "ordinary cast, pause and policy boundaries must reproduce all saved receipts"
        );

        let mut corrupt = saved;
        corrupt.dynamic_lighting_changes[0].before_operation = corrupt.operations.len() + 1;
        corrupt.receipt_sha256 = corrupt.compute_receipt_sha256();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(7133).unwrap();
        let before = rejected.identity();
        assert!(matches!(
            resolver.load_replay(
                &mut rejected,
                before.guard(),
                7133,
                &serde_json::to_vec(&corrupt).unwrap()
            ),
            Err(Mc2CampaignReplaySaveError::InvalidSave { .. })
        ));
        assert_eq!(rejected.identity(), before);
        assert!(rejected.session().is_none());

        let resumed = restored.resume(restored.identity().guard()).unwrap();
        let session = restored.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert!(session.backend().dynamic_lighting_enabled());
        assert_eq!(
            session.backend().dynamic_lighting_changes,
            vec![Mc2DynamicLightingChange {
                before_operation: 0,
                enabled: true
            },]
        );
        assert_eq!(restored.identity().generation, resumed.generation);
        let reset_bytes = resolver.save_replay(&restored).unwrap();
        let mut reset_replay = GameRuntime::<Mc2CampaignBackend>::title(7134).unwrap();
        let reset_guard = reset_replay.identity().guard();
        resolver
            .load_replay(&mut reset_replay, reset_guard, 7134, &reset_bytes)
            .unwrap();
        assert_eq!(resolver.save_replay(&reset_replay).unwrap(), reset_bytes);

        std::fs::remove_file(profile.join("player-preferences.json")).unwrap();
        std::fs::remove_dir(profile).unwrap();
    }

    #[test]
    fn campaign_elapsed_clock_repair_replays_step_and_pause_without_tick_guessing() {
        use crate::game_runtime::GameRuntime;
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq8-level1-collision-v5-night"),
            ),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(7120).unwrap();
        let guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, guard).unwrap();
        resolver
            .open_pending(&mut runtime, loading.guard(), 7120)
            .unwrap();
        let session = runtime.session_mut().unwrap();
        session
            .step(
                session.identity().guard(),
                GameCommand {
                    elapsed_centiseconds: 123,
                    ..Default::default()
                },
            )
            .unwrap();
        let tick = runtime.session().unwrap().identity().tick;
        let source_turn = runtime
            .session()
            .unwrap()
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .turn;
        let source_camera_pose = runtime
            .session()
            .unwrap()
            .snapshot()
            .value
            .source_camera_pose;
        let guard = runtime.identity().guard();
        let paused = runtime.pause(guard).unwrap();
        let session_guard = runtime.session().unwrap().identity().guard();
        runtime
            .paused_campaign_frame_timed(paused.guard(), session_guard, 177, false)
            .unwrap();
        assert_eq!(runtime.session().unwrap().identity().tick, tick);
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .local_player()
                .turn,
            source_turn.wrapping_add(1)
        );
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .snapshot()
                .value
                .source_camera_pose,
            source_camera_pose,
            "paused PlayerEvents must preserve the captured source view"
        );
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .backend()
                .campaign
                .simulation()
                .completion_statistics()
                .time_taken_seconds,
            3
        );
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut forged: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        assert!(forged.initial_mission_rewards.is_none());
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .backend()
                .campaign
                .simulation()
                .mission_rewards(),
            crate::campaign::rewards::MissionRewards::Enabled
        );
        let mut forged_rewards = forged.clone();
        forged_rewards.initial_mission_rewards =
            Some(crate::campaign::rewards::MissionRewards::Suppressed);
        forged_rewards.receipt_sha256 = forged_rewards.compute_receipt_sha256();
        let mut rejected_rewards = GameRuntime::<Mc2CampaignBackend>::title(7126).unwrap();
        let before_rewards = rejected_rewards.identity();
        assert!(matches!(
            resolver.load_replay(
                &mut rejected_rewards,
                before_rewards.guard(),
                7126,
                &serde_json::to_vec(&forged_rewards).unwrap(),
            ),
            Err(Mc2CampaignReplaySaveError::InvalidSave { .. })
        ));
        assert_eq!(rejected_rewards.identity(), before_rewards);
        assert!(forged.initial_secret_continuation.is_none());
        assert!(
            serde_json::from_slice::<serde_json::Value>(&bytes)
                .unwrap()
                .get("initial_secret_continuation")
                .is_none()
        );
        let origin = forged
            .definition
            .runtime_flow()
            .unwrap()
            .bound_level_id()
            .clone();
        forged.initial_secret_continuation =
            Some(sim_definition::runtime_flow::RuntimeFlowSecretEntry::new(
                origin,
                SemanticLevelId::parse("level.magic_carpet_2.unavailable_secret").unwrap(),
            ));
        forged.receipt_sha256 = forged.compute_receipt_sha256();
        let forged_bytes = serde_json::to_vec(&forged).unwrap();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(7125).unwrap();
        let before = rejected.identity();
        assert!(matches!(
            resolver.load_replay(&mut rejected, before.guard(), 7125, &forged_bytes),
            Err(Mc2CampaignReplaySaveError::InvalidSave { .. })
        ));
        assert_eq!(rejected.identity(), before);
        assert!(rejected.session().is_none());
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7121).unwrap();
        let guard = restored.identity().guard();
        resolver
            .load_replay(&mut restored, guard, 7121, &bytes)
            .unwrap();
        assert_eq!(
            restored.session().unwrap().snapshot().value,
            runtime.session().unwrap().snapshot().value
        );
        assert_eq!(
            restored
                .session()
                .unwrap()
                .backend()
                .campaign
                .simulation()
                .completion_statistics()
                .time_taken_seconds,
            3
        );
        assert_eq!(resolver.save_replay(&restored).unwrap(), bytes);
        let warm_context = GlobalSpecialState {
            protection_ticks: 23,
            visibility_mode: 2,
            damage_flash_ticks: 0,
            ..GlobalSpecialState::default()
        };
        // Keep the envelope valid while making the replay's final state
        // receipt false, so this exercises candidate verification itself.
        let mut corrupt: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
        corrupt.expected_state_hash ^= 1;
        corrupt.receipt_sha256 = corrupt.compute_receipt_sha256();
        let corrupt_bytes = serde_json::to_vec(&corrupt).unwrap();
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(7124).unwrap();
        let before = rejected.identity();
        assert!(matches!(
            resolver.load_replay_with_source_context(
                &mut rejected,
                before.guard(),
                7124,
                &corrupt_bytes,
                SourceProcessContext { shared: warm_context, hand_selection_flash_ticks: [0; 2], source_speed_index: 0, source_player_names_visible: true },
            ),
            Err(Mc2CampaignReplaySaveError::Restore(
                crate::game_runtime::RestorePlayingError::Transition(
                    crate::game_runtime::RuntimeTransitionError::InvalidReplay { .. }
                )
            ))
        ));
        assert_eq!(rejected.identity(), before);
        assert!(rejected.session().is_none());
        let mut warm = GameRuntime::<Mc2CampaignBackend>::title(7122).unwrap();
        let guard = warm.identity().guard();
        let loaded = resolver
            .load_replay_with_source_context(&mut warm, guard, 7122, &bytes, SourceProcessContext { shared: warm_context, hand_selection_flash_ticks: [0; 2], source_speed_index: 0, source_player_names_visible: true })
            .unwrap();
        assert_eq!(loaded.mode, crate::game_runtime::RuntimeMode::Paused);
        assert!(
            warm.session_mut().is_none(),
            "warm restore must preserve the paused gameplay mutation gate"
        );
        assert_eq!(warm.session().unwrap().identity().tick, tick);
        assert_eq!(
            warm.session()
                .unwrap()
                .backend()
                .campaign
                .source_global_context(),
            warm_context
        );
        let warm_bytes = resolver.save_replay(&warm).unwrap();
        let mut roundtrip = GameRuntime::<Mc2CampaignBackend>::title(7123).unwrap();
        let guard = roundtrip.identity().guard();
        resolver
            .load_replay(&mut roundtrip, guard, 7123, &warm_bytes)
            .unwrap();
        assert_eq!(
            roundtrip.identity().mode,
            crate::game_runtime::RuntimeMode::Paused
        );
        assert_eq!(
            roundtrip.session().unwrap().snapshot().value,
            warm.session().unwrap().snapshot().value
        );
        assert_eq!(resolver.save_replay(&roundtrip).unwrap(), warm_bytes);
    }

    #[test]
    fn free_play_secret_preview_cold_restores_and_returns_without_earned_progress() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime, RuntimeMode};
        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(None);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap();
        let entry = resolver.flow().secret_entries().iter()
            .find(|entry| entry.secret_level_id().as_str().contains("karakir"))
            .expect("installed Karakir association");
        let secret = entry.secret_level_id().clone();
        let parent = entry.origin_level_id().clone();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(7190).unwrap();
        let guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, guard).unwrap();
        let map = resolver.show_new_game_map(&mut runtime, loading.guard()).unwrap();
        let before = runtime.identity();
        assert!(resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::SelectMission {
            level_id: secret.clone(),
        }).is_err(), "normal campaign must reject an undiscovered portal");
        assert_eq!(runtime.identity(), before);
        let map = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::UnlockAllMissions).unwrap();
        let map = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::SelectMission {
            level_id: secret.clone(),
        }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        let playing = resolver.open_pending(&mut runtime, loading.guard(), 7190).unwrap();
        assert_eq!(playing.mode, RuntimeMode::Playing);
        assert_eq!(playing.active_runtime_flow.as_ref().unwrap().bound_level_id(), &secret);
        let preview = playing.secret_campaign.as_ref().unwrap();
        assert!(preview.discovered_levels.is_empty() && preview.completed_levels.is_empty());
        assert_eq!(preview.return_origin.as_ref(), Some(&parent));
        assert!(runtime.secret_flow_state().validate_preview_permission(false).is_err());
        let paused = runtime.pause(playing.guard()).unwrap();
        let world = resolver.save_game_state(&runtime).unwrap();
        let replay = resolver.save_replay(&runtime).unwrap();
        // Recompute the receipt so this tests the semantic free-play guard,
        // not merely the outer checksum's protection against damaged bytes.
        let mut forged: Mc2CampaignReplaySave = serde_json::from_slice(&replay).unwrap();
        forged.free_play_all_missions = false;
        forged.receipt_sha256 = forged.compute_receipt_sha256();
        let mut denied = GameRuntime::<Mc2CampaignBackend>::title(7195).unwrap();
        let before = denied.identity();
        assert!(resolver.load_replay(&mut denied, before.guard(), 7195, &serde_json::to_vec(&forged).unwrap()).is_err());
        assert_eq!(denied.identity(), before);

        let mut cold_world = GameRuntime::<Mc2CampaignBackend>::title(7191).unwrap();
        let guard = cold_world.identity().guard();
        let restored = resolver.load_world_state(&mut cold_world, guard, 7191, &world, None).unwrap();
        assert_eq!(restored.mode, RuntimeMode::Paused);
        assert_eq!(restored.secret_campaign, paused.secret_campaign);
        assert_eq!(cold_world.campaign_save_state(), None);
        let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(7192).unwrap();
        let before = rejected.identity();
        assert!(resolver.load_world_state(&mut rejected, before.guard(), 7192, b"invalid", None).is_err());
        assert_eq!(rejected.identity(), before);
        let mut cold_replay = GameRuntime::<Mc2CampaignBackend>::title(7193).unwrap();
        let guard = cold_replay.identity().guard();
        let replayed = resolver.load_replay(&mut cold_replay, guard, 7193, &replay).unwrap();
        assert_eq!(replayed.mode, RuntimeMode::Paused);
        assert_eq!(replayed.secret_campaign, paused.secret_campaign);
        assert_eq!(resolver.save_replay(&cold_replay).unwrap(), replay);

        for runtime in [&mut cold_world, &mut cold_replay] {
            let identity = runtime.identity();
            let receipt = resolver.abandon_secret_if_active(runtime, identity.guard(),
                identity.session.as_ref().unwrap().guard()).unwrap().unwrap();
            assert!(receipt.verify());
            let returned = receipt.after.campaign_menu.as_ref().unwrap();
            assert_eq!(returned.selected_level_id.as_ref(), Some(&parent));
            assert!(returned.completed_levels.is_empty());
            assert!(receipt.after.secret_campaign.is_none());
            assert!(!runtime.campaign_return_active());
            let bytes = resolver.save_replay(runtime).unwrap();
            let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(7194).unwrap();
            let guard = map_cold.identity().guard();
            let map = resolver.load_replay(&mut map_cold, guard, 7194, &bytes).unwrap();
            assert_eq!(map.campaign_menu.as_ref().unwrap(), returned);
            let reset = resolver.campaign_menu_command(&mut map_cold, map.guard(), CampaignMenuCommand::ResetCampaign).unwrap();
            assert_eq!(reset.campaign_menu.as_ref().unwrap().available_levels.len(), 1);
            assert!(reset.campaign_menu.as_ref().unwrap().completed_levels.is_empty());
        }
    }

    #[test]
    fn cold_map_and_paused_flight_preserve_earned_and_explicit_free_play_frontiers() {
        use crate::game_runtime::{CampaignMenuCommand, GameRuntime, RuntimeMode};
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let resolver = Mc2RuntimePackageResolver::load([
            "mc-bhq8-level1-collision-v5-night", "level2-day-block32-campaign-v2",
            "level3-day-block32-campaign-recipe-v2", "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
            "dragon-bee-20261105-integration/level5-owner-current/level5", "mc-paj2-source30-campaign-package",
        ].map(|path| Mc2CampaignInputs::new(generated.join(path)))).unwrap();
        for (case, free_play) in [false, true].into_iter().enumerate() {
            let mut original = GameRuntime::<Mc2CampaignBackend>::title(7100 + case as u64 * 10).unwrap();
            let guard = original.identity().guard();
            let loading = resolver.new_game(&mut original, guard).unwrap();
            let mut map = resolver.show_new_game_map(&mut original, loading.guard()).unwrap();
            if free_play {
                map = resolver.campaign_menu_command(&mut original, map.guard(), CampaignMenuCommand::UnlockAllMissions).unwrap();
                map = resolver.campaign_menu_command(&mut original, map.guard(), CampaignMenuCommand::SelectMission {
                    level_id: resolver.flow().entries()[2].level_id().clone(),
                }).unwrap();
            }
            let expected = map.campaign_menu.as_ref().unwrap().clone();
            assert_eq!(expected.available_levels.len(), if free_play { 6 } else { 1 });
            assert!(expected.completed_levels.is_empty());
            assert!(map.secret_campaign.is_none());
            let map_bytes = resolver.save_replay(&original).unwrap();
            let map_json: serde_json::Value = serde_json::from_slice(&map_bytes).unwrap();
            assert_eq!(map_json.get("free_play_all_missions").and_then(|value| value.as_bool()), free_play.then_some(true));
            let cold_id = 7101 + case as u64 * 10;
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(cold_id).unwrap();
            let guard = cold.identity().guard();
            let restored = resolver.load_replay(&mut cold, guard, cold_id, &map_bytes).unwrap();
            assert_eq!(restored.campaign_menu.as_ref().unwrap(), &expected);
            assert!(restored.secret_campaign.is_none());
            assert_eq!(resolver.save_replay(&cold).unwrap(), map_bytes);
            let mut altered = map_json;
            altered["free_play_all_missions"] = serde_json::json!(!free_play);
            let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(cold_id + 2).unwrap();
            let guard = rejected.identity().guard();
            assert!(resolver.load_replay(&mut rejected, guard, cold_id + 2, &serde_json::to_vec(&altered).unwrap()).is_err());
            assert_eq!(rejected.identity().mode, RuntimeMode::Title);

            let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
            let playing = resolver.open_pending(&mut cold, loading.guard(), cold_id).unwrap();
            cold.pause(playing.guard()).unwrap();
            let live_bytes = resolver.save_replay(&cold).unwrap();
            let live_json: serde_json::Value = serde_json::from_slice(&live_bytes).unwrap();
            assert_eq!(live_json.get("free_play_all_missions").and_then(|value| value.as_bool()), free_play.then_some(true));
            let reload_id = cold_id + 1;
            let mut replay = GameRuntime::<Mc2CampaignBackend>::title(reload_id).unwrap();
            let guard = replay.identity().guard();
            let paused = resolver.load_replay(&mut replay, guard, reload_id, &live_bytes).unwrap();
            assert_eq!(paused.mode, RuntimeMode::Paused);
            assert_eq!(resolver.save_replay(&replay).unwrap(), live_bytes);
            let inner = paused.session.as_ref().unwrap().guard();
            let title = resolver.close_to_title(&mut replay, paused.guard(), inner).unwrap();
            let loading = resolver.new_game(&mut replay, title.guard()).unwrap();
            let returned = resolver.show_new_game_map(&mut replay, loading.guard()).unwrap();
            assert_eq!(returned.campaign_menu.as_ref().unwrap().available_levels, expected.available_levels);
            assert_eq!(returned.campaign_menu.as_ref().unwrap().completed_levels, expected.completed_levels);
            assert!(returned.secret_campaign.is_none());
            let mut altered = live_json;
            altered["free_play_all_missions"] = serde_json::json!(!free_play);
            let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(reload_id + 2).unwrap();
            let guard = rejected.identity().guard();
            assert!(resolver.load_replay(&mut rejected, guard, reload_id + 2, &serde_json::to_vec(&altered).unwrap()).is_err());
        }
    }

    /// Produce controlled map-boundary receipts for the installed SDL mixer
    /// proof. These are deliberately staged progress, not earned gameplay.
    #[test]
    #[ignore = "requires an SDL-created seed and explicit output directory"]
    fn make_controlled_installed_briefing_map_fixtures() {
        use crate::game_runtime::CampaignMenuPhase;

        let seed = std::env::var_os("MC_BRIEFING_SEED").expect("MC_BRIEFING_SEED");
        let output = std::path::PathBuf::from(
            std::env::var_os("MC_BRIEFING_FIXTURES").expect("MC_BRIEFING_FIXTURES"),
        );
        let seed_bytes = std::fs::read(seed).unwrap();
        let base: Mc2CampaignMapSave = serde_json::from_slice(&seed_bytes).unwrap();
        assert_eq!(base.save_contract, MC2_CAMPAIGN_MAP_SAVE_CONTRACT);
        assert_eq!(base.receipt_sha256, base.compute_receipt_sha256());
        let flow = base.state.definition.runtime_flow().expect("installed map flow");
        let ordinary = flow.entries().iter().map(|entry| entry.level_id().clone()).collect::<Vec<_>>();
        let secrets = flow.secret_entries().iter().map(|entry| entry.secret_level_id().clone()).collect::<Vec<_>>();
        assert_eq!((ordinary.len(), secrets.len()), (25, 5));
        std::fs::create_dir_all(&output).unwrap();
        for (index, level) in ordinary.iter().enumerate() {
            let mut save: Mc2CampaignMapSave = serde_json::from_slice(&seed_bytes).unwrap();
            save.state.phase = CampaignMenuPhase::MissionSelect;
            save.state.completed_level_id = None;
            save.state.completed_levels = ordinary[..index].to_vec();
            save.state.level_statistics.clear();
            save.state.selected_level_id = Some(level.clone());
            save.selected_definition = None;
            save.semantic_spell_carry = None;
            save.carry_destination_level = None;
            save.secret_flow = None;
            save.receipt_sha256 = save.compute_receipt_sha256();
            std::fs::write(output.join(format!("frontier-{:02}.json", index + 1)),
                serde_json::to_vec(&save).unwrap()).unwrap();
            if let Some(entry) = flow.secret_entries().iter().find(|entry| entry.origin_level_id() == level) {
                save.secret_flow = Some(serde_json::from_value(serde_json::json!({
                    "discovered_secret_levels": [entry.secret_level_id()],
                })).unwrap());
                save.receipt_sha256 = save.compute_receipt_sha256();
                std::fs::write(output.join(format!("discovered-{}.json", level.as_str())),
                    serde_json::to_vec(&save).unwrap()).unwrap();
            }
        }
        let mut save = base;
        save.state.phase = CampaignMenuPhase::MissionSelect;
        save.state.completed_level_id = None;
        save.state.completed_levels = ordinary;
        save.state.level_statistics.clear();
        save.state.selected_level_id = None;
        save.selected_definition = None;
        save.semantic_spell_carry = None;
        save.carry_destination_level = None;
        save.secret_flow = Some(serde_json::from_value(serde_json::json!({
            "discovered_secret_levels": secrets,
        })).unwrap());
        save.receipt_sha256 = save.compute_receipt_sha256();
        std::fs::write(output.join("secret-discovered.json"), serde_json::to_vec(&save).unwrap()).unwrap();
    }

    #[test]
    fn campaign_map_save_repair_roundtrips_frontier_carry_and_rejects_tampering() {
        use crate::game_runtime::{
            CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime, RuntimeMode,
        };
        use crate::game_session::{SpellMark, SpellMarkHand};
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(7110).unwrap();
        let guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, guard).unwrap();
        runtime.show_new_game_map(loading.guard()).unwrap();
        let new_map = resolver.save_replay(&runtime).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7111).unwrap();
        let guard = restored.identity().guard();
        resolver
            .load_replay(&mut restored, guard, 7111, &new_map)
            .unwrap();
        assert_eq!(restored.identity().mode, RuntimeMode::Campaign);
        assert!(restored.session().is_none());
        assert_eq!(resolver.save_replay(&restored).unwrap(), new_map);

        // Isolated persistence-boundary fixture, not an earned completion.
        // The real retained carry is obtained from the ordinary package.
        let entry = resolver.flow.entry_level_id().clone();
        let destination = resolver.flow.entries()[1].level_id().clone();
        let mut playing = GameRuntime::<Mc2CampaignBackend>::title(7112).unwrap();
        let guard = playing.identity().guard();
        let loading = resolver.new_game(&mut playing, guard).unwrap();
        resolver
            .open_pending(&mut playing, loading.guard(), 7112)
            .unwrap();
        let carry = playing
            .session()
            .unwrap()
            .backend()
            .semantic_spell_carry()
            .unwrap();
        let map_panels_default = resolver.package(&entry).unwrap().selection.map_type_id == 2;
        let state = CampaignSaveState {
            definition: resolver
                .package(&entry)
                .unwrap()
                .definition
                .as_ref()
                .clone(),
            phase: CampaignMenuPhase::Results,
            completed_level_id: Some(entry.clone()),
            selected_level_id: Some(destination.clone()),
            completed_levels: vec![entry],
            level_statistics: vec![],
        };
        let mut save = Mc2CampaignMapSave {
            cheats_used: false,
            save_contract: MC2_CAMPAIGN_MAP_SAVE_CONTRACT.to_owned(),
            free_play_all_missions: false,
            state,
            selected_definition: Some(resolver.package(&destination).unwrap().definition.as_ref().clone()),
            semantic_spell_carry: Some(carry.clone()),
            carry_destination_level: Some(destination),
            secret_flow: None,
            source_context: None,
            source_hand_selection_flash_ticks: [0; 2],
            played_cutscenes: None,
            display_settings: StoredDisplaySettings::for_map(playing.identity().display_settings, map_panels_default),
            receipt_sha256: String::new(),
            source_secret_announcement_count: 0,
        };
        save.receipt_sha256 = save.compute_receipt_sha256();
        let bytes = serde_json::to_vec(&save).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7113).unwrap();
        let guard = restored.identity().guard();
        let mut tampered = serde_json::to_value(&save).unwrap();
        tampered["state"]["completed_levels"] = serde_json::json!([]);
        assert!(
            resolver
                .load_replay(
                    &mut restored,
                    guard,
                    7113,
                    &serde_json::to_vec(&tampered).unwrap()
                )
                .is_err()
        );
        assert_eq!(restored.identity().mode, RuntimeMode::Title);
        // A valid envelope digest must not publish a carry that the next
        // destination is guaranteed to reject. Preserve the receiving owner
        // and its retained save across each malformed structural packet.
        let before_identity = restored.identity();
        let before_save = resolver.save_replay(&restored).unwrap();
        let first_spell = *carry.acquired.first().expect("actual entry has a learned spell");
        let mut duplicate_family: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        duplicate_family.semantic_spell_carry.as_mut().unwrap().acquired.push(first_spell);
        let missing_spell = (0..26_u8).filter_map(mc2_spell_kind_for_family)
            .find(|spell| !carry.acquired.contains(spell))
            .expect("entry leaves at least one source family unlearned");
        let mut invalid_selection: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        invalid_selection.semantic_spell_carry.as_mut().unwrap().selected = Some(missing_spell);
        let mut invalid_tier: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        invalid_tier.semantic_spell_carry.as_mut().unwrap().progression = vec![Mc2SemanticSpellProgress {
            spell: first_spell,
            persistent_experience: 0,
            runtime_experience: 0,
            unlocked_tier: 0,
            selected_tier: 1,
        }];
        let mut duplicate_progress: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        let progress = Mc2SemanticSpellProgress {
            spell: first_spell,
            persistent_experience: 0,
            runtime_experience: 0,
            unlocked_tier: 0,
            selected_tier: 0,
        };
        duplicate_progress.semantic_spell_carry.as_mut().unwrap().progression = vec![progress.clone(), progress];
        for mut malformed in [duplicate_family, invalid_selection, invalid_tier, duplicate_progress] {
            malformed.receipt_sha256 = malformed.compute_receipt_sha256();
            assert!(resolver.load_replay(&mut restored, guard, 7113, &serde_json::to_vec(&malformed).unwrap()).is_err(),
                "a re-digested but invalid carry must fail before campaign publication");
            assert_eq!(restored.identity(), before_identity);
            assert_eq!(resolver.save_replay(&restored).unwrap(), before_save);
            assert!(!resolver.pending_spell_carries.lock().unwrap().contains_key(&7113));
        }
        let mut legacy: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        legacy.selected_definition = None;
        legacy.receipt_sha256 = legacy.compute_receipt_sha256();
        let mut legacy_runtime = GameRuntime::<Mc2CampaignBackend>::title(7114).unwrap();
        let legacy_guard = legacy_runtime.identity().guard();
        resolver.load_replay(&mut legacy_runtime, legacy_guard, 7114, &serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(resolver.save_campaign_map(&legacy_runtime).unwrap(), bytes);

        resolver
            .load_replay(&mut restored, guard, 7113, &bytes)
            .unwrap();
        assert!(restored.session().is_none());
        assert_eq!(resolver.save_replay(&restored).unwrap(), bytes);
        let guard = restored.identity().guard();
        resolver
            .campaign_menu_command(&mut restored, guard, CampaignMenuCommand::DismissResults)
            .unwrap();
        let mut retained_map = restored.campaign_menu_snapshot().unwrap();
        // Re-entering from Title has no active results sheet. Its completed
        // missions, frontier, spell carry and retained statistics remain.
        retained_map.completed_level_id = None;
        let guard = restored.identity().guard();
        resolver
            .campaign_menu_command(
                &mut restored,
                guard,
                CampaignMenuCommand::SelectMission {
                    level_id: resolver.flow.entry_level_id().clone(),
                },
            )
            .unwrap();
        let guard = restored.identity().guard();
        let title = resolver
            .campaign_menu_command(&mut restored, guard, CampaignMenuCommand::ReturnTitle)
            .unwrap();
        let title_save = resolver.save_replay(&restored).unwrap();
        assert_eq!(restored.identity(), title, "Title Save is observational");
        let mut title_restored = GameRuntime::<Mc2CampaignBackend>::title(7115).unwrap();
        let title_guard = title_restored.identity().guard();
        resolver
            .load_replay(&mut title_restored, title_guard, 7115, &title_save)
            .unwrap();
        assert_eq!(title_restored.identity().mode, RuntimeMode::Campaign);
        assert_eq!(
            title_restored.campaign_menu_snapshot().unwrap(),
            retained_map,
            "the original title Save loads its retained campaign at the unfinished map frontier"
        );
        let loading = resolver.new_game(&mut restored, title.guard()).unwrap();
        let map = resolver
            .show_new_game_map(&mut restored, loading.guard())
            .unwrap();
        assert_eq!(
            restored.campaign_menu_snapshot().unwrap(),
            retained_map,
            "Title New Game returns to the unfinished frontier without clearing retained progress"
        );
        assert_eq!(
            resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .get(&7113)
                .unwrap()
                .carry,
            carry
        );
        let reopened_map_save = resolver.save_replay(&restored).unwrap();
        let mut reopened_map = GameRuntime::<Mc2CampaignBackend>::title(7114).unwrap();
        let reopened_guard = reopened_map.identity().guard();
        resolver
            .load_replay(&mut reopened_map, reopened_guard, 7114, &reopened_map_save)
            .unwrap();
        assert_eq!(
            reopened_map.campaign_menu_snapshot().unwrap(),
            retained_map,
            "saving after Title preserves carry even though the map is no longer showing a completed results row"
        );
        assert!(
            resolver
                .campaign_menu_command(
                    &mut restored,
                    title.guard(),
                    CampaignMenuCommand::ResetCampaign
                )
                .is_err()
        );
        assert_eq!(
            restored.identity(),
            map,
            "stale reset leaves the campaign and carry intact"
        );
        let guard = restored.identity().guard();
        let loading = resolver
            .campaign_menu_command(&mut restored, guard, CampaignMenuCommand::StartMission)
            .unwrap();
        resolver
            .open_pending(&mut restored, loading.guard(), 7113)
            .unwrap();
        let installed = restored
            .session()
            .unwrap()
            .backend()
            .semantic_spell_carry()
            .unwrap();
        assert!(
            carry
                .acquired
                .iter()
                .all(|spell| installed.acquired.contains(spell))
        );
        assert!(
            !resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .contains_key(&7113)
        );
        let baseline = restored
            .session()
            .unwrap()
            .backend()
            .initial_semantic_spell_carry()
            .unwrap();
        let family = usize::from(mc2_spell_family(SpellKind::Fireball).unwrap());
        assert_ne!(baseline.hand_marks[family], 2);
        let session = restored.session_mut().unwrap();
        let marked = session.step(session.identity().guard(), GameCommand {
            mark_spell: Some(SpellMark {
                spell_id: SemanticId::parse("spell.fireball").unwrap(),
                hand: SpellMarkHand::Right,
                holder_actor: None,
            }),
            ..GameCommand::default()
        }).unwrap();
        assert_eq!(marked.value.player_spells.iter().find(|spell| spell.id.as_str() == "spell.fireball")
            .unwrap().marked_hand, SpellMarkHand::Right);
        let playing = restored.identity();
        let title = resolver
            .close_to_title(
                &mut restored,
                playing.guard(),
                playing.session.unwrap().guard(),
            )
            .unwrap();
        let loading = resolver.new_game(&mut restored, title.guard()).unwrap();
        let map = resolver
            .show_new_game_map(&mut restored, loading.guard())
            .unwrap();
        assert_eq!(restored.campaign_menu_snapshot().unwrap(), retained_map);
        let mut expected_abandon = baseline.clone();
        expected_abandon.hand_marks[family] = 2;
        assert_eq!(
            resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .get(&7113)
                .unwrap()
                .carry,
            expected_abandon,
            "abandon retains live marks and entry progression without promoting in-level pickups or runtime XP"
        );
        let reset = resolver
            .campaign_menu_command(
                &mut restored,
                map.guard(),
                CampaignMenuCommand::ResetCampaign,
            )
            .unwrap();
        let cleared = reset.campaign_menu.unwrap();
        assert!(cleared.completed_levels.is_empty());
        assert!(cleared.level_statistics.is_empty());
        assert_eq!(
            cleared.selected_level_id.as_ref(),
            Some(resolver.flow.entry_level_id())
        );
        assert!(
            !resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .contains_key(&7113)
        );
    }

    #[test]
    fn campaign_map_save_retains_nonempty_cut_history_and_rejects_invalid_bits() {
        use crate::game_runtime::GameRuntime;

        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ]).unwrap();
        let mut source = GameRuntime::<Mc2CampaignBackend>::title(7114).unwrap();
        // Controlled nonempty history exercises save validation; actual
        // playback/marking is checked by the media owner and remains separate.
        source.restore_played_cutscenes(0x21).unwrap();
        let saved = resolver.save_replay(&source).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7115).unwrap();
        let guard = restored.identity().guard();
        resolver.load_replay(&mut restored, guard, 7115, &saved).unwrap();
        assert_eq!(restored.played_cutscenes(), 0x21);
        let mut invalid: Mc2CampaignMapSave = serde_json::from_slice(&saved).unwrap();
        invalid.played_cutscenes = Some(0x40);
        invalid.receipt_sha256 = invalid.compute_receipt_sha256();
        let mut target = GameRuntime::<Mc2CampaignBackend>::title(7116).unwrap();
        let before = target.identity();
        assert!(resolver.load_replay(&mut target, before.guard(), 7116, &serde_json::to_vec(&invalid).unwrap()).is_err());
        assert_eq!(target.identity(), before);
    }

    #[test]
    fn runtime_package_resolver_stale_guard_precedes_pending_spell_carry() {
        use crate::game_runtime::{
            GameRuntime, RuntimeGuardErrorCode, RuntimeMode, RuntimeTransitionError,
        };

        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(level_one_descriptor_fixture_path()),
            Mc2CampaignInputs::new(descriptor_fixture_path()),
            Mc2CampaignInputs::new(level_three_descriptor_fixture_path()),
        ])
        .unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(94).unwrap();
        let title = runtime.identity();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        let playing = resolver
            .open_pending(&mut runtime, loading.guard(), 94)
            .unwrap();
        let session_guard = playing.session.as_ref().unwrap().guard();
        let snapshot = runtime.session().unwrap().snapshot();
        let carry = runtime
            .session()
            .unwrap()
            .backend()
            .semantic_spell_carry()
            .unwrap();
        assert_eq!(
            resolver.accept_transition(&mut runtime, playing.guard(), session_guard),
            Err(RuntimeTransitionError::CompletionNotReady)
        );
        assert_eq!(runtime.identity(), playing);
        assert_eq!(runtime.session().unwrap().snapshot(), snapshot);

        let title = runtime.close(playing.guard(), session_guard).unwrap();
        let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
        let pending = Mc2PendingSpellCarry {
            session_generation: session_guard.generation + 1,
            destination_level: resolver.flow().entry_level_id().clone(),
            carry: carry.clone(),
            source_secret_announcement_count: 0,
        };
        // Reproduce only the resolver storage condition created by an accepted
        // edge. Opening/closing above uses the real package and public runtime
        // lifecycle; this fixture does not claim gameplay completion.
        resolver
            .pending_spell_carries
            .lock()
            .unwrap()
            .insert(loading.runtime_id, pending.clone());
        assert_eq!(loading.mode, RuntimeMode::Loading);
        assert!(runtime.session().is_none());

        assert!(matches!(
            resolver.cancel_loading(&mut runtime, playing.guard()),
            Err(RuntimeTransitionError::Guard(_))
        ));
        assert_eq!(runtime.identity(), loading);
        assert_eq!(
            resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .get(&loading.runtime_id),
            Some(&pending)
        );

        let rejected = resolver.accept_transition(&mut runtime, playing.guard(), session_guard);
        assert!(matches!(
            rejected,
            Err(RuntimeTransitionError::Guard(error))
                if error.code == RuntimeGuardErrorCode::GenerationMismatch
                    && error.expected == loading && error.actual == playing.guard()
        ));
        assert_eq!(runtime.identity(), loading);
        assert!(runtime.session().is_none());
        assert_eq!(
            resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .get(&loading.runtime_id),
            Some(&pending)
        );

        // A current outer guard retains the existing pending-carry rejection.
        let rejected = resolver.accept_transition(&mut runtime, loading.guard(), session_guard);
        assert!(matches!(
            rejected,
            Err(RuntimeTransitionError::InvalidRuntimeFlow { message })
                if message == "resolver already owns a pending spell carry for this runtime"
        ));
        assert_eq!(runtime.identity(), loading);
        assert_eq!(
            resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .get(&loading.runtime_id),
            Some(&pending)
        );
        let reopened = resolver
            .open_pending(&mut runtime, loading.guard(), 94)
            .unwrap();
        assert_eq!(reopened.mode, RuntimeMode::Playing);
        assert!(reopened.session.as_ref().unwrap().generation > session_guard.generation);
        assert_eq!(
            runtime
                .session()
                .unwrap()
                .backend()
                .semantic_spell_carry()
                .unwrap(),
            carry
        );
        assert!(
            !resolver
                .pending_spell_carries
                .lock()
                .unwrap()
                .contains_key(&loading.runtime_id)
        );
    }

    #[test]
    fn runtime_package_resolver_canonicalizes_order_and_rejects_open_flow_sets() {
        let level_one = level_one_descriptor_fixture_path();
        let level_two = descriptor_fixture_path();
        let level_three = level_three_descriptor_fixture_path();
        let forward = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(&level_one),
            Mc2CampaignInputs::new(&level_two),
            Mc2CampaignInputs::new(&level_three),
        ])
        .unwrap();
        let reverse = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(&level_three),
            Mc2CampaignInputs::new(&level_two),
            Mc2CampaignInputs::new(&level_one),
        ])
        .unwrap();
        assert_eq!(forward.flow(), reverse.flow());
        assert_eq!(
            forward.flow().bound_level_id(),
            forward.flow().entry_level_id()
        );

        let incomplete = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(&level_one),
            Mc2CampaignInputs::new(&level_three),
        ])
        .unwrap_err();
        assert_eq!(incomplete.code, DefinitionErrorCode::DependencyFailed);

        let duplicate = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::new(&level_one),
            Mc2CampaignInputs::new(&level_one),
            Mc2CampaignInputs::new(&level_two),
            Mc2CampaignInputs::new(&level_three),
        ])
        .unwrap_err();
        assert_eq!(duplicate.code, DefinitionErrorCode::DuplicateBinding);

        // No-Claim: this constructor gate proves only definition-derived,
        // order-independent closure for the three qualified resource roots.
        // It does not validate owner-cache bytes, install/discover packages,
        // open gameplay, or consume a completion edge.
    }
