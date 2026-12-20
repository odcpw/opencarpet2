

    #[test]
    fn retained_portal_workspace_binds_only_its_authored_content_and_preserves_reset_guards() {
        use crate::game_definition::WorkspaceStore;
        use crate::level_definition::{LevelDefinition, LevelEntityKind, SceneryKind, SwitchKind};
        let package = std::env::var_os("MC_SOURCE4_CAMPAIGN_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            PathBuf::from,
        );
        let catalog = default_catalog().unwrap();
        let original = load_mc2_campaign(&package, &catalog).unwrap();
        let original_level = original.level_definition().unwrap();
        let mut encoded = serde_json::to_value(original_level).unwrap();
        let mut pair = Vec::new();
        for (index, entity) in original_level.entities().iter().enumerate() {
            if matches!(
                entity.kind(),
                LevelEntityKind::Scenery(SceneryKind::SecretPortal)
                    | LevelEntityKind::Switch(SwitchKind::SecretEntryTrigger)
            ) {
                assert_eq!(entity.activation_group().unwrap().get(), 6);
                encoded["entities"][index]["activation_group"] = serde_json::json!(4);
                // This fixture predates the position authoring capability.
                encoded["entities"][index].as_object_mut().unwrap().remove("position_access");
                pair.push(index);
            }
        }
        assert_eq!(pair.len(), 2);
        let level: LevelDefinition = serde_json::from_value(encoded.clone()).unwrap();
        // Ordinary reopen/reset admission stays strict; only a new authored
        // baseline may adopt this content, with its own immutable hash.
        assert!(
            level
                .verify_session_reset_variant_of(original_level)
                .is_err()
        );
        let variant = sim_definition::adapter::with_level_definition(original.clone(), level);
        assert_ne!(variant.definition_hash(), original.definition_hash());
        assert_eq!(variant.package_graph_hash(), original.package_graph_hash());
        assert_eq!(
            variant.artifact_graph_hash(),
            original.artifact_graph_hash()
        );
        assert_eq!(variant.provenance(), original.provenance());
        assert!(
            variant
                .verify_semantic_variant_of(&original, &catalog)
                .is_err()
        );
        let workspace = std::env::var_os("MC_RETAINED_SECRET_WORKSPACE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/secret-entry-20261110-integration/retained-source4-workspace"),
            PathBuf::from,
        );
        if !workspace.join("workspace-state.json").exists() {
            // WorkspaceStore owns its canonical filename and exclusive create.
            // Repeated checks may reopen the identical retained authored input.
            match WorkspaceStore::create(&workspace, "source4-secret-portal", variant.clone()) {
                Ok(_) => {}
                Err(error)
                    if error.code
                        == crate::game_definition::TransactionErrorCode::WorkspaceExists => {}
                Err(error) => panic!("cannot retain portal workspace: {error}"),
            }
        }
        let retained = WorkspaceStore::open(&workspace)
            .active_definition()
            .unwrap();
        assert_eq!(retained, variant);
        let mut game = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(retained.clone()),
            624_004,
            Mc2CampaignInputs::new(&package),
        )
        .unwrap();
        let features = game
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .mission
            .authored_features()
            .to_vec();
        assert_eq!(features[75].activation_group, 4);
        assert_eq!(features[76].activation_group, 4);
        let original_features = crate::mission_content::authored_feature::parse_authored_features(
            &std::fs::read(package.join("authored-level.bin")).unwrap(),
        )
        .unwrap();
        for (before, after) in original_features.iter().zip(&features) {
            let mut expected = *before;
            if matches!(before.index, 75 | 76) {
                expected.activation_group = 4;
            }
            assert_eq!(*after, expected);
        }
        game.advance(game.identity().guard(), GameCommand::default())
            .unwrap();
        let old_guard = game.identity().guard();
        game.reset(old_guard).unwrap();
        assert!(game.snapshot().identity.generation > old_guard.generation);
        assert_eq!(
            game.definition().definition_hash(),
            retained.definition_hash()
        );
        assert_eq!(
            game.backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .mission
                .authored_features(),
            features
        );
        assert!(game.advance(old_guard, GameCommand::default()).is_err());
        // The installed resolver must read the retained workspace itself,
        // rather than relying on the definition supplied to the direct open.
        // These real packages close the existing catalog; no campaign frontier
        // or completed predecessor is constructed to open this local session.
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let mut installed_inputs = [
            "mc-bhq8-level1-collision-v5-night",
            "level2-day-block32-campaign-v2",
            "level3-day-block32-campaign-recipe-v2",
            "mc-bhq6-ordinary-20261025-zclu5fjj/level4",
            "mc-paj2-source30-campaign-package",
        ]
        .map(|path| Mc2CampaignInputs::new(generated.join(path)))
        .to_vec();
        installed_inputs.push(Mc2CampaignInputs::new(&package).with_authored_workspace(&workspace));
        let resolver = Mc2RuntimePackageResolver::load(installed_inputs).unwrap();
        let source4_id = original.runtime_flow().unwrap().bound_level_id();
        let installed = resolver.package(source4_id).unwrap();
        assert_eq!(installed.selection, CampaignSelection::ordinary(5).unwrap());
        assert_eq!(installed.inputs.package_root, package);
        assert_eq!(
            installed.inputs.authored_workspace.as_ref(),
            Some(&workspace)
        );
        assert_eq!(
            installed.definition.level_definition(),
            retained.level_definition()
        );
        assert_eq!(
            installed.definition.package_graph_hash(),
            retained.package_graph_hash()
        );
        assert_eq!(
            installed.definition.artifact_graph_hash(),
            retained.artifact_graph_hash()
        );
        assert_eq!(installed.definition.provenance(), retained.provenance());
        let installed_flow =
            runtime_catalog::compose_mc2_source_catalog(CampaignSelection::ordinary(5).unwrap(), 5, &[30]).unwrap();
        assert_eq!(installed.definition.runtime_flow(), Some(&installed_flow));
        assert_eq!(
            *installed.definition,
            with_level_and_runtime_flow(
                retained.clone(),
                retained.level_definition().unwrap().clone(),
                installed_flow
            )
        );
        let mut installed_game = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&installed.definition),
            624_005,
            installed.inputs.clone(),
        )
        .unwrap();
        assert_eq!(installed_game.definition(), &installed.definition);
        assert_eq!(
            installed_game
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .mission
                .authored_features(),
            features
        );
        let installed_before = installed_game.identity();
        installed_game
            .step(installed_before.guard(), GameCommand::default())
            .unwrap();
        assert!(installed_game.identity().tick > installed_before.tick);
        assert!(
            installed_game
                .backend()
                .campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        eprintln!(
            "retainedresolver: level={} workspace={} installeddefinition={} tick={}",
            source4_id.as_str(),
            workspace.display(),
            installed_game.definition().definition_hash(),
            installed_game.identity().tick
        );
        for case in 0..4 {
            let mut invalid = encoded.clone();
            match case {
                0 => invalid["entities"][pair[0]]["activation_group"] = serde_json::json!(0),
                1 => invalid["entities"][pair[1]]["activation_group"] = serde_json::json!(3),
                2 => {
                    let other = (0..original_level.entities().len())
                        .find(|index| !pair.contains(index))
                        .unwrap();
                    let x = invalid["entities"][other]["position"]["x"]
                        .as_u64()
                        .unwrap();
                    invalid["entities"][other]["position"]["x"] = serde_json::json!((x + 1) & 255);
                    // Ensure the independent original row actually changed.
                    assert_ne!(invalid, encoded);
                }
                _ => invalid["objectives"] = serde_json::json!([]),
            }
            if let Ok(level) = serde_json::from_value::<LevelDefinition>(invalid) {
                let invalid =
                    sim_definition::adapter::with_level_definition(original.clone(), level);
                assert!(
                    GameSession::open(
                        &Mc2CampaignAdapter,
                        Arc::new(invalid),
                        624_010 + case,
                        Mc2CampaignInputs::new(&package)
                    )
                    .is_err(),
                    "case {case}"
                );
            }
        }
        let mut corrupt = serde_json::to_value(&retained).unwrap();
        corrupt["provenance"]["source_sha256"] = serde_json::json!("00".repeat(32));
        let corrupt = serde_json::from_value::<GameDefinition>(corrupt).unwrap();
        assert_ne!(corrupt.provenance(), retained.provenance());
        assert!(
            GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(corrupt),
                624_020,
                Mc2CampaignInputs::new(&package)
            )
            .is_err()
        );
        eprintln!(
            "retainedportalworkspace={} definition={} basepackage={}",
            workspace.display(),
            retained.definition_hash(),
            retained.package_graph_hash()
        );
    }

    #[test]
    fn actual_tklom_dragon_absence_secret_entry_and_karakir_parent_return() {
        run_tklom_secret_route(false);
    }

    #[test]
    fn published_tklom_secret_relocation_uses_the_original_group_and_route_after_cold_load() {
        run_tklom_secret_route(true);
    }

    fn run_tklom_secret_route(relocate: bool) {
        use crate::native_world::player_lifecycle_tests::{
            complete_tklom_rival_objectives_for_test, rival_test_contact as contact,
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        };
        use crate::game_runtime::{
            CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime,
            RuntimeMode, RuntimeTransitionError, SecretTransitionKind,
        };
        use crate::native_world::Mc2DispatchEvent;
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let mut inputs = resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        ).collect::<Vec<_>>();
        let portal_tile = if relocate { (190, 213) } else { (186, 213) };
        let trigger_tile = if relocate { (170, 222) } else { (161, 222) };
        let workspace = relocate.then(|| {
            let catalog = default_catalog().unwrap();
            let source = inputs.iter_mut().find(|input| {
                crate::campaign::spec::CampaignDefinition::declared_selection(&input.package_root)
                    .unwrap() == CampaignSelection::ordinary(5).unwrap()
            }).unwrap();
            let base = load_mc2_campaign_with_owner_cache(
                &source.package_root, source.owner_cache.as_ref().unwrap(), &catalog,
            ).unwrap();
            let label = "tklom-secret-relocation";
            let path = temporary_workspace_path(label);
            let store = WorkspaceStore::create(&path, label, base.clone()).unwrap();
            let change = ChangeSetBuilder::new(label, &base, label, RequestedTiming::SessionReset)
                .move_entity_from(
                    crate::level_definition::LevelEntityId::parse("scenery.secret_portal.at_186_213").unwrap(),
                    TilePosition { x: 186, y: 213 }, TilePosition { x: portal_tile.0, y: portal_tile.1 },
                )
                .move_entity_from(
                    crate::level_definition::LevelEntityId::parse("switch.secret_entry_trigger.at_161_222").unwrap(),
                    TilePosition { x: 161, y: 222 }, TilePosition { x: trigger_tile.0, y: trigger_tile.1 },
                )
                .build().unwrap();
            let validation = store.validate(&catalog, change.clone()).unwrap();
            assert!(validation.accepted, "{:?}", validation.diagnostics);
            store.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
            *source = source.clone().with_authored_workspace(&path);
            path
        });
        let resolver = Mc2RuntimePackageResolver::load(inputs.iter().cloned()).unwrap();
        let source = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::ordinary(5).unwrap()).unwrap();
        let secret = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(30).unwrap()).unwrap();
        let origin = source.definition.runtime_flow().unwrap().bound_level_id().clone();
        let secret_id = secret.definition.runtime_flow().unwrap().bound_level_id().clone();
        let origin_index = resolver.flow().entries().iter().position(|row| row.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|row| row.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(origin.clone()),
            completed_levels,
            level_statistics: Vec::new(),
        };
        // Declared arrival frontier and Possession inventory. All T'Klom
        // objectives, source producers, contacts and portal outcomes are live.
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8450).unwrap();
        install_owner_return_media(&mut runtime);
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "T'Klom parent must be installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8450).unwrap();
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let game = runtime.session_mut().unwrap();
        let features = sim(game).mission().authored_features();
        assert_eq!((features[73].kind, features[73].subtype, features[73].activation_group, features[73].stage_tag), (11, 13, 1, 6));
        assert_eq!((features[75].kind, features[75].subtype, features[75].activation_group), (14, 4, 6));
        assert_eq!((features[76].kind, features[76].subtype, features[76].activation_group), (11, 31, 6));
        if relocate {
            let bytes = std::fs::read(source.inputs.package_root.join("authored-level.bin")).unwrap();
            let mut expected = crate::mission_content::authored_feature::parse_authored_features(&bytes).unwrap();
            (expected[75].tile_x, expected[75].tile_y) = portal_tile;
            (expected[76].tile_x, expected[76].tile_y) = trigger_tile;
            assert_eq!(features, expected);
        }
        let expected_group = features.iter().filter(|row| row.kind != 0 && row.activation_group == 6)
            .map(|row| row.index).collect::<Vec<_>>();
        let initial_dragons = sim(game).source_arena().rebuilt_class5_model_slots()[0].iter()
            .map(|slot| sim(game).source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
        assert_eq!(initial_dragons.len(), 5, "five real reset Dragons block the group6 absence producer");
        assert!(sim(game).world_objects().authored_switch_producers().iter().all(|row| row.authored_index != 73));
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 75));
        complete_tklom_rival_objectives_for_test(game);
        let player = sim(game).state.entity_index;
        let gate = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 73 && row.model == 13 && row.stage_tag == 6)
            .expect("actual objective-produced Dragon absence controller73");
        let gate_handle = sim(game).source_arena().handle(gate.source_entity_index).unwrap();
        let dragons = sim(game).source_arena().rebuilt_class5_model_slots()[0].iter()
            .filter_map(|slot| sim(game).source_arena().handle(*slot)).collect::<Vec<_>>();
        assert!(!dragons.is_empty() && dragons.iter().all(|handle| initial_dragons.contains(handle)),
            "actual source Dragons must still block controller73: initial={initial_dragons:?}, current={dragons:?}");
        let survivor = *dragons.last().unwrap();
        for handle in &dragons[..dragons.len()-1] {
            let life = sim(game).entities()[usize::from(handle.source_slot)].life;
            contact(game, handle.source_slot, player, life);
        }
        for _ in 0..256 {
            step(game);
            assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 75),
                "a living Dragon must prevent the actual group6 portal producer");
            let remaining = &sim(game).source_arena().rebuilt_class5_model_slots()[0];
            if remaining.as_slice() == [survivor.source_slot] { break; }
        }
        assert_eq!(sim(game).source_arena().handle(survivor.source_slot), Some(survivor));
        assert_eq!(sim(game).source_arena().rebuilt_class5_model_slots()[0], [survivor.source_slot]);
        assert_eq!(sim(game).source_arena().handle(gate.source_entity_index), Some(gate_handle));
        for _ in 0..4 {
            step(game);
            assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 75));
            assert_eq!(sim(game).source_arena().handle(survivor.source_slot), Some(survivor));
        }
        let life = sim(game).entities()[usize::from(survivor.source_slot)].life;
        contact(game, survivor.source_slot, player, life);
        let mut produced = false;
        for _ in 0..256 {
            step(game);
            if let Some(actual) = sim(game).dispatch_events().iter().find_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 6, authored_indices, .. }
                    if *source_slot == gate.source_entity_index => Some(authored_indices),
                _ => None,
            }) {
                assert_eq!(actual.as_ref(), expected_group.as_slice());
                produced = true;
                break;
            }
        }
        assert!(produced, "actual Dragon absence and source countdown must publish the entire original group6");
        let group_dragons = sim(game).world_objects().authored_class5().iter()
            .filter(|row| row.active && row.model == 0 && [146, 147, 150, 151, 152, 153].contains(&row.authored_index))
            .map(|row| (row.authored_index, sim(game).source_arena().handle(row.source_entity_index)))
            .collect::<Vec<_>>();
        assert_eq!(group_dragons.len(), 6, "the same real group6 scan constructs its six authored Dragons");
        assert!(group_dragons.iter().all(|(_, handle)| handle.is_some()));
        let portal = *sim(game).world_objects().authored_class14().iter()
            .find(|row| row.active && row.authored_index == 75 && row.model == 4)
            .expect("actual authored secret portal75");
        let trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 76 && row.model == 31)
            .expect("actual authored secret entry76");
        let portal_handle = sim(game).source_arena().handle(portal.source_entity_index).unwrap();
        let trigger_handle = sim(game).source_arena().handle(trigger.source_entity_index).unwrap();
        assert_ne!(portal_handle, trigger_handle);
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), portal_tile);
        assert_eq!((trigger.position.x >> 8, trigger.position.y >> 8), trigger_tile);
        assert_eq!(portal.control_flags & 1, 1, "actual portal is hidden until the source overlap");
        assert!(!sim(game).secret_entry_ready());
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let mut arrival = trigger.position;
        arrival.z = sim(game).canonical_terrain().ground_height(arrival)
            .checked_add(sim(game).profile().ground_clearance).unwrap();
        assert_eq!(crate::resolve_legacy_movement(&mut crate::FlightState::default(), arrival, arrival,
            sim(game).profile(), sim(game).canonical_terrain()), crate::MovementResolution::Accept(arrival));
        sim_mut(game).set_entity_position(player, arrival).unwrap();
        for _ in 0..700 {
            if sim(game).secret_entry_ready() { break; }
            step(game);
        }
        let entry = sim(game).level_exit_sequence();
        assert!(entry.complete && sim(game).secret_entry_ready());
        assert_eq!((entry.trigger_entity_index, entry.portal_entity_index, entry.result_code),
            (trigger_handle.source_slot, portal_handle.source_slot, 0x1a));
        assert!(sim(game).source_arena().resolve(trigger_handle).is_none(), "the actual entry trigger reclaims");
        assert_eq!(sim(game).source_arena().handle(portal_handle.source_slot), Some(portal_handle));
        if let Some(workspace) = workspace {
            let definition_hash = game.definition().definition_hash().to_owned();
            let save = resolver.save_game_state(&runtime).unwrap();
            let cold_resolver = Mc2RuntimePackageResolver::load(inputs).unwrap();
            let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8459).unwrap();
            let title = cold.identity();
            let restored = cold_resolver.load_game_state(&mut cold, title.guard(), 8459, &save, None).unwrap();
            let session = cold.session().unwrap();
            assert_eq!(session.definition().definition_hash(), definition_hash);
            assert_eq!(sim(session).level_exit_sequence(), entry);
            let session_guard = session.identity().guard();
            let entered = cold_resolver.advance_secret_if_ready(&mut cold, restored.guard(), session_guard)
                .unwrap().expect("restored relocated portal enters its original secret");
            assert!(entered.verify());
            assert_eq!(entered.kind, SecretTransitionKind::Entry);
            assert_eq!(entered.origin_level_id, origin);
            assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
            std::fs::remove_dir_all(workspace).unwrap();
            return;
        }
        let inherited = game.backend().transition_spell_carry().unwrap();
        let outer = runtime.identity().guard();
        let session_guard = runtime.session().unwrap().identity().guard();
        let entered = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard).unwrap()
            .expect("the actual source entry result must open Karakir through the resolver");
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert!(!entered.before.display_settings.panels_opaque, "T'Klom is a Day map");
        assert_eq!(entered.after.display_settings, crate::game_runtime::DisplaySettings {
            panels_opaque: true, ..entered.before.display_settings
        }, "the Cave LevelInit changes only panel opacity in the published receipt");
        assert_eq!(runtime.identity(), entered.after);
        let entry_save = resolver.save_replay(&runtime).unwrap();
        let mut entry_cold = GameRuntime::<Mc2CampaignBackend>::title(8459).unwrap();
        install_owner_return_media(&mut entry_cold);
        let title = entry_cold.identity();
        let reloaded = resolver.load_replay(&mut entry_cold, title.guard(), 8459, &entry_save).unwrap();
        assert_eq!(reloaded.display_settings, entered.after.display_settings,
            "a real Day-to-Cave portal entry cold-loads with its LevelInit setting");
        // Branch from the actual portal-produced entry, rather than constructing
        // a secret transition, and exercise the same abandon owner used by Close.
        let paused = entry_cold.pause(reloaded.guard()).unwrap();
        let abandoned = resolver.abandon_secret_if_active(&mut entry_cold, paused.guard(),
            paused.session.as_ref().unwrap().guard()).unwrap().expect("real secret entry can be abandoned");
        assert_eq!(abandoned.kind, SecretTransitionKind::AbandonedReturn);
        assert_eq!(abandoned.origin_level_id, origin);
        let progress = abandoned.after.secret_campaign.as_ref().unwrap();
        assert_eq!(progress.discovered_levels, [secret_id.clone()]);
        assert!(progress.completed_levels.is_empty());
        assert!(progress.level_statistics.is_empty());
        assert!(entry_cold.campaign_return_active());
        play_owner_return_clip(&mut entry_cold, "cut1", 529, None);
        let unfinished_map = entry_cold.identity();
        let unfinished_save = resolver.save_replay(&entry_cold).unwrap();
        let mut map_cold = GameRuntime::<Mc2CampaignBackend>::title(8460).unwrap();
        install_owner_return_media(&mut map_cold);
        let guard = map_cold.identity().guard();
        let unfinished_loaded = resolver.load_replay(&mut map_cold, guard, 8460, &unfinished_save).unwrap();
        assert_eq!(unfinished_loaded.campaign_menu, unfinished_map.campaign_menu);
        assert_eq!(unfinished_loaded.secret_campaign, unfinished_map.secret_campaign,
            "a real discovered-unfinished secret and its frontier survive cold map load");
        assert_eq!(map_cold.played_cutscenes(), 1, "the real CUT1 playback survives cold map load");

        // Re-enter the actual discovered portal from the cold map. Completing
        // Karakir must not queue the already-played parent cut a second time.
        let selected_cold = resolver.campaign_menu_command(&mut map_cold, unfinished_loaded.guard(),
            CampaignMenuCommand::SelectMission { level_id: secret_id.clone() }).unwrap();
        let loading_cold = resolver.campaign_menu_command(&mut map_cold, selected_cold.guard(),
            CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut map_cold, loading_cold.guard(), 8460).unwrap();
        assert_eq!(map_cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(map_cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        let cold_return = complete_source_thirty_castle_and_exit(&resolver, &mut map_cold);
        assert_eq!(cold_return.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(cold_return.origin_level_id, origin);
        assert_eq!(map_cold.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        assert!(!map_cold.campaign_return_active(), "cold secret completion must not replay CUT1");
        assert_eq!(map_cold.played_cutscenes(), 1);

        let selected = resolver.campaign_menu_command(&mut entry_cold, abandoned.after.guard(),
            CampaignMenuCommand::SelectMission { level_id: secret_id.clone() }).unwrap();
        let loading = resolver.campaign_menu_command(&mut entry_cold, selected.guard(),
            CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut entry_cold, loading.guard(), 8459).unwrap();
        assert_eq!(entry_cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(entry_cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        let revisit = complete_source_thirty_castle_and_exit(&resolver, &mut entry_cold);
        assert_eq!(revisit.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(revisit.origin_level_id, origin);
        assert_eq!(entry_cold.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        assert!(!entry_cold.campaign_return_active(), "abandon then completion must not replay CUT1");
        assert_eq!(entry_cold.played_cutscenes(), 1);
        let completed_map = entry_cold.identity();
        let completed_save = resolver.save_replay(&entry_cold).unwrap();
        let mut completed_cold = GameRuntime::<Mc2CampaignBackend>::title(8461).unwrap();
        let guard = completed_cold.identity().guard();
        let completed_loaded = resolver.load_replay(&mut completed_cold, guard, 8461, &completed_save).unwrap();
        assert_eq!(completed_loaded.campaign_menu, completed_map.campaign_menu);
        assert_eq!(completed_loaded.secret_campaign, completed_map.secret_campaign,
            "a completed secret retains its badge and statistics across cold map load");
        assert_eq!(runtime.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        assert_eq!(crate::native_world::tests::complete_karakir_earned_mana_and_exit(runtime.session_mut().unwrap()), 0x0a);
        let won = runtime.session().unwrap();
        let GameCompletionStatus::Completed { completion } = won.backend().completion_status()
            else { panic!("Karakir's actual exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = won.backend().transition_spell_carry().unwrap();
        let session_guard = won.identity().guard();
        let outer = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard)
            .unwrap().expect("the actual secret completion must return to the retained parent");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_id);
        assert_eq!(results[0].statistics, statistics);
        assert!(runtime.campaign_return_active(), "first T'Klom return queues source CUT1");
        play_owner_return_clip(&mut runtime, "cut1", 529, None);
        assert_eq!(runtime.played_cutscenes(), 1);
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8451).unwrap();
        let cold_guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, cold_guard, 8451, &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 8451).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
    }

    #[test]
    fn actual_ul_buthnen_house_secret_entry_and_ymbul_parent_return() {
        use crate::combat::area::{AreaDamage, Shape};
        use crate::game_runtime::{
            CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState, GameRuntime,
            RuntimeMode, RuntimeTransitionError, SecretTransitionKind,
        };
        use crate::native_world::{Mc2DispatchEvent, area_damage, player_lifecycle_tests::{
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        }};
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let source = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::ordinary(8).unwrap()).unwrap();
        let secret = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(31).unwrap()).unwrap();
        let origin = source.definition.runtime_flow().unwrap().bound_level_id().clone();
        let secret_id = secret.definition.runtime_flow().unwrap().bound_level_id().clone();
        let origin_index = resolver.flow().entries().iter().position(|row| row.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|row| row.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect,
            completed_level_id: None,
            selected_level_id: Some(origin.clone()),
            completed_levels,
            level_statistics: Vec::new(),
        };
        // Declared arrival frontier and Possession inventory. Mission goals,
        // area entry, House lifecycle, portal and return remain source-owned.
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(8480).unwrap();
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "Ul'Buthnen parent must be installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 8480).unwrap();
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let game = runtime.session_mut().unwrap();
        let features = sim(game).mission().authored_features();
        assert_eq!((features[314].kind, features[314].subtype, features[314].activation_group, features[314].stage_tag),
            (11, 0, 29, 31));
        assert_eq!((features[315].kind, features[315].subtype, features[315].activation_group,
            features[315].parameter_1, features[315].parameter_2), (10, 45, 31, 23, 32));
        assert_eq!((features[316].kind, features[316].subtype, features[316].activation_group), (11, 31, 32));
        assert_eq!((features[319].kind, features[319].subtype, features[319].activation_group), (14, 4, 32));
        let group31 = features.iter().filter(|row| row.kind != 0 && row.activation_group == 31)
            .map(|row| row.index).collect::<Vec<_>>();
        let group32 = features.iter().filter(|row| row.kind != 0 && row.activation_group == 32)
            .map(|row| row.index).collect::<Vec<_>>();
        assert_eq!(group31, [70, 315]);
        assert_eq!(group32, [305, 316, 317, 318, 319]);
        crate::native_world::creatures::creature_21::tests::complete_ul_buthnen_objectives_for_test(game);
        let player = sim(game).state.entity_index;
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 314 && row.model == 0 && row.stage_tag == 31)
            .expect("actual objective-produced area314");
        let trigger_handle = sim(game).source_arena().handle(trigger.source_entity_index).unwrap();
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 319));
        let position = {
            let state = sim(game);
            let terrain = state.canonical_terrain();
            let extent = i32::from(trigger.word_10) * 256;
            (-15_i16..=15).flat_map(|dy| (-15_i16..=15).map(move |dx| {
                let mut position = crate::Position {
                    x: trigger.position.x.wrapping_add_signed(dx * 256),
                    y: trigger.position.y.wrapping_add_signed(dy * 256), z: 0,
                };
                position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                (dx, dy, position)
            })).filter(|(_, _, position)| {
                let dx = i32::from(position.x.wrapping_sub(trigger.position.x) as i16).abs();
                let dy = i32::from(position.y.wrapping_sub(trigger.position.y) as i16).abs();
                dx < extent && dy < extent
                    && crate::resolve_legacy_movement(&mut crate::FlightState::default(), *position, *position,
                        state.profile(), terrain) == crate::MovementResolution::Accept(*position)
            }).min_by_key(|(dx, dy, _)| i32::from(*dx).pow(2) + i32::from(*dy).pow(2))
                .map(|(_, _, position)| position)
                .expect("the actual group31 area admits a cave-valid player position")
        };
        sim_mut(game).set_entity_position(player, position).unwrap();
        let mut produced31 = false;
        for _ in 0..128 {
            step(game);
            if let Some(actual) = sim(game).dispatch_events().iter().find_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 31, authored_indices, .. }
                    if *source_slot == trigger_handle.source_slot => Some(authored_indices),
                _ => None,
            }) {
                assert_eq!(actual.as_ref(), group31.as_slice());
                produced31 = true;
                break;
            }
        }
        assert!(produced31, "the actual source area314 must publish group31");
        let initial_house = *sim(game).ordinary().houses().iter().find(|row|
            row.active && row.building_index == 23 && row.xtype == 32)
            .expect("actual authored House315 begins at BUILD23 with xtype32");
        let house_handle = sim(game).source_arena().handle(initial_house.entity_index).unwrap();
        assert!(initial_house.life >= 0);
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 319),
            "the living source House has not published the secret portal");
        let mut struck = BTreeSet::new();
        let mut stages = Vec::new();
        let mut produced32 = false;
        for _ in 0..512 {
            if let Some(house) = sim(game).ordinary().houses().iter()
                .find(|row| row.active && row.xtype == 32 && row.action == 52 && row.life >= 0).copied()
            {
                let handle = sim(game).source_arena().handle(house.entity_index).unwrap();
                if struck.insert((handle.source_slot, handle.generation)) {
                    stages.push(house.building_index);
                    let request = AreaDamage { position: house.position,
                        shape: Shape { half_width: 1, half_depth: 1,
                            vertical_offset: house.collision_vertical_offset, half_height: 1 },
                        owner: player, payload: u16::MAX, selector: (10, 45), mode: 0 };
                    let live = &mut sim_mut(game).session.state.live;
                    let hits = area_damage::apply(&mut live.arena,
                        Some(area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)),
                        Some((player, live.core.state.position)), request).unwrap();
                    assert!(hits > 0, "actual source area admission must accept House315 generation {handle:?}");
                    let admitted = sim(game).ordinary().houses().iter()
                        .find(|row| row.active && row.entity_index == handle.source_slot)
                        .expect("the current House still owns the accepted mailbox");
                    assert!(admitted.pending_damage > 0 && admitted.pending_attacker == player as i16,
                        "actual selected House315 must receive the admitted player packet: {admitted:?}");
                }
            }
            step(game);
            if let Some((slot, actual)) = sim(game).dispatch_events().iter().find_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 32, authored_indices, .. } =>
                    Some((*source_slot, authored_indices)),
                _ => None,
            }) {
                assert!(sim(game).ordinary().houses().iter().any(|row| row.entity_index == slot
                    && row.building_index == 28 && row.xtype == 32),
                    "the actual final House stage, not a staged switch, publishes group32");
                assert_eq!(actual.as_ref(), group32.as_slice());
                produced32 = true;
                break;
            }
        }
        assert_eq!(stages, [23, 24, 28], "actual House315 source stages receive selected contacts");
        assert!(produced32, "the real House final destruction must publish group32");
        assert!(sim(game).source_arena().resolve(house_handle).is_none(),
            "the original House315 generation reclaims naturally");
        let portal = *sim(game).world_objects().authored_class14().iter()
            .find(|row| row.active && row.authored_index == 319 && row.model == 4)
            .expect("actual authored secret portal319");
        let entry_trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 316 && row.model == 31)
            .expect("actual authored secret entry316");
        let portal_handle = sim(game).source_arena().handle(portal.source_entity_index).unwrap();
        let entry_handle = sim(game).source_arena().handle(entry_trigger.source_entity_index).unwrap();
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), (169, 54));
        assert_eq!((entry_trigger.position.x >> 8, entry_trigger.position.y >> 8), (123, 131));
        assert_eq!(portal.control_flags & 1, 1);
        assert!(!sim(game).secret_entry_ready());
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let arrival = {
            let state = sim(game);
            let terrain = state.canonical_terrain();
            (-2_i16..=2).flat_map(|dy| (-2_i16..=2).map(move |dx| {
                let mut position = crate::Position {
                    x: entry_trigger.position.x.wrapping_add_signed(dx * 128),
                    y: entry_trigger.position.y.wrapping_add_signed(dy * 128), z: 0,
                };
                position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                position
            })).find(|position| crate::resolve_legacy_movement(&mut crate::FlightState::default(),
                *position, *position, state.profile(), terrain) == crate::MovementResolution::Accept(*position))
                .expect("actual entry316 admits a cave-valid player position")
        };
        sim_mut(game).set_entity_position(player, arrival).unwrap();
        for _ in 0..700 {
            if sim(game).secret_entry_ready() { break; }
            step(game);
        }
        let entry = sim(game).level_exit_sequence();
        assert!(entry.complete && sim(game).secret_entry_ready());
        assert_eq!((entry.trigger_entity_index, entry.portal_entity_index, entry.result_code),
            (entry_handle.source_slot, portal_handle.source_slot, 0x1a));
        assert!(sim(game).source_arena().resolve(entry_handle).is_none());
        assert_eq!(sim(game).source_arena().handle(portal_handle.source_slot), Some(portal_handle));
        let inherited = game.backend().transition_spell_carry().unwrap();
        let outer = runtime.identity().guard();
        let session_guard = runtime.session().unwrap().identity().guard();
        let entered = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard).unwrap()
            .expect("actual source7 entry must open Ymbul through the resolver");
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert_eq!(runtime.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        assert_eq!(crate::native_world::tests::complete_ymbul_source31_for_test(runtime.session_mut().unwrap()), 0x0a);
        let won = runtime.session().unwrap();
        let GameCompletionStatus::Completed { completion } = won.backend().completion_status()
            else { panic!("Ymbul's actual exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = won.backend().transition_spell_carry().unwrap();
        let session_guard = won.identity().guard();
        let outer = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard)
            .unwrap().expect("the actual Ymbul completion must return to the retained parent");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_id);
        assert_eq!(results[0].statistics, statistics);
        assert!(!runtime.campaign_return_active(), "source7 has no first-return cutscene");
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(8481).unwrap();
        let cold_guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, cold_guard, 8481, &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 8481).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
    }

    #[test]
    fn actual_jaleen_area_secret_entry_and_pav_parent_return() {
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState,
            GameRuntime, RuntimeMode, RuntimeTransitionError, SecretTransitionKind};
        use crate::native_world::{Mc2DispatchEvent, player_lifecycle_tests::{
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        }};
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let source = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::ordinary(12).unwrap()).unwrap();
        let secret = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(32).unwrap()).unwrap();
        let origin = source.definition.runtime_flow().unwrap().bound_level_id().clone();
        let secret_id = secret.definition.runtime_flow().unwrap().bound_level_id().clone();
        let origin_index = resolver.flow().entries().iter().position(|row| row.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|row| row.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect, completed_level_id: None,
            selected_level_id: Some(origin.clone()), completed_levels, level_statistics: Vec::new(),
        };
        // Explicit arrival frontier and Possession inventory; switches, portal,
        // secret mission and return are all produced by the actual source.
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(12320).unwrap();
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "Jaleen parent must be installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 12320).unwrap();
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let game = runtime.session_mut().unwrap();
        let features = sim(game).mission().authored_features();
        for (index, kind, subtype, activation, stage) in [
            (722, 11, 0, 0, 58), (727, 11, 0, 58, 44),
            (755, 11, 31, 44, 45), (770, 14, 4, 44, 44),
        ] {
            let feature = &features[index];
            assert_eq!((feature.kind, feature.subtype, feature.activation_group, feature.stage_tag),
                (kind, subtype, activation, stage));
        }
        let groups = [58, 44].map(|group| features.iter()
            .filter(|row| row.kind != 0 && row.activation_group == group)
            .map(|row| row.index).collect::<Vec<_>>());
        assert_eq!(groups[0], [716, 727, 811, 812, 813, 814, 815, 816, 817, 818]);
        assert_eq!(groups[1], [755, 756, 767, 768, 769, 770, 771]);
        let player = sim(game).state.entity_index;
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 770));
        for (authored, group, expected) in [(722, 58, &groups[0]), (727, 44, &groups[1])] {
            let (slot, trigger_position, half_width, half_depth) = if authored == 722 {
                // Group0 is already an imported source entity at reset, not a
                // dynamically allocated authored-switch carrier.
                let candidates = sim(game).entities().iter().enumerate().filter(|(_, row)|
                    row.active && row.class == 11 && row.model == 0 && row.action == 0
                        && row.source_id == group && (row.position.x >> 8, row.position.y >> 8) == (140, 108)
                ).collect::<Vec<_>>();
                assert_eq!(candidates.len(), 1, "unique current imported area722: {candidates:?}");
                let (slot, row) = candidates[0];
                (slot as u16, row.position,
                    i16::from_le_bytes(row.record_bytes()[88..90].try_into().unwrap()),
                    i16::from_le_bytes(row.record_bytes()[90..92].try_into().unwrap()))
            } else {
                let row = sim(game).world_objects().authored_switch_producers().iter()
                    .find(|row| row.active && row.authored_index == authored && row.model == 0 && row.stage_tag == group)
                    .expect("actual dynamically produced area727");
                let extent = row.word_10.cast_unsigned().wrapping_shl(8).cast_signed();
                (row.source_entity_index, row.position, extent, extent)
            };
            let handle = sim(game).source_arena().handle(slot).unwrap();
            assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 770),
                "secret portal remains blocked before area{authored} is visited");
            let outside = {
                let terrain = sim(game).canonical_terrain();
                let mut position = crate::Position { x: 137 << 8, y: 171 << 8, z: 0 };
                let floor = terrain.ground_height(position);
                let ceiling = terrain.ceiling_height(position).expect("Jaleen cave ceiling");
                assert!(i32::from(ceiling) > i32::from(floor));
                position.z = ((i32::from(floor) + i32::from(ceiling)) / 2) as i16;
                assert!(i32::from(position.x.wrapping_sub(trigger_position.x) as i16).abs() >= i32::from(half_width)
                    || i32::from(position.y.wrapping_sub(trigger_position.y) as i16).abs() >= i32::from(half_depth));
                position
            };
            sim_mut(game).set_entity_position(player, outside).unwrap();
            for _ in 0..8 {
                step(game);
                assert!(sim(game).canonical_player_life_for_test() >= 0);
                assert!(sim(game).source_arena().resolve(handle).is_some());
                assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 770));
                assert!(!sim(game).secret_entry_ready());
            }
            let position = {
                let state = sim(game);
                let terrain = state.canonical_terrain();
                (-15_i16..=15).flat_map(|dy| (-15_i16..=15).map(move |dx| {
                    let mut position = crate::Position {
                        x: trigger_position.x.wrapping_add_signed(dx * 256),
                        y: trigger_position.y.wrapping_add_signed(dy * 256), z: 0,
                    };
                    position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                    (dx, dy, position)
                })).filter(|(_, _, position)| {
                    let dx = i32::from(position.x.wrapping_sub(trigger_position.x) as i16).abs();
                    let dy = i32::from(position.y.wrapping_sub(trigger_position.y) as i16).abs();
                    dx < i32::from(half_width) && dy < i32::from(half_depth)
                        && crate::resolve_legacy_movement(&mut crate::FlightState::default(), *position, *position,
                            state.profile(), terrain) == crate::MovementResolution::Accept(*position)
                }).min_by_key(|(dx, dy, _)| i32::from(*dx).pow(2) + i32::from(*dy).pow(2))
                    .map(|(_, _, position)| position).expect("area switch admits a cave-valid player pose")
            };
            sim_mut(game).set_entity_position(player, position).unwrap();
            let mut produced = false;
            for _ in 0..128 {
                step(game);
                if let Some(actual) = sim(game).dispatch_events().iter().find_map(|event| match event {
                    Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: actual_group, authored_indices, .. }
                        if *source_slot == handle.source_slot && *actual_group == group as u16 => Some(authored_indices),
                    _ => None,
                }) {
                    assert_eq!(actual.as_ref(), expected.as_slice());
                    produced = true;
                    break;
                }
            }
            assert!(produced, "source area{authored} must publish group{group}");
            assert!(sim(game).canonical_player_life_for_test() >= 0);
        }
        let portal = *sim(game).world_objects().authored_class14().iter()
            .find(|row| row.active && row.authored_index == 770 && row.model == 4).expect("real portal770");
        let trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 755 && row.model == 31).expect("real secret entry755");
        // The constructor, not the portal overlap or a test-set flag, owns
        // this request. These are genuine outer source frames after the
        // declared existing area controls above, not an earned playthrough.
        assert_eq!(sim(game).secret_announcement(), super::super::objective_speech::SecretAnnouncementState {
            active: true, collected_count: 0,
        });
        assert_eq!(game.backend().render_observation().objective_secret_announcement_record, Some(284));
        let observed = game.snapshot();
        let constructor_render = game.backend().render_observation();
        for _ in 0..2 {
            assert_eq!(game.snapshot(), observed);
            assert_eq!(game.backend().render_observation().objective_secret_announcement_record, Some(284));
        }
        let phase = sim(game).runtime().objective_presentation_phase;
        assert!((1..=8).contains(&phase), "real constructor restarts pending phase, got {phase}");
        let cursor = sim(game).effect_journal().cursor(0).next_sequence;
        for _ in phase..=8 { step(game); }
        let announcement = sim(game).effect_journal().records().iter().filter(|record| record.sequence >= cursor)
            .filter_map(|record| match &record.effect {
                crate::campaign::journal::CampaignEffect::ObjectivePresentation(actions) => Some(*actions),
                _ => None,
            }).collect::<Vec<_>>();
        assert_eq!(announcement.iter().filter_map(|action| action.speech).collect::<Vec<_>>(),
            [super::super::objective_speech::SpeechSegment { track: 26, segment: 0, start_ms: 0, length_ms: 4999 }]);
        assert!(announcement.iter().any(|action| action.palette_flash && action.sound_id == Some(41)));
        assert!(announcement.iter().any(|action| action.palette_flash && action.duck_audio && action.speech.is_some()));
        assert!(!announcement.iter().any(|action| action.sound_id == Some(61)));
        let spoken_snapshot = game.snapshot();
        let spoken_render = game.backend().render_observation();
        let speech_receipt = serde_json::json!({
            "schema": "mc-secret-announcement-source-receipt/v1",
            "producer": { "authored_index": 755, "model": 31, "source_slot": trigger.source_entity_index },
            "constructor": { "snapshot": observed, "render": constructor_render },
            "spoken": { "snapshot": spoken_snapshot, "render": spoken_render },
            "actions": announcement.iter().map(|action| serde_json::json!({
                "speech": action.speech, "sound_id": action.sound_id,
                "palette_flash": action.palette_flash, "duck_audio": action.duck_audio,
            })).collect::<Vec<_>>(),
            "controls": "existing declared Jaleen area poses and genuine source overlap; not an earned route or pose-qualified replay",
        });
        let portal_handle = sim(game).source_arena().handle(portal.source_entity_index).unwrap();
        let entry_handle = sim(game).source_arena().handle(trigger.source_entity_index).unwrap();
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), (70, 11));
        assert_eq!((trigger.position.x >> 8, trigger.position.y >> 8), (75, 233));
        assert_eq!(portal.control_flags & 1, 1);
        assert!(!sim(game).secret_entry_ready(), "an unvisited entry cannot transfer");
        let arrival = {
            let state = sim(game);
            let terrain = state.canonical_terrain();
            (-2_i16..=2).flat_map(|dy| (-2_i16..=2).map(move |dx| {
                let mut position = crate::Position { x: trigger.position.x.wrapping_add_signed(dx * 128),
                    y: trigger.position.y.wrapping_add_signed(dy * 128), z: 0 };
                position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                position
            })).find(|position| crate::resolve_legacy_movement(&mut crate::FlightState::default(),
                *position, *position, state.profile(), terrain) == crate::MovementResolution::Accept(*position))
                .expect("actual entry755 admits a cave-valid player position")
        };
        sim_mut(game).set_entity_position(player, arrival).unwrap();
        for _ in 0..700 {
            if sim(game).secret_entry_ready() { break; }
            step(game);
        }
        let entry = sim(game).level_exit_sequence();
        assert!(entry.complete && sim(game).secret_entry_ready());
        assert_eq!((entry.trigger_entity_index, entry.portal_entity_index, entry.result_code),
            (entry_handle.source_slot, portal_handle.source_slot, 0x1a));
        assert!(sim(game).source_arena().resolve(entry_handle).is_none());
        assert_eq!(sim(game).source_arena().handle(portal_handle.source_slot), Some(portal_handle));
        let inherited = game.backend().transition_spell_carry().unwrap();
        let outer = runtime.identity().guard();
        let session_guard = runtime.session().unwrap().identity().guard();
        let entered = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard).unwrap()
            .expect("actual source11 entry must open Pav through the resolver");
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert_eq!(runtime.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        let first_secret = resolver.save_replay(&runtime).unwrap();
        let mut live_cold = GameRuntime::<Mc2CampaignBackend>::title(12322).unwrap();
        let title = live_cold.identity();
        resolver.load_replay(&mut live_cold, title.guard(), 12322, &first_secret).unwrap();
        assert_eq!(resolver.save_replay(&live_cold).unwrap(), first_secret);
        assert_eq!(live_cold.session().unwrap().backend().render_observation().objective_secret_announcement_record, Some(284));
        assert_eq!(live_cold.session().unwrap().snapshot().value.state_hash, runtime.session().unwrap().snapshot().value.state_hash);
        let paused = live_cold.pause(live_cold.identity().guard()).unwrap();
        let nested = live_cold.session().unwrap().identity().guard();
        let cursor = live_cold.session().unwrap().backend().campaign.simulation().effect_journal().cursor(0).next_sequence;
        for _ in 0..10 { live_cold.paused_campaign_frame_timed(paused.guard(), nested, 0, false).unwrap(); }
        assert_eq!(live_cold.session().unwrap().identity().tick, 0, "paused source phases do not step gameplay");
        let speech = live_cold.session().unwrap().backend().campaign.simulation().effect_journal().records().iter()
            .filter(|record| record.sequence >= cursor).filter_map(|record| match &record.effect {
                crate::campaign::journal::CampaignEffect::ObjectivePresentation(actions) => actions.speech,
                _ => None,
            }).collect::<Vec<_>>();
        assert_eq!(speech, [super::super::objective_speech::SpeechSegment { track: 26, segment: 0, start_ms: 0, length_ms: 4999 }]);
        live_cold.resume(paused.guard()).unwrap();
        let session = live_cold.session_mut().unwrap();
        session.reset(session.identity().guard()).unwrap();
        assert_eq!(session.backend().campaign.simulation().secret_announcement(),
            super::super::objective_speech::SecretAnnouncementState { active: true, collected_count: 0 });
        let paused = live_cold.pause(live_cold.identity().guard()).unwrap();
        let tag = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let profile = std::env::temp_dir().join(format!("mc-secret-announcement-{}-{tag}", std::process::id()));
        live_cold.preferences_command(paused.guard(), crate::game_runtime::preferences::PreferencesCommand::Install {
            profile_dir: profile.to_string_lossy().into_owned(),
        }).unwrap();
        let mut preferences = live_cold.identity().player_preferences.preferences;
        preferences.speech_enabled = false;
        live_cold.preferences_command(paused.guard(), crate::game_runtime::preferences::PreferencesCommand::Apply { preferences }).unwrap();
        let nested = live_cold.session().unwrap().identity().guard();
        let cursor = live_cold.session().unwrap().backend().campaign.simulation().effect_journal().cursor(0).next_sequence;
        for _ in 0..3 { live_cold.paused_campaign_frame_timed(paused.guard(), nested, 0, false).unwrap(); }
        assert_eq!(live_cold.session().unwrap().identity().tick, 0);
        assert!(live_cold.session().unwrap().backend().campaign.simulation().effect_journal().records().iter()
            .filter(|record| record.sequence >= cursor).all(|record| match &record.effect {
                crate::campaign::journal::CampaignEffect::ObjectivePresentation(actions) => actions.speech.is_none(),
                _ => true,
            }));
        let observed = live_cold.session().unwrap().snapshot();
        assert!(observed.value.objective_textbox_ticks > 0);
        assert_eq!(observed.value.objective_secret_announcement_record, Some(284));
        assert_eq!(live_cold.session().unwrap().snapshot(), observed);
        std::fs::remove_dir_all(profile).unwrap();
        assert_eq!(crate::native_world::tests::complete_pav_source32_for_test(runtime.session_mut().unwrap()), 0x0a);
        let won = runtime.session().unwrap();
        let completed_snapshot = won.snapshot();
        assert_eq!(won.backend().secret_announcement_after_statistics().collected_count, 1);
        assert_eq!(won.backend().secret_announcement_after_statistics().collected_count, 1);
        assert_eq!(won.snapshot(), completed_snapshot, "statistics queries cannot consume the source byte");
        let GameCompletionStatus::Completed { completion } = won.backend().completion_status()
            else { panic!("Pav's actual exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = won.backend().transition_spell_carry().unwrap();
        let session_guard = won.identity().guard();
        let outer = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard)
            .unwrap().expect("actual Pav completion must return to the retained parent");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_id);
        assert_eq!(results[0].statistics, statistics);
        assert!(!runtime.campaign_return_active(), "source11 has no first-return cutscene");
        let bytes = resolver.save_replay(&runtime).unwrap();
        let source_map: Mc2CampaignMapSave = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(source_map.source_secret_announcement_count, 1, "actual Pav0a collects once");
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(12321).unwrap();
        let cold_guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, cold_guard, 12321, &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 12321).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().secret_announcement(),
            super::super::objective_speech::SecretAnnouncementState::default(), "outer menu clears flag and new LevelInit zeros3E4");
        assert_eq!(cold.session().unwrap().backend().render_observation().objective_secret_announcement_record, None);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        write_controlled_campaign_save("MC_SECRET_ANNOUNCEMENT_RECEIPT", &serde_json::to_vec_pretty(&speech_receipt).unwrap());
        write_controlled_campaign_save("MC_SECRET_ANNOUNCEMENT_LIVE_SAVE_OUTPUT", &first_secret);
    }

    #[test]
    fn actual_gleph_house_secret_entry_and_beleem_parent_return() {
        use crate::combat::area::{AreaDamage, Shape};
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState,
            GameRuntime, RuntimeMode, RuntimeTransitionError, SecretTransitionKind};
        use crate::native_world::{Mc2DispatchEvent, area_damage, player_lifecycle_tests::{
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        }};
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let source = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::ordinary(18).unwrap()).unwrap();
        let secret = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(33).unwrap()).unwrap();
        let origin = source.definition.runtime_flow().unwrap().bound_level_id().clone();
        let secret_id = secret.definition.runtime_flow().unwrap().bound_level_id().clone();
        let origin_index = resolver.flow().entries().iter().position(|row| row.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|row| row.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect, completed_level_id: None,
            selected_level_id: Some(origin.clone()), completed_levels, level_statistics: Vec::new(),
        };
        // Declared arrival frontier and family1 inventory. The objective helper
        // declares its prior Castle/bank and selected arrived contacts; source
        // objectives, House stages, portal and return remain live.
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(2218).unwrap();
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "Gleph parent must be installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 2218).unwrap();
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let game = runtime.session_mut().unwrap();
        let features = sim(game).mission().authored_features();
        assert_eq!((features[371].kind, features[371].subtype, features[371].activation_group, features[371].stage_tag),
            (11, 4, 0, 20));
        assert_eq!((features[372].kind, features[372].subtype, features[372].activation_group,
            features[372].parameter_1, features[372].parameter_2), (10, 45, 20, 27, 21));
        assert_eq!((features[420].kind, features[420].subtype, features[420].activation_group), (14, 4, 21));
        assert_eq!((features[421].kind, features[421].subtype, features[421].activation_group), (11, 31, 21));
        let group21 = features.iter().filter(|row| row.kind != 0 && row.activation_group == 21)
            .map(|row| row.index).collect::<Vec<_>>();
        assert_eq!(group21, [373, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415, 416, 417, 418, 419, 420, 421]);
        crate::native_world::creatures::creature_16::tests::complete_gleph_objectives_for_test(game);
        let player = sim(game).state.entity_index;
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let initial_house = *sim(game).ordinary().houses().iter().find(|row|
            row.active && row.building_index == 27 && row.xtype == 21)
            .expect("real group20 House372 begins at BUILD27 with xtype21");
        let house_handle = sim(game).source_arena().handle(initial_house.entity_index).unwrap();
        assert!(initial_house.life >= 0);
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 420),
            "the living source House has not published the secret portal");
        let mut struck = BTreeSet::new();
        let mut stages = Vec::new();
        let mut produced = false;
        for _ in 0..512 {
            if let Some(house) = sim(game).ordinary().houses().iter()
                .find(|row| row.active && row.xtype == 21 && row.action == 52 && row.life >= 0).copied()
            {
                let handle = sim(game).source_arena().handle(house.entity_index).unwrap();
                if struck.insert((handle.source_slot, handle.generation)) {
                    stages.push(house.building_index);
                }
                // Each source House must consume the prior packet before the
                // next selected contact; BUILD27 starts with 138,000 life.
                if house.pending_attacker == 0 && house.pending_damage == 0 {
                    let request = AreaDamage { position: house.position,
                        shape: Shape { half_width: 1, half_depth: 1,
                            vertical_offset: house.collision_vertical_offset, half_height: 1 },
                        owner: player, payload: u16::MAX, selector: (10, 45), mode: 0 };
                    let live = &mut sim_mut(game).session.state.live;
                    let hits = area_damage::apply(&mut live.arena,
                        Some(area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)),
                        Some((player, live.core.state.position)), request).unwrap();
                    assert!(hits > 0, "source area admission must accept House372 generation {handle:?}");
                    let admitted = sim(game).ordinary().houses().iter()
                        .find(|row| row.active && row.entity_index == handle.source_slot)
                        .expect("current House still owns its accepted mailbox");
                    assert!(admitted.pending_damage > 0 && admitted.pending_attacker == player as i16,
                        "actual House372 must receive the admitted player packet: {admitted:?}");
                }
            }
            step(game);
            if let Some((slot, actual)) = sim(game).dispatch_events().iter().find_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 21, authored_indices, .. } =>
                    Some((*source_slot, authored_indices)),
                _ => None,
            }) {
                assert!(sim(game).ordinary().houses().iter().any(|row| row.entity_index == slot
                    && row.building_index == 49 && row.xtype == 21),
                    "the actual final House stage publishes group21");
                assert_eq!(actual.as_ref(), group21.as_slice());
                produced = true;
                break;
            }
        }
        assert_eq!(stages, [27, 41, 49], "actual House372 source stages receive selected contacts");
        assert!(produced, "the real House final destruction must publish group21");
        assert!(sim(game).source_arena().resolve(house_handle).is_none(), "original House generation reclaims");
        let portal = *sim(game).world_objects().authored_class14().iter()
            .find(|row| row.active && row.authored_index == 420 && row.model == 4).expect("real portal420");
        let trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 421 && row.model == 31).expect("real secret entry421");
        let portal_handle = sim(game).source_arena().handle(portal.source_entity_index).unwrap();
        let entry_handle = sim(game).source_arena().handle(trigger.source_entity_index).unwrap();
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), (10, 248));
        assert_eq!((trigger.position.x >> 8, trigger.position.y >> 8), (139, 248));
        assert_eq!(portal.control_flags & 1, 1);
        assert!(!sim(game).secret_entry_ready());
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let arrival = {
            let state = sim(game);
            let terrain = state.canonical_terrain();
            (-2_i16..=2).flat_map(|dy| (-2_i16..=2).map(move |dx| {
                let mut position = crate::Position { x: trigger.position.x.wrapping_add_signed(dx * 128),
                    y: trigger.position.y.wrapping_add_signed(dy * 128), z: 0 };
                position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                position
            })).find(|position| crate::resolve_legacy_movement(&mut crate::FlightState::default(),
                *position, *position, state.profile(), terrain) == crate::MovementResolution::Accept(*position))
                .expect("actual entry421 admits a cave-valid player position")
        };
        sim_mut(game).set_entity_position(player, arrival).unwrap();
        for _ in 0..700 {
            if sim(game).secret_entry_ready() { break; }
            step(game);
        }
        let entry = sim(game).level_exit_sequence();
        assert!(entry.complete && sim(game).secret_entry_ready());
        assert_eq!((entry.trigger_entity_index, entry.portal_entity_index, entry.result_code),
            (entry_handle.source_slot, portal_handle.source_slot, 0x1a));
        assert!(sim(game).source_arena().resolve(entry_handle).is_none());
        assert_eq!(sim(game).source_arena().handle(portal_handle.source_slot), Some(portal_handle));
        let inherited = game.backend().transition_spell_carry().unwrap();
        let outer = runtime.identity().guard();
        let session_guard = runtime.session().unwrap().identity().guard();
        let entered = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard).unwrap()
            .expect("actual source17 entry must open Beleem through the resolver");
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert_eq!(runtime.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        assert_eq!(crate::native_world::terrain_strip::tests::complete_beleem_earned_mana_and_exit(runtime.session_mut().unwrap()), 0x0a);
        let won = runtime.session().unwrap();
        let GameCompletionStatus::Completed { completion } = won.backend().completion_status()
            else { panic!("Beleem's actual exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = won.backend().transition_spell_carry().unwrap();
        let session_guard = won.identity().guard();
        let outer = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard)
            .unwrap().expect("actual Beleem completion must return to the retained parent");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_id);
        assert_eq!(results[0].statistics, statistics);
        assert!(!runtime.campaign_return_active(), "source17 has no first-return cutscene");
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(2219).unwrap();
        let cold_guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, cold_guard, 2219, &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 2219).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
    }

    #[test]
    fn actual_ammyridia_house_secret_entry_and_ommosyth_parent_return() {
        use crate::combat::area::{AreaDamage, Shape};
        use crate::game_runtime::{CampaignMenuCommand, CampaignMenuPhase, CampaignSaveState,
            GameRuntime, RuntimeMode, RuntimeTransitionError, SecretTransitionKind};
        use crate::native_world::{Mc2DispatchEvent, area_damage, player_lifecycle_tests::{
            rival_test_sim as sim, rival_test_sim_mut as sim_mut, rival_test_step as step,
        }};
        use crate::world::portals::OrdinaryExitRoute;

        let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
            Some("MC_SECRET_RETURN_RESOURCES"),
        );
        assert_eq!(resources.len(), 30);
        let resolver = Mc2RuntimePackageResolver::load(resources.iter().map(|row|
            Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]),
        )).unwrap();
        let source = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::ordinary(20).unwrap()).unwrap();
        let secret = resolver.by_level.values().find(|package|
            package.selection == CampaignSelection::secret_destination(34).unwrap()).unwrap();
        let origin = source.definition.runtime_flow().unwrap().bound_level_id().clone();
        let secret_id = secret.definition.runtime_flow().unwrap().bound_level_id().clone();
        let origin_index = resolver.flow().entries().iter().position(|row| row.level_id() == &origin).unwrap();
        let completed_levels = resolver.flow().entries().iter().take(origin_index)
            .map(|row| row.level_id().clone()).collect::<Vec<_>>();
        let parent = CampaignSaveState {
            definition: resolver.package(resolver.flow().entry_level_id()).unwrap().definition.as_ref().clone(),
            phase: CampaignMenuPhase::MissionSelect, completed_level_id: None,
            selected_level_id: Some(origin.clone()), completed_levels, level_statistics: Vec::new(),
        };
        // Declared arrival frontier, Possession inventory and selected arrived
        // contacts. Objectives, House stages, portal and return remain source-owned.
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(2220).unwrap();
        let map = runtime.restore_campaign_resolved(runtime.identity().guard(), parent.clone(), Default::default(), false,
            |definition, selected| {
                resolver.exact_package_for_definition(definition)?;
                resolver.package(selected).map(|package| Arc::clone(&package.definition))
                    .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                        message: "Ammyridia parent must be installed".to_owned(),
                    })
            }).unwrap();
        let loading = resolver.campaign_menu_command(&mut runtime, map.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut runtime, loading.guard(), 2220).unwrap();
        runtime.session_mut().unwrap().backend_mut().campaign.simulation_mut()
            .apply_carried_spell_families(&[1], Some(1)).unwrap();
        let game = runtime.session_mut().unwrap();
        let features = sim(game).mission().authored_features();
        assert_eq!((features[23].kind, features[23].subtype, features[23].activation_group,
            features[23].stage_tag, features[23].parameter_1), (11, 32, 0, 7, 1));
        assert_eq!((features[24].kind, features[24].subtype, features[24].activation_group,
            features[24].parameter_1, features[24].parameter_2), (10, 45, 7, 43, 8));
        assert_eq!((features[25].kind, features[25].subtype, features[25].activation_group), (11, 31, 8));
        assert_eq!((features[26].kind, features[26].subtype, features[26].activation_group), (14, 4, 8));
        let group8 = features.iter().filter(|row| row.kind != 0 && row.activation_group == 8)
            .map(|row| row.index).collect::<Vec<_>>();
        assert_eq!(group8, [25, 26, 30]);
        let (_, _, house_handle) = crate::native_world::creatures::creature_27::tests::complete_ammyridia_objectives_for_test(game);
        let player = sim(game).state.entity_index;
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        assert!(!sim(game).level_exit_sequence().active && !sim(game).level_exit_sequence().complete,
            "the live player must not already have taken the ordinary exit");
        let initial_house = sim(game).ordinary().houses().iter().find(|row|
            row.active && row.entity_index == house_handle.source_slot && row.building_index == 43 && row.xtype == 8)
            .expect("real group7 House24 starts at BUILD43 with xtype8");
        assert!(initial_house.life >= 0);
        assert_eq!(sim(game).source_arena().handle(initial_house.entity_index), Some(house_handle));
        assert!(sim(game).world_objects().authored_class14().iter().all(|row| row.authored_index != 26),
            "the living source House has not published the secret portal");
        let mut struck = BTreeSet::new();
        let mut stages = Vec::new();
        let mut produced = false;
        for _ in 0..512 {
            if let Some(house) = sim(game).ordinary().houses().iter()
                .find(|row| row.active && row.xtype == 8 && row.action == 52 && row.life >= 0).copied()
            {
                let handle = sim(game).source_arena().handle(house.entity_index).unwrap();
                if struck.insert((handle.source_slot, handle.generation)) {
                    stages.push(house.building_index);
                }
                // Submit another selected contact only after source consumed
                // the previous packet. BUILD43 begins with 230,000 life.
                if house.pending_attacker == 0 && house.pending_damage == 0 {
                    let request = AreaDamage { position: house.position,
                        shape: Shape { half_width: 1, half_depth: 1,
                            vertical_offset: house.collision_vertical_offset, half_height: 1 },
                        owner: player, payload: u16::MAX, selector: (10, 45), mode: 0 };
                    let live = &mut sim_mut(game).session.state.live;
                    let hits = area_damage::apply(&mut live.arena,
                        Some(area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)),
                        Some((player, live.core.state.position)), request).unwrap();
                    assert!(hits > 0, "source area admission must accept House24 generation {handle:?}");
                    let admitted = sim(game).ordinary().houses().iter()
                        .find(|row| row.active && row.entity_index == handle.source_slot)
                        .expect("current House still owns its accepted mailbox");
                    assert!(admitted.pending_damage > 0 && admitted.pending_attacker == player as i16,
                        "actual House24 must receive the admitted player packet: {admitted:?}");
                }
            }
            step(game);
            if let Some((slot, actual)) = sim(game).dispatch_events().iter().find_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 8, authored_indices, .. } =>
                    Some((*source_slot, authored_indices)),
                _ => None,
            }) {
                assert!(sim(game).ordinary().houses().iter().any(|row| row.entity_index == slot
                    && row.building_index == 45 && row.xtype == 8),
                    "actual final House stage publishes group8");
                assert_eq!(actual.as_ref(), group8.as_slice());
                produced = true;
                break;
            }
        }
        assert_eq!(stages, [43, 44, 45], "actual House24 source stages receive selected contacts");
        assert!(produced, "real House final destruction must publish group8");
        assert!(sim(game).source_arena().resolve(house_handle).is_none(), "original House generation reclaims");
        let portal = *sim(game).world_objects().authored_class14().iter()
            .find(|row| row.active && row.authored_index == 26 && row.model == 4).expect("real portal26");
        let trigger = *sim(game).world_objects().authored_switch_producers().iter()
            .find(|row| row.active && row.authored_index == 25 && row.model == 31).expect("real secret entry25");
        let portal_handle = sim(game).source_arena().handle(portal.source_entity_index).unwrap();
        let entry_handle = sim(game).source_arena().handle(trigger.source_entity_index).unwrap();
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), (134, 75));
        assert_eq!((trigger.position.x >> 8, trigger.position.y >> 8), (136, 124));
        assert_eq!(portal.control_flags & 1, 1);
        assert!(!sim(game).secret_entry_ready());
        assert!(sim(game).canonical_player_life_for_test() >= 0);
        let arrival = {
            let state = sim(game);
            let terrain = state.canonical_terrain();
            (-2_i16..=2).flat_map(|dy| (-2_i16..=2).map(move |dx| {
                let mut position = crate::Position { x: trigger.position.x.wrapping_add_signed(dx * 128),
                    y: trigger.position.y.wrapping_add_signed(dy * 128), z: 0 };
                position.z = terrain.ground_height(position).wrapping_add(state.profile().ground_clearance);
                position
            })).find(|position| crate::resolve_legacy_movement(&mut crate::FlightState::default(),
                *position, *position, state.profile(), terrain) == crate::MovementResolution::Accept(*position))
                .expect("actual entry25 admits a terrain-valid player position")
        };
        sim_mut(game).set_entity_position(player, arrival).unwrap();
        for _ in 0..700 {
            if sim(game).secret_entry_ready() { break; }
            step(game);
        }
        let entry = sim(game).level_exit_sequence();
        assert!(entry.complete && sim(game).secret_entry_ready());
        assert_eq!((entry.trigger_entity_index, entry.portal_entity_index, entry.result_code),
            (entry_handle.source_slot, portal_handle.source_slot, 0x1a));
        assert!(sim(game).source_arena().resolve(entry_handle).is_none());
        assert_eq!(sim(game).source_arena().handle(portal_handle.source_slot), Some(portal_handle));
        let inherited = game.backend().transition_spell_carry().unwrap();
        let outer = runtime.identity().guard();
        let session_guard = runtime.session().unwrap().identity().guard();
        let entered = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard).unwrap()
            .expect("actual source19 entry must open Ommosyth through the resolver");
        assert!(entered.verify());
        assert_eq!(entered.kind, SecretTransitionKind::Entry);
        assert_eq!(runtime.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &secret_id);
        assert_eq!(runtime.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), inherited);
        assert_eq!(runtime.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
        assert_eq!(crate::native_world::tests::complete_ommosyth_source34_for_test(runtime.session_mut().unwrap()), 0x0a);
        let won = runtime.session().unwrap();
        let GameCompletionStatus::Completed { completion } = won.backend().completion_status()
            else { panic!("Ommosyth's actual exit must publish completion") };
        let statistics = completion.statistics.unwrap();
        let carry = won.backend().transition_spell_carry().unwrap();
        let session_guard = won.identity().guard();
        let outer = runtime.identity().guard();
        let returned = resolver.advance_secret_if_ready(&mut runtime, outer, session_guard)
            .unwrap().expect("actual Ommosyth completion must return to the retained parent");
        assert!(returned.verify());
        assert_eq!(returned.kind, SecretTransitionKind::CompletedReturn);
        assert_eq!(returned.origin_level_id, origin);
        assert_eq!(returned.after.mode, RuntimeMode::Campaign);
        assert!(runtime.session().is_none());
        let mut expected_parent = parent;
        expected_parent.completed_levels.push(origin.clone());
        assert_eq!(runtime.campaign_save_state().unwrap(), expected_parent);
        assert_eq!(runtime.secret_flow_state().completed_secret_levels(), std::slice::from_ref(&secret_id));
        let results = runtime.secret_flow_state().completed_secret_statistics();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].level_id, secret_id);
        assert_eq!(results[0].statistics, statistics);
        assert!(!runtime.campaign_return_active(), "source19 has no first-return cutscene");
        let bytes = resolver.save_replay(&runtime).unwrap();
        let mut cold = GameRuntime::<Mc2CampaignBackend>::title(2221).unwrap();
        let cold_guard = cold.identity().guard();
        let restored = resolver.load_replay(&mut cold, cold_guard, 2221, &bytes).unwrap();
        assert_eq!(resolver.save_replay(&cold).unwrap(), bytes);
        let loading = resolver.campaign_menu_command(&mut cold, restored.guard(), CampaignMenuCommand::StartMission).unwrap();
        resolver.open_pending(&mut cold, loading.guard(), 2221).unwrap();
        assert_eq!(cold.session().unwrap().definition().runtime_flow().unwrap().bound_level_id(), &origin);
        assert_eq!(cold.session().unwrap().backend().initial_semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().semantic_spell_carry().unwrap(), carry);
        assert_eq!(cold.session().unwrap().backend().campaign.simulation().level_exit_sequence().ordinary_exit_route,
            OrdinaryExitRoute::CampaignMap);
    }

    #[test]
    fn configured_source_four_secret_portal_produces_real_entry_result() {
        use crate::campaign::{
            mc2_level_definition::Mc2LevelDefinition,
            schedule::{ScheduleReceipt, SourcePass},
            source_arena::SourceEntityHandle,
        };
        use crate::native_world::{Mc2Simulation, source_target};
        use crate::world::portals::{LevelExitSequence, SECRET_EXIT_PLAYER_ACTION};
        type Game = GameSession<Mc2CampaignBackend>;
        fn sim(game: &Game) -> &Mc2Simulation {
            game.backend().campaign.simulation()
        }
        fn sim_mut(game: &mut Game) -> &mut Mc2Simulation {
            game.backend_mut().campaign.simulation_mut()
        }
        fn step(game: &mut Game, command: GameCommand) {
            game.advance(game.identity().guard(), command).unwrap();
            assert!(
                sim(game)
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                sim(game).dispatch_events()
            );
        }
        fn fixed_cross_command(turn: usize) -> GameCommand {
            // Four source16 acceleration pulses establish64; then coast.
            // Input never follows NPCs, position errors or changing headings.
            GameCommand {
                longitudinal: if turn < 4 {
                    LongitudinalControl::Accelerate
                } else {
                    LongitudinalControl::Coast
                },
                ..Default::default()
            }
        }
        fn overlap(game: &Game, position: crate::Position, width: i16, depth: i16) -> bool {
            let player = &sim(game).entities()[usize::from(sim(game).state.entity_index)];
            let extent = |offset| {
                i16::from_le_bytes(
                    player.record_bytes()[offset..offset + 2]
                        .try_into()
                        .unwrap(),
                )
            };
            crate::combat::collision::source_entities_overlap_xy(
                position,
                width,
                depth,
                sim(game).state.position,
                extent(88),
                extent(90),
            )
        }
        fn park_outside(game: &mut Game, position: crate::Position, width: i16, depth: i16) {
            let player = sim(game).state.entity_index;
            let mut outside = position;
            outside.x = outside
                .x
                .wrapping_sub(u16::try_from(width).unwrap())
                .wrapping_sub(512);
            outside.z = sim(game)
                .canonical_terrain()
                .ground_height(outside)
                .checked_add(sim(game).profile().ground_clearance)
                .unwrap();
            assert_eq!(
                crate::resolve_legacy_movement(
                    &mut crate::FlightState::default(),
                    outside,
                    outside,
                    sim(game).profile(),
                    sim(game).canonical_terrain()
                ),
                crate::MovementResolution::Accept(outside)
            );
            sim_mut(game)
                .set_entity_position(player, outside)
                .unwrap();
            sim_mut(game).set_level2_player_aim_for_test(512, 0);
            step(
                game,
                GameCommand {
                    full_stop: true,
                    ..Default::default()
                },
            );
            assert!(!overlap(game, position, width, depth));
            assert_eq!(
                (sim(game).state.actual_speed, sim(game).state.target_speed),
                (0, 0)
            );
        }
        let package = std::env::var_os("MC_SOURCE4_CAMPAIGN_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5")
            },
            PathBuf::from,
        );
        let selection = CampaignSelection::ordinary(5).unwrap();
        assert_eq!(selection.internal_level, 4);
        assert_eq!(
            crate::campaign::mc2_secret_flow::association_for_origin(selection)
                .unwrap()
                .destination_level_index(),
            30
        );
        let original = CampaignSession::open(&package, selection).unwrap();
        let mut bytes = std::fs::read(package.join("authored-level.bin")).unwrap();
        let original_features = crate::mission_content::authored_feature::parse_authored_features(&bytes).unwrap();
        assert_eq!(
            (
                original_features[75].kind,
                original_features[75].subtype,
                original_features[75].activation_group
            ),
            (14, 4, 6)
        );
        assert_eq!(
            (
                original_features[76].kind,
                original_features[76].subtype,
                original_features[76].activation_group
            ),
            (11, 31, 6)
        );
        assert_eq!(
            (
                original_features[136].kind,
                original_features[136].subtype,
                original_features[136].stage_tag
            ),
            (11, 0, 4)
        );
        assert_ne!(
            (original_features[75].tile_x, original_features[75].tile_y),
            (original_features[76].tile_x, original_features[76].tile_y)
        );
        assert_eq!(
            (original_features[132].kind, original_features[132].subtype),
            (11, 12)
        );
        let mut features = original_features.clone();
        // Declared configured source variant ONLY: preserve all1200 rows,
        // source selectors/positions/objectives; reparent the real pair6→4.
        for index in [75_usize, 76] {
            features[index].activation_group = 4;
            let offset = crate::mission_content::authored_feature::AUTHORED_FEATURE_OFFSET + index * 20 + 8;
            bytes[offset..offset + 2].copy_from_slice(&4_u16.to_le_bytes());
        }
        assert_eq!(
            crate::mission_content::authored_feature::parse_authored_features(&bytes).unwrap(),
            features
        );
        let translated = Mc2LevelDefinition::catalog_binding(&bytes, selection).unwrap();
        let original_level = original.simulation().semantic_level_definition().unwrap();
        let original_bindings = original
            .simulation()
            .configured_source_bindings_for_test(original_level.clone());
        let portal_id = original_bindings
            .authored_scenery_entities
            .get(&75)
            .unwrap()
            .clone();
        let trigger_id = original_bindings
            .authored_switch_entities
            .get(&76)
            .unwrap()
            .clone();
        assert_eq!(
            translated.semantic.entity(&portal_id).unwrap().kind(),
            LevelEntityKind::Scenery(SceneryKind::SecretPortal)
        );
        assert_eq!(
            translated.semantic.entity(&trigger_id).unwrap().kind(),
            LevelEntityKind::Switch(SwitchKind::SecretEntryTrigger)
        );
        let entities = original_level
            .entities()
            .iter()
            .map(|entity| {
                if entity.id() == &portal_id || entity.id() == &trigger_id {
                    translated.semantic.entity(entity.id()).unwrap().clone()
                } else {
                    entity.clone()
                }
            })
            .collect();
        let level = build_level_definition(
            entities,
            original_level.objectives().to_vec(),
            original_level.activation_groups().collect(),
        )
        .unwrap();
        let bindings = original
            .simulation()
            .configured_source_bindings_for_test(level);
        let input = Mc2CampaignInputs::new(&package)
            .with_configured_source_for_test(features.clone(), bindings.clone())
            .unwrap();
        let definition = Arc::new(
            load_configured_mc2_campaign_for_test(&input, &default_catalog().unwrap()).unwrap(),
        );
        for invalid in [
            {
                let mut changed = features.clone();
                changed[136].word_10 ^= 1;
                Mc2CampaignInputs::new(&package)
                    .with_configured_source_for_test(changed, bindings.clone())
                    .unwrap()
            },
            {
                let mut changed = features.clone();
                changed[76].subtype = 12;
                Mc2CampaignInputs::new(&package)
                    .with_configured_source_for_test(changed, bindings.clone())
                    .unwrap()
            },
            {
                let mut changed = bindings.clone();
                changed.authored_scenery.insert(75, SceneryKind::ExitPortal);
                Mc2CampaignInputs::new(&package)
                    .with_configured_source_for_test(features.clone(), changed)
                    .unwrap()
            },
        ] {
            assert!(
                GameSession::open(&Mc2CampaignAdapter, Arc::clone(&definition), 2646, invalid).is_err()
            );
        }
        let mut game = GameSession::open(&Mc2CampaignAdapter, definition, 2646, input).unwrap();
        let initial_identity = game.identity();
        assert_eq!(sim(&game).mission().authored_features(), features);
        assert_eq!(
            sim(&game).semantic_level_definition().unwrap().objectives(),
            original_level.objectives()
        );
        assert_eq!(sim(&game).entities(), original.simulation().entities());
        assert_eq!(
            sim(&game).level_exit_sequence(),
            LevelExitSequence::default()
        );
        let producer = sim(&game)
            .session
            .state
            .live
            .imported_switch_roots
            .iter()
            .find(|row| row.authored_index == 136)
            .copied()
            .unwrap();
        let producer_handle = sim(&game)
            .source_arena()
            .handle(producer.source_slot)
            .unwrap();
        assert_eq!((producer.model, producer.target_group), (0, 4));
        let producer_extent = producer.word_10.checked_mul(256).unwrap();
        park_outside(
            &mut game,
            producer.position,
            producer_extent,
            producer_extent,
        );
        for _ in 0..16 {
            step(
                &mut game,
                GameCommand {
                    full_stop: true,
                    ..Default::default()
                },
            );
            assert!(!overlap(
                &game,
                producer.position,
                producer_extent,
                producer_extent
            ));
            assert!(
                sim(&game)
                    .world_objects()
                    .authored_class14()
                    .iter()
                    .all(|row| row.authored_index != 75)
            );
            assert!(!sim(&game).level_exit_sequence().active);
        }
        let expected_group = features
            .iter()
            .filter(|row| row.kind != 0 && row.activation_group == 4)
            .map(|row| row.index)
            .collect::<Vec<_>>();
        let mut produced = false;
        for turn in 0..48 {
            step(&mut game, fixed_cross_command(turn));
            if let Some(actual) = sim(&game)
                .dispatch_events()
                .iter()
                .find_map(|event| match event {
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot,
                        group: 4,
                        authored_indices,
                        ..
                    } if *source_slot == producer.source_slot => Some(authored_indices),
                    _ => None,
                })
            {
                assert_eq!(actual.as_ref(), expected_group.as_slice());
                assert!(overlap(
                    &game,
                    producer.position,
                    producer_extent,
                    producer_extent
                ));
                assert_eq!(
                    sim(&game).source_arena().handle(producer.source_slot),
                    Some(producer_handle)
                );
                assert!(sim(&game).cf10_production_schedule_receipts().iter().any(|receipt|matches!(receipt,ScheduleReceipt::CallbackCompleted{slot,pass:SourcePass::UpdateEntities,selector,..}if *slot==producer.source_slot&&selector.observed_phase().unwrap()&7==0)));
                produced = true;
                break;
            }
        }
        assert!(
            produced,
            "real136publicfixedcross must construct fullgroup4; player={:?} dispatch={:?}",
            sim(&game).state,
            sim(&game).dispatch_events()
        );
        let portal = *sim(&game)
            .world_objects()
            .authored_class14()
            .iter()
            .find(|row| row.authored_index == 75)
            .unwrap();
        let trigger = *sim(&game)
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|row| row.authored_index == 76)
            .unwrap();
        assert_eq!((portal.model, portal.action, portal.particle), (4, 9, 339));
        assert_eq!(
            (trigger.model, trigger.action, trigger.word_10),
            (31, 31, 4)
        );
        assert_eq!((portal.position.x >> 8, portal.position.y >> 8), (186, 213));
        assert_eq!(
            (trigger.position.x >> 8, trigger.position.y >> 8),
            (161, 222)
        );
        assert_eq!(
            sim(&game).scenery_kind_for_source_slot(portal.source_entity_index),
            Some(SceneryKind::SecretPortal)
        );
        assert_eq!(
            sim(&game).switch_kind_for_source_slot(trigger.source_entity_index),
            Some(SwitchKind::SecretEntryTrigger)
        );
        let portal_handle = sim(&game)
            .source_arena()
            .handle(portal.source_entity_index)
            .unwrap();
        let trigger_handle = sim(&game)
            .source_arena()
            .handle(trigger.source_entity_index)
            .unwrap();
        assert_ne!(portal_handle, trigger_handle);
        assert_eq!(portal.control_flags & 1, 1);
        assert!(
            !sim(&game)
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == portal.source_entity_index)
        );
        let width = trigger.word_10.checked_mul(256).unwrap();
        park_outside(&mut game, trigger.position, width, width);
        let mut seen_phases = std::collections::BTreeSet::new();
        for _ in 0..16 {
            step(
                &mut game,
                GameCommand {
                    full_stop: true,
                    ..Default::default()
                },
            );
            assert!(!overlap(&game, trigger.position, width, width));
            assert!(!sim(&game).level_exit_sequence().active);
            assert_eq!(
                sim(&game)
                    .source_arena()
                    .handle(trigger.source_entity_index),
                Some(trigger_handle)
            );
            for receipt in sim(&game).cf10_production_schedule_receipts().iter() {
                if let ScheduleReceipt::CallbackCompleted {
                    slot,
                    pass: SourcePass::UpdateEntities,
                    selector,
                    ..
                } = receipt
                {
                    if *slot == trigger.source_entity_index {
                        seen_phases.insert(selector.observed_phase().unwrap() & 7);
                    }
                }
            }
        }
        assert_eq!(
            seen_phases.into_iter().collect::<Vec<_>>(),
            (0..8).collect::<Vec<_>>()
        );
        let player = sim(&game).state.entity_index;
        let player_handle = sim(&game).source_arena().handle(player).unwrap();
        assert_eq!(
            (
                sim(&game).entities()[usize::from(player)].class,
                sim(&game).entities()[usize::from(player)].model
            ),
            (3, 0)
        );
        // The journal has a bounded retained window. Capture each public turn
        // by sequence while it is still available; indices can shift when
        // unrelated actor effects retire the window's oldest entries.
        let mut next_effect = sim(&game).effect_journal().cursor(0).next_sequence;
        let mut recorded_effects = Vec::new();
        let capture_effects = |game: &Game, next: &mut u64, records: &mut Vec<crate::campaign::journal::EffectRecord>| {
            let journal = sim(game).effect_journal();
            let available = journal.records();
            if let Some(first) = available.first() {
                assert!(first.sequence <= *next, "source effect window expired between public turns");
            }
            records.extend(available.iter().filter(|record| record.sequence >= *next).cloned());
            *next = journal.cursor(0).next_sequence;
        };
        let mut started = false;
        for turn in 0..48 {
            step(&mut game, fixed_cross_command(turn));
            capture_effects(&game, &mut next_effect, &mut recorded_effects);
            if sim(&game).level_exit_sequence().active {
                assert!(overlap(&game, trigger.position, width, width));
                assert!(sim(&game).cf10_production_schedule_receipts().iter().any(|receipt|matches!(receipt,ScheduleReceipt::CallbackCompleted{slot,pass:SourcePass::UpdateEntities,selector,..}if *slot==trigger.source_entity_index&&selector.observed_dynamic_handle()==Some(trigger_handle)&&selector.observed_phase().unwrap()&7==0)));
                started = true;
                break;
            }
        }
        assert!(
            started,
            "real76publicfixedcross must startsecret sequence; player={:?} dispatch={:?}",
            sim(&game).state,
            sim(&game).dispatch_events()
        );
        let exit = sim(&game).level_exit_sequence();
        assert_eq!(
            (exit.trigger_entity_index, exit.portal_entity_index),
            (trigger.source_entity_index, portal.source_entity_index)
        );
        let same_pass=sim(&game).cf10_production_schedule_receipts().iter().filter(|receipt|matches!(receipt,ScheduleReceipt::CallbackCompleted{slot,pass:SourcePass::UpdateEntities,selector,..}if *slot==player&&selector.registry_key().selector==crate::campaign::spec::BehaviorSelector::ClassAction{class:3,action:11})).count();
        assert_eq!(same_pass, usize::from(player > trigger.source_entity_index));
        assert_eq!(exit.phase, same_pass as u8);
        assert_eq!(
            sim(&game).entities()[usize::from(player)].action,
            SECRET_EXIT_PLAYER_ACTION
        );
        let hidden = sim(&game)
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|row| row.authored_index == 76)
            .unwrap();
        assert!(hidden.active && !hidden.drawing_enabled && hidden.fired);
        assert_eq!(
            sim(&game)
                .source_arena()
                .handle(trigger.source_entity_index),
            Some(trigger_handle)
        );
        let revealed = sim(&game)
            .world_objects()
            .authored_class14()
            .iter()
            .find(|row| row.authored_index == 75)
            .unwrap();
        assert_eq!(revealed.control_flags & 1, 0);
        assert!(
            sim(&game)
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == portal.source_entity_index
                    && row.render_parameter_index == 339
                    && row.position == revealed.position)
        );
        let mut phases = std::collections::BTreeSet::from([0, exit.phase]);
        for turn in 0..700 {
            step(&mut game, GameCommand::default());
            capture_effects(&game, &mut next_effect, &mut recorded_effects);
            assert_eq!(
                sim(&game).source_arena().handle(player),
                Some(player_handle)
            );
            assert_eq!(
                sim(&game).source_arena().handle(portal.source_entity_index),
                Some(portal_handle)
            );
            if turn == 0 {
                assert!(sim(&game).source_arena().resolve(trigger_handle).is_none());
                assert!(
                    sim(&game)
                        .world_objects()
                        .authored_switch_producers()
                        .iter()
                        .all(|row| row.authored_index != 76)
                );
                if sim(&game)
                    .source_arena()
                    .handle(trigger.source_entity_index)
                    .is_none()
                {
                    assert!(
                        !sim(&game)
                            .world_objects()
                            .map_chains()
                            .is_linked(trigger.source_entity_index)
                    );
                    assert!(
                        sim(&game)
                            .source_arena()
                            .free_source_slots()
                            .contains(&trigger.source_entity_index)
                    );
                } else {
                    let current = sim(&game)
                        .source_arena()
                        .handle(trigger.source_entity_index)
                        .unwrap();
                    assert!(current.generation > trigger_handle.generation);
                    let live = &sim(&game).session.state.live;
                    let context = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((player, live.core.state.position, live.player_life)),
                        player_orientation: Some((
                            live.core.state.yaw,
                            live.core.state.roll_accumulator,
                        )),
                        collision_shapes: sim(&game).session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    let target =
                        source_target::read(sim(&game).source_arena(), context, current.source_slot)
                            .unwrap()
                            .unwrap();
                    eprintln!(
                        "retiredsecret76={trigger_handle:?} current={current:?} replacement={}/{}/at{:?}",
                        target.class, target.model, target.position
                    );
                    assert!(
                        !sim(&game)
                            .source_arena()
                            .free_source_slots()
                            .contains(&current.source_slot)
                    );
                }
            }
            let exit = sim(&game).level_exit_sequence();
            phases.insert(exit.phase);
            assert_eq!(
                sim(&game).entities()[usize::from(player)].record_bytes()[74],
                exit.phase
            );
            if exit.complete {
                break;
            }
        }
        let result = sim(&game).level_exit_sequence();
        assert_eq!(sim(&game).source_exit_result_byte(), 0x1a);
        assert_eq!(
            (
                result.active,
                result.complete,
                result.phase,
                result.result_code,
                result.player_status_flags
            ),
            (false, true, 12, 0x1a, 0x1a)
        );
        assert!(
            [0, 1, 3, 4, 5, 6, 7, 10, 11, 12]
                .iter()
                .all(|phase| phases.contains(phase)),
            "sourcephasebody {phases:?}"
        );
        assert!(sim(&game).secret_entry_ready());
        let completed = recorded_effects
            .iter()
            .filter_map(|record| match record.effect {
                CampaignEffect::Dispatch(Mc2DispatchEvent::LevelExitSequenceCompleted {
                    player_entity_index,
                    result_code: 0x1a,
                    ..
                }) if player_entity_index == player => Some(record.sequence),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(completed.len(), 1);
        let records = &recorded_effects;
        for site in [
            crate::MissionAudioSite::ExitOverlap,
            crate::MissionAudioSite::ExitSequenceSwitch,
        ] {
            assert_eq!(records.iter().filter(|record|matches!(record.effect,CampaignEffect::Flight(crate::FlightEvent::PrepareSound{audio_site,entity_index,player_index:-1,sound_id:41,..})if audio_site==site&&entity_index==player)).count(),1, "{site:?} sound must be observed once");
        }
        assert!(records.iter().any(|record|matches!(record.effect,CampaignEffect::Flight(crate::FlightEvent::PrepareSound{entity_index,sound_id:19,..})if entity_index==player)&&record.audio.is_some()));
        let identity = game.identity();
        assert_eq!(
            (identity.session_id, identity.generation),
            (initial_identity.session_id, initial_identity.generation)
        );
        let snapshot = game.snapshot();
        assert_eq!(snapshot.identity, identity);
        let page = game
            .events_after(identity.guard(), completed[0], 16)
            .unwrap();
        assert_eq!(page.identity, identity);
        assert!(
            page.value
                .events
                .iter()
                .any(|event| event.sequence == completed[0] + 1
                    && event.actor == game.backend().actor(u64::from(player)))
        );
        for _ in 0..2 {
            step(&mut game, GameCommand::default());
            assert_eq!(sim(&game).level_exit_sequence(), result);
        }
        assert_eq!(
            sim(&game)
                .effect_journal()
                .records()
                .iter()
                .filter(|record| matches!(
                    record.effect,
                    CampaignEffect::Dispatch(Mc2DispatchEvent::LevelExitSequenceCompleted {
                        result_code: 0x1a,
                        ..
                    })
                ))
                .count(),
            1
        );
        eprintln!(
            "configuredsource4secret: identity={identity:?} producer={producer_handle:?} portal75={portal_handle:?} controller76={trigger_handle:?} player={player_handle:?} phases={phases:?} result=0x1a event={} sourceassociation=4->30",
            completed[0]
        );
        // No vanilla mission, native retained variant, outer loading/return or
        // carried inventory claim: this is genuine guarded entry production.
    }
