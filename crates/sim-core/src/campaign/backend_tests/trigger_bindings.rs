

    #[test]
    fn campaign_backend_moves_real_start_trigger_only_on_reopen_and_runs_ordinary_group_chain() {
        const TRIGGER_SLOT: usize = 48;
        const GROUP_ONE_ROWS: &[u16] = &[
            31, 99, 104, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 168, 169, 170, 171, 172,
            173, 174, 175,
        ];
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let start_trigger =
            sim_definition::adapter::stable_entity_id("switch.start_area_exit").unwrap();
        let fixed_gate =
            sim_definition::adapter::stable_entity_id("switch.objective_gate.at_194_17").unwrap();
        assert_eq!(
            base.level_definition()
                .unwrap()
                .entity(&start_trigger)
                .unwrap()
                .position(),
            TilePosition { x: 74, y: 212 }
        );
        assert_eq!(
            base.level_definition()
                .unwrap()
                .entity(&fixed_gate)
                .unwrap()
                .position(),
            TilePosition { x: 194, y: 17 }
        );

        let workspace_root = temporary_workspace_path("campaign-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-placement-authoring",
            base.clone(),
        )
        .unwrap();
        let mut existing = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            70,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let base_state_hash = existing.backend().compatibility_campaign().state_hash();

        let before_rejection = store.state_bytes().unwrap();
        let unsupported = ChangeSetBuilder::new(
            "campaign-placement-authoring",
            &base,
            "reject-position-insensitive-gate",
            RequestedTiming::SessionReset,
        )
        .move_entity(fixed_gate.clone(), TilePosition { x: 193, y: 17 })
        .build()
        .unwrap();
        let rejected = store.validate(&catalog, unsupported).unwrap();
        assert!(!rejected.accepted);
        assert_eq!(rejected.diagnostics[0].code, "DEPENDENCY_FAILED");
        assert_eq!(store.state_bytes().unwrap(), before_rejection);

        let moved_tile = TilePosition { x: 150, y: 100 };
        let moved =
            publish_start_trigger_move(&store, &catalog, &base, "move-start-trigger", moved_tile);
        assert_eq!(existing.identity().definition_hash, base.definition_hash());
        assert_eq!(
            existing
                .backend()
                .compatibility_campaign()
                .simulation()
                .entities()[TRIGGER_SLOT]
                .position,
            crate::Position {
                x: 19_072,
                y: 54_400,
                z: 4_896,
            }
        );
        for _ in 0..8 {
            existing
                .step(guard(&existing), GameCommand::default())
                .unwrap();
        }
        assert!(
            !existing
                .backend()
                .compatibility_campaign()
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                ))
        );

        let reopened = existing
            .reopen(guard(&existing), Arc::new(moved.clone()))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        assert_ne!(moved.definition_hash(), base.definition_hash());
        let moved_reset_hash = existing.backend().compatibility_campaign().state_hash();
        assert_ne!(moved_reset_hash, base_state_hash);
        let active_campaign = existing.backend().compatibility_campaign();
        assert_eq!(
            active_campaign
                .definition()
                .level_definition()
                .entity(&start_trigger)
                .unwrap()
                .position(),
            moved_tile
        );
        assert_eq!(
            active_campaign
                .simulation()
                .semantic_level_definition()
                .unwrap()
                .entity(&start_trigger)
                .unwrap()
                .position(),
            moved_tile
        );
        let moved_source = &active_campaign.simulation().entities()[TRIGGER_SLOT];
        let moved_position = crate::Position {
            x: 38_528,
            y: 25_728,
            z: 4_896,
        };
        assert_eq!(moved_source.position, moved_position);
        assert_eq!(moved_source.phase, 49);
        let map_chains = active_campaign.simulation().world_objects().map_chains();
        assert!(map_chains.is_linked(TRIGGER_SLOT as u16));
        assert_eq!(
            map_chains.tile_of(TRIGGER_SLOT as u16),
            u16::from_le_bytes([150, 100])
        );
        assert!(
            !map_chains
                .entity_chain(74, 212)
                .contains(&(TRIGGER_SLOT as u16))
        );
        assert!(
            map_chains
                .entity_chain(150, 100)
                .contains(&(TRIGGER_SLOT as u16))
        );
        assert_eq!(
            active_campaign
                .simulation
                .session
                .state
                .live
                .imported_switch_roots
                .iter()
                .find(|root| root.source_slot == TRIGGER_SLOT as u16)
                .unwrap()
                .position,
            moved_position
        );
        assert_eq!(
            moved
                .level_definition()
                .unwrap()
                .entity(&fixed_gate)
                .unwrap()
                .position(),
            TilePosition { x: 194, y: 17 }
        );

        for _ in 0..7 {
            existing
                .step(guard(&existing), GameCommand::default())
                .unwrap();
            assert!(
                !existing
                    .backend()
                    .compatibility_campaign()
                    .events()
                    .iter()
                    .any(|event| matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                    ))
            );
        }
        existing
            .step(guard(&existing), GameCommand::default())
            .unwrap();
        let campaign = existing.backend().compatibility_campaign();
        let activations = campaign
            .events()
            .iter()
            .filter_map(|event| match event {
                Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot,
                    group: 1,
                    authored_indices,
                    ..
                } => Some((*source_slot, authored_indices.as_ref())),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(activations, vec![(TRIGGER_SLOT as u16, GROUP_ONE_ROWS)]);
        assert!(
            !campaign
                .events()
                .iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let hidden = &campaign.simulation().entities()[TRIGGER_SLOT];
        assert!(hidden.active);
        assert!(hidden.drawing_disabled());
        assert_eq!(hidden.phase, 57);
        let trigger_handle = campaign
            .simulation()
            .source_arena()
            .handle(TRIGGER_SLOT as u16)
            .expect("the hidden trigger retains its source lifetime until the next pass");

        existing
            .step(guard(&existing), GameCommand::default())
            .unwrap();
        let simulation = existing.backend().compatibility_campaign().simulation();
        assert!(
            simulation.source_arena().resolve(trigger_handle).is_none(),
            "the next pass reclaims the trigger even when its source slot is reused"
        );
        assert!(
            !simulation
                .world_objects()
                .map_chains()
                .entity_chain(150, 100)
                .contains(&(TRIGGER_SLOT as u16))
        );

        existing.reset(guard(&existing)).unwrap();
        let reset_campaign = existing.backend().compatibility_campaign();
        assert_eq!(reset_campaign.state_hash(), moved_reset_hash);
        let reset_trigger = &reset_campaign.simulation().entities()[TRIGGER_SLOT];
        assert!(reset_trigger.active);
        assert!(!reset_trigger.drawing_disabled());
        assert_eq!(reset_trigger.phase, 49);
        assert_eq!(reset_trigger.position, moved_position);
        assert_eq!(
            reset_campaign
                .simulation
                .session
                .state
                .live
                .imported_switch_roots
                .iter()
                .find(|root| root.source_slot == TRIGGER_SLOT as u16)
                .unwrap()
                .position,
            moved_position
        );
        for _ in 0..8 {
            existing
                .step(guard(&existing), GameCommand::default())
                .unwrap();
        }
        assert!(
            existing
                .backend()
                .compatibility_campaign()
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: 48,
                        group: 1,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == GROUP_ONE_ROWS
                ))
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
    }

    #[test]
    fn campaign_backend_moves_real_dynamic_area_exit_trigger_before_ordinary_overlap_consumption() {
        const TRIGGER_RECORD: u16 = 231;
        const GROUP_TWO_ROWS: &[u16] = &[105, 231];
        const GROUP_EIGHT_ROWS: &[u16] = &[232];

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let trigger =
            sim_definition::adapter::stable_entity_id("switch.area_exit_trigger.at_189_212")
                .unwrap();
        let package_tile = TilePosition { x: 189, y: 212 };
        let authored_tile = TilePosition { x: 100, y: 100 };
        let package_entity = base.level_definition().unwrap().entity(&trigger).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Switch(SwitchKind::AreaExitTrigger)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-dynamic-area-exit-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-dynamic-area-exit-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            76,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-dynamic-area-exit-placement",
            &base,
            "move-level-one-dynamic-area-exit",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(trigger.clone(), package_tile, authored_tile)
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
        let published = store.active_definition().unwrap();

        let construct_group_two = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(2)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 2,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_TWO_ROWS
            )));
            compatibility
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.authored_index == TRIGGER_RECORD)
                .copied()
                .unwrap()
        };

        let package_trigger = construct_group_two(&mut session);
        assert_eq!(
            (
                package_trigger.position.x >> 8,
                package_trigger.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == TRIGGER_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        let authored_trigger = construct_group_two(&mut session);
        assert_eq!(
            (
                authored_trigger.position.x >> 8,
                authored_trigger.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        assert_ne!(
            (
                authored_trigger.position.x >> 8,
                authored_trigger.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );
        let source_slot = authored_trigger.source_entity_index;
        let players = session
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .filter(|entity| {
                entity.active && entity.class == 3 && entity.model == 0 && entity.life >= 0
            })
            .map(|entity| entity.index)
            .collect::<Vec<_>>();
        assert!(!players.is_empty());
        for player in &players {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(*player, authored_trigger.position)
                .unwrap();
        }
        for _ in 0..8 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: actual,
                        group: 8,
                        ..
                    } if *actual == source_slot
                ))
        );

        let outside = crate::Position {
            x: package_tile.x.wrapping_shl(8).wrapping_add(128),
            y: package_tile.y.wrapping_shl(8).wrapping_add(128),
            z: authored_trigger.position.z,
        };
        for player in &players {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(*player, outside)
                .unwrap();
        }
        for _ in 0..8 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if session.backend().campaign.events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: actual,
                        group: 8,
                        authored_indices,
                        ..
                    } if *actual == source_slot && authored_indices.as_ref() == GROUP_EIGHT_ROWS
                )
            }) {
                break;
            }
        }
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: actual,
                        group: 8,
                        authored_indices,
                        ..
                    } if *actual == source_slot && authored_indices.as_ref() == GROUP_EIGHT_ROWS
                ))
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::Error { source_slot: actual, .. } if *actual == source_slot
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert!(reset.world_objects().authored_switch_producers().is_empty());
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == TRIGGER_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the real Level 1 group-2 boundary and player
        // overlap to prove one dynamically authored AreaExit placement crosses
        // publication, explicit reopen, ordinary construction/cadence, exact
        // group-8 consumption, and reset. It does not re-prove the other switch
        // groups, organic prior progression, save/replay, or Unity presentation.
    }
