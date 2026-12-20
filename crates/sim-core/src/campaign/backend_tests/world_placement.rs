

    #[test]
    fn campaign_backend_moves_real_level_one_dynamic_tree_through_group_one_after_reopen() {
        const TREE_RECORD: u16 = 155;
        const PRODUCER_SLOT: u16 = 48;
        const GROUP_ONE_ROWS: &[u16] = &[
            31, 99, 104, 155, 156, 157, 158, 159, 160, 161, 162, 163, 164, 168, 169, 170, 171, 172,
            173, 174, 175,
        ];

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let tree = sim_definition::adapter::stable_entity_id("scenery.tree.at_110_96").unwrap();
        let package_tile = TilePosition { x: 110, y: 96 };
        let authored_tile = TilePosition { x: 130, y: 120 };
        let package_entity = base.level_definition().unwrap().entity(&tree).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Scenery(SceneryKind::Tree)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-dynamic-tree-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-dynamic-tree-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            75,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-dynamic-tree-placement",
            &base,
            "move-level-one-dynamic-tree",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(tree.clone(), package_tile, authored_tile)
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

        let run_group_one = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let outside = crate::Position {
                x: 0,
                y: 0,
                z: compatibility.state.position.z,
            };
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player, outside)
                .unwrap();
            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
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
                            source_slot: PRODUCER_SLOT,
                            group: 1,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == GROUP_ONE_ROWS
                    ))
            );
        };
        let assert_tree_near = |tree: &crate::native_world::AuthoredTreeSource,
                                tile: TilePosition| {
            let center_x = tile.x.wrapping_shl(8).wrapping_add(128);
            let center_y = tile.y.wrapping_shl(8).wrapping_add(128);
            assert!(tree.position.x.abs_diff(center_x) <= 32);
            assert!(tree.position.y.abs_diff(center_y) <= 32);
        };

        run_group_one(&mut session);
        let package_tree = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_trees()
            .iter()
            .find(|source| source.authored_index == TREE_RECORD)
            .copied()
            .unwrap();
        assert_tree_near(&package_tree, package_tile);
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
                .find(|feature| feature.index == TREE_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        assert!(compatibility.world_objects().authored_trees().is_empty());
        let authored_reset_hash = session.backend().campaign.state_hash();

        run_group_one(&mut session);
        let compatibility = session.backend().campaign.simulation();
        let authored_tree = compatibility
            .world_objects()
            .authored_trees()
            .iter()
            .find(|source| source.authored_index == TREE_RECORD)
            .copied()
            .unwrap();
        assert_tree_near(&authored_tree, authored_tile);
        let package_center = crate::Position {
            x: package_tile.x.wrapping_shl(8).wrapping_add(128),
            y: package_tile.y.wrapping_shl(8).wrapping_add(128),
            z: authored_tree.position.z,
        };
        assert!(authored_tree.position.x.abs_diff(package_center.x) > 32);
        assert!(authored_tree.position.y.abs_diff(package_center.y) > 32);
        assert_eq!(
            authored_tree.position.z,
            crate::FlightWorld::ground_height(
                compatibility.canonical_terrain(),
                authored_tree.position,
            )
        );
        assert!(
            compatibility
                .world_objects()
                .map_chains()
                .entity_chain(
                    (authored_tree.position.x >> 8) as u8,
                    (authored_tree.position.y >> 8) as u8,
                )
                .contains(&authored_tree.source_entity_index)
        );
        let receipts = compatibility.cf10_production_schedule_receipts();
        assert!(receipts.iter().any(|receipt| matches!(
            receipt,
            crate::campaign::schedule::ScheduleReceipt::CallbackCompleted {
                slot,
                ..
            } if *slot == authored_tree.source_entity_index
        )));
        assert!(receipts.iter().any(|receipt| matches!(
            receipt,
            crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                slot,
                ..
            } if *slot == authored_tree.source_entity_index
        )));

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert!(reset.world_objects().authored_trees().is_empty());
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == TREE_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one real Level 1 authored Tree crosses guarded
        // publication, explicit reopen, the ordinary group-1 constructor,
        // numeric callback/epilogue, terrain ground and map ownership, plus
        // reset-template retention. The exact package census authorizes every
        // other Tree/Stone through the same reset-versus-authored binding, but
        // the player is staged away from unrelated overlap consumers and this
        // test does not re-prove their distinct groups, damage/death, water
        // hiding, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_shield_pickup_only_on_reopen_and_acquires_at_authored_position()
     {
        const PICKUP_SLOT: u16 = 124;
        const SHIELD_FAMILY: u8 = 6;
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let shield =
            sim_definition::adapter::stable_entity_id("spell_pickup.shield.at_85_85").unwrap();
        let package_tile = TilePosition { x: 85, y: 85 };
        let authored_tile = TilePosition { x: 92, y: 91 };
        let package_entity = base.level_definition().unwrap().entity(&shield).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-shield-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-shield-placement-authoring",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            72,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let package_position =
            session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].position;
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].position,
            package_position
        );

        let change_set = ChangeSetBuilder::new(
            "campaign-shield-placement-authoring",
            &base,
            "move-level-three-shield",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(shield.clone(), package_tile, authored_tile)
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
        assert_eq!(published.revision(), 2);
        assert_eq!(
            published
                .level_definition()
                .unwrap()
                .entity(&shield)
                .unwrap()
                .position(),
            authored_tile
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].position,
            package_position,
            "publication must not mutate the already-open package authority"
        );

        session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        let authored_position = crate::Position {
            x: (authored_tile.x << 8) | (package_position.x & 0xff),
            y: (authored_tile.y << 8) | (package_position.y & 0xff),
            z: package_position.z,
        };
        let authored_reset_hash = session.backend().campaign.state_hash();
        {
            let live = &session.backend().campaign.simulation.session.state.live;
            assert_eq!(
                live.arena.entities[usize::from(PICKUP_SLOT)].position,
                authored_position
            );
            assert_eq!(
                live.shared_spells
                    .pickups()
                    .iter()
                    .find(|pickup| pickup.index == PICKUP_SLOT)
                    .unwrap()
                    .position,
                authored_position
            );
            assert_eq!(
                live.arena.map_chains().tile_of(PICKUP_SLOT),
                u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
            );
        }

        let player = session
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, package_position)
            .unwrap();
        for _ in 0..4 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].action,
            19,
            "a definition-only fake would still acquire at the package position"
        );
        assert!(!session.backend().campaign.events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::SpellAcquisition {
                    source_slot: PICKUP_SLOT,
                    family: SHIELD_FAMILY,
                    result: Some(_),
                    ..
                }
            )
        }));

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_position)
            .unwrap();
        for _ in 0..4 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].action
                == 18
            {
                break;
            }
        }
        assert!(session.backend().campaign.events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::SpellAcquisition {
                    source_slot: PICKUP_SLOT,
                    family: SHIELD_FAMILY,
                    result: Some(_),
                    ..
                }
            )
        }));
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(PICKUP_SLOT)].action,
            18
        );

        // Consume the ordinary pickup through the same semantic snapshot and
        // command used by native/Unity clients, without installing a holder.
        let acquired = session.snapshot();
        let shield = acquired
            .value
            .player_spells
            .iter()
            .find(|spell| spell.id.as_str() == "spell.shield")
            .unwrap();
        assert!(shield.acquired);
        assert_eq!(shield.tier, 0);
        assert_eq!(shield.mana_cost, 1_000);
        assert_eq!(shield.availability, sim_session::SpellAvailability::Ready);
        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(shield.id.clone()),
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let activated = session.snapshot();
        let shield = activated
            .value
            .player_spells
            .iter()
            .find(|spell| spell.id.as_str() == "spell.shield")
            .unwrap();
        assert!(shield.selected);
        assert_eq!(shield.availability, sim_session::SpellAvailability::Active);
        assert_eq!(
            session.snapshot(),
            activated,
            "observing an active Shield must not execute its cancellation writes"
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_live = &session.backend().campaign.simulation.session.state.live;
        assert_eq!(
            reset_live.arena.entities[usize::from(PICKUP_SLOT)].position,
            authored_position
        );
        assert_eq!(
            reset_live
                .shared_spells
                .pickups()
                .iter()
                .find(|pickup| pickup.index == PICKUP_SLOT)
                .unwrap()
                .position,
            authored_position
        );
        assert_eq!(
            reset_live.arena.entities[usize::from(PICKUP_SLOT)].action,
            19
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 3 Shield pickup placement,
        // ordinary overlap acquisition, explicit reopen, and reset retention.
        // It does not make generated pickups, other placements, spell tuning,
        // later holder behavior, save/replay, or Unity presentation authorable.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_stone_and_runs_ordinary_ground_consumer() {
        const STONE_SLOT: u16 = 220;
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let stone = sim_definition::adapter::stable_entity_id("scenery.stone.at_219_93").unwrap();
        let package_tile = TilePosition { x: 219, y: 93 };
        let authored_tile = TilePosition { x: 210, y: 90 };
        let package_entity = base.level_definition().unwrap().entity(&stone).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-stone-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-stone-placement-authoring",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            73,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let package_position =
            session.backend().campaign.simulation().entities()[usize::from(STONE_SLOT)].position;

        let change_set = ChangeSetBuilder::new(
            "campaign-stone-placement-authoring",
            &base,
            "move-level-three-stone",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(stone.clone(), package_tile, authored_tile)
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
        assert_eq!(published.revision(), 2);
        assert_eq!(session.identity().definition_hash, base.definition_hash());
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(STONE_SLOT)].position,
            package_position,
            "publication must not mutate the already-open package authority"
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_position = crate::Position {
            x: (authored_tile.x << 8) | (package_position.x & 0xff),
            y: (authored_tile.y << 8) | (package_position.y & 0xff),
            z: package_position.z,
        };
        let compatibility = session.backend().campaign.simulation();
        let target_ground =
            crate::FlightWorld::ground_height(compatibility.canonical_terrain(), authored_position);
        assert_ne!(
            target_ground, package_position.z,
            "the authored tile must discriminate the ordinary Stone ground callback"
        );
        assert_eq!(
            compatibility.entities()[usize::from(STONE_SLOT)].position,
            authored_position
        );
        assert_eq!(
            compatibility
                .session
                .state
                .live
                .arena
                .map_chains()
                .tile_of(STONE_SLOT),
            u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let stepped = &session.backend().campaign.simulation().entities()[usize::from(STONE_SLOT)];
        assert_eq!(stepped.position.x, authored_position.x);
        assert_eq!(stepped.position.y, authored_position.y);
        assert_eq!(stepped.position.z, target_ground);
        assert_ne!(session.backend().campaign.state_hash(), authored_reset_hash);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = &session.backend().campaign.simulation().entities()[usize::from(STONE_SLOT)];
        assert_eq!(reset.position, authored_position);
        assert_eq!(reset.action, 3);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 3 ordinary Stone placement,
        // map relocation, explicit reopen/reset, and its ground-height callback.
        // It does not make authored-group Stones, trees, buildings, creatures,
        // damage/destruction, save/replay, or Unity presentation authorable.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_tree_and_runs_ordinary_ground_consumer() {
        const TREE_SLOT: u16 = 95;
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let tree = sim_definition::adapter::stable_entity_id("scenery.tree.at_100_149").unwrap();
        let package_tile = TilePosition { x: 100, y: 149 };
        let authored_tile = TilePosition { x: 110, y: 140 };
        let package_entity = base.level_definition().unwrap().entity(&tree).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-tree-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-tree-placement-authoring",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            74,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let package_position =
            session.backend().campaign.simulation().entities()[usize::from(TREE_SLOT)].position;

        let change_set = ChangeSetBuilder::new(
            "campaign-tree-placement-authoring",
            &base,
            "move-level-three-tree",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(tree.clone(), package_tile, authored_tile)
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
        assert_eq!(session.identity().definition_hash, base.definition_hash());
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(TREE_SLOT)].position,
            package_position
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_position = crate::Position {
            x: (authored_tile.x << 8) | (package_position.x & 0xff),
            y: (authored_tile.y << 8) | (package_position.y & 0xff),
            z: package_position.z,
        };
        let compatibility = session.backend().campaign.simulation();
        let target_ground =
            crate::FlightWorld::ground_height(compatibility.canonical_terrain(), authored_position);
        assert_ne!(target_ground, package_position.z);
        assert_ne!(
            crate::FlightWorld::material_mask(compatibility.canonical_terrain(), authored_position),
            crate::WATER_AMBIENCE_MASK,
            "the focused target keeps water-hide allocation outside this proof"
        );
        assert_eq!(
            compatibility.entities()[usize::from(TREE_SLOT)].position,
            authored_position
        );
        assert_eq!(
            compatibility
                .session
                .state
                .live
                .arena
                .map_chains()
                .tile_of(TREE_SLOT),
            u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let stepped = &session.backend().campaign.simulation().entities()[usize::from(TREE_SLOT)];
        assert_eq!(stepped.position.x, authored_position.x);
        assert_eq!(stepped.position.y, authored_position.y);
        assert_eq!(stepped.position.z, target_ground);
        assert!(!stepped.drawing_disabled());

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = &session.backend().campaign.simulation().entities()[usize::from(TREE_SLOT)];
        assert_eq!(reset.position, authored_position);
        assert_eq!(reset.action, 0);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 3 ordinary Tree placement,
        // map relocation, explicit reopen/reset, and its dry-land ground callback.
        // It does not prove water hiding/splash, damage/death allocation, authored
        // group Trees, other scenery, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_area_trigger_and_runs_ordinary_group8() {
        const TRIGGER_SLOT: u16 = 224;
        const GROUP8_ROWS: &[u16] = &[208, 209, 210, 211, 212, 213, 214, 215];
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let trigger =
            sim_definition::adapter::stable_entity_id("switch.area_entry_trigger.at_218_93")
                .unwrap();
        let package_tile = TilePosition { x: 218, y: 93 };
        let authored_tile = TilePosition { x: 200, y: 80 };
        let package_entity = base.level_definition().unwrap().entity(&trigger).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-l3-area-trigger-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-l3-area-trigger-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            75,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let package_position =
            session.backend().campaign.simulation().entities()[usize::from(TRIGGER_SLOT)].position;

        let change_set = ChangeSetBuilder::new(
            "campaign-l3-area-trigger-placement",
            &base,
            "move-level-three-area-trigger",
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
        assert_eq!(published.revision(), 2);
        assert_eq!(
            published
                .level_definition()
                .unwrap()
                .entity(&trigger)
                .unwrap()
                .position(),
            authored_tile
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let authored_position = crate::Position {
            x: (authored_tile.x << 8) | (package_position.x & 0xff),
            y: (authored_tile.y << 8) | (package_position.y & 0xff),
            z: package_position.z,
        };
        let player = session
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_position)
            .unwrap();
        for _ in 0..8 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(session.backend().campaign.events().iter().all(|event| {
            !matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 8, .. }
            )
        }));
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(TRIGGER_SLOT)].position,
            package_position,
            "publication must not mutate the already-open package authority"
        );

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let authored_reset_hash = session.backend().campaign.state_hash();
        {
            let live = &session.backend().campaign.simulation.session.state.live;
            assert_eq!(
                live.arena.entities[usize::from(TRIGGER_SLOT)].position,
                authored_position
            );
            assert_eq!(
                live.imported_switch_roots
                    .iter()
                    .find(|root| root.source_slot == TRIGGER_SLOT)
                    .unwrap()
                    .position,
                authored_position
            );
            assert_eq!(
                live.arena.map_chains().tile_of(TRIGGER_SLOT),
                u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
            );
        }

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, package_position)
            .unwrap();
        for _ in 0..8 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(session.backend().campaign.events().iter().all(|event| {
            !matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 8, .. }
            )
        }));

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_position)
            .unwrap();
        for _ in 0..8 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if session.backend().campaign.events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: TRIGGER_SLOT,
                        group: 8,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == GROUP8_ROWS
                )
            }) {
                break;
            }
        }
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot: TRIGGER_SLOT,
                    group: 8,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP8_ROWS
            )
        }));
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let live = &compatibility.session.state.live;
        assert_eq!(
            live.activation.model39,
            BTreeSet::from([208, 209, 210, 211])
        );
        assert_eq!(
            live.activation.mana_attraction,
            BTreeSet::from([212, 213, 214, 215])
        );
        assert_eq!(compatibility.world_objects().spheres().len(), 4);
        assert_eq!(
            compatibility
                .world_objects()
                .mana_attraction_fields()
                .iter()
                .map(|field| field.authored_index)
                .collect::<Vec<_>>(),
            vec![212, 213, 214, 215]
        );
        let fired = &live.arena.entities[usize::from(TRIGGER_SLOT)];
        assert!(fired.active && fired.drawing_disabled());

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = &session.backend().campaign.simulation.session.state.live;
        assert_eq!(
            reset.arena.entities[usize::from(TRIGGER_SLOT)].position,
            authored_position
        );
        assert!(!reset.arena.entities[usize::from(TRIGGER_SLOT)].drawing_disabled());
        assert!(reset.activation.model39.is_empty());
        assert!(reset.activation.mana_attraction.is_empty());

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-imported Level 3 area trigger,
        // explicit reopen/reset, ordinary overlap cadence, and exact group-8
        // model-39/model-54 construction. It does not make the other area
        // triggers movable or prove groups 9/10, dynamic switches, save/replay,
        // or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_area_entry_overlap_extent_before_level_three_group8_after_reopen_and_reset()
     {
        const TRIGGER_RECORD: u16 = 207;
        const TRIGGER_SLOT: u16 = 224;
        const GROUP8_ROWS: &[u16] = &[208, 209, 210, 211, 212, 213, 214, 215];

        fn place_player_at_package_boundary(session: &mut GameSession<Mc2CampaignBackend>) {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let trigger_position = compatibility.entities()[usize::from(TRIGGER_SLOT)].position;
            let player_half_width = i16::from_le_bytes(
                compatibility.entities()[usize::from(player)].record_bytes()[88..90]
                    .try_into()
                    .unwrap(),
            );
            let package_boundary =
                u16::try_from((2_i32 << 8) + i32::from(player_half_width)).unwrap();
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(
                    player,
                    crate::Position {
                        x: trigger_position.x.wrapping_add(package_boundary),
                        ..trigger_position
                    },
                )
                .unwrap();
        }

        fn step_until_group8(session: &mut GameSession<Mc2CampaignBackend>) -> bool {
            for _ in 0..8 {
                place_player_at_package_boundary(session);
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot: TRIGGER_SLOT,
                            group: 8,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == GROUP8_ROWS
                    )
                }) {
                    return true;
                }
            }
            false
        }

        let catalog = default_catalog().unwrap();
        let level_one = load_mc2_campaign(&level_one_descriptor_fixture_path(), &catalog).unwrap();
        let level_two = load_mc2_campaign(&descriptor_fixture_path(), &catalog).unwrap();
        let root = level_three_descriptor_fixture_path();
        let level_three = load_mc2_campaign(&root, &catalog).unwrap();
        for (definition, expected_count) in [(&level_one, 24), (&level_two, 16), (&level_three, 4)]
        {
            let configured = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger)
                })
                .filter_map(|entity| entity.switch_overlap())
                .collect::<Vec<_>>();
            assert_eq!(configured.len(), expected_count);
            assert!(configured.iter().all(|config| {
                config.overlap_extent_tiles_access() == LevelEntityParameterAccess::SessionReset
                    && config.default_overlap_extent_tiles() == config.overlap_extent_tiles()
            }));
        }
        let trigger =
            sim_definition::adapter::stable_entity_id("switch.area_entry_trigger.at_218_93")
                .unwrap();
        let package_config = level_three
            .level_definition()
            .unwrap()
            .entity(&trigger)
            .unwrap()
            .switch_overlap()
            .unwrap();
        assert_eq!(package_config.default_overlap_extent_tiles(), 2);
        assert_eq!(package_config.overlap_extent_tiles(), 2);

        let workspace_root = temporary_workspace_path("campaign-l3-area-entry-overlap");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-l3-area-entry-overlap",
            level_three.clone(),
        )
        .unwrap();
        let wrong_family =
            sim_definition::adapter::stable_entity_id("switch.level_exit_gate.at_226_173").unwrap();
        let fake = ChangeSetBuilder::new(
            "campaign-l3-area-entry-overlap",
            &level_three,
            "reject-level-exit-gate-overlap",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent(wrong_family, 4)
        .build()
        .unwrap();
        assert!(!store.validate(&catalog, fake).unwrap().accepted);

        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(level_three.clone()),
            97,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-l3-area-entry-overlap",
            &level_three,
            "set-level-three-area-entry-overlap",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent_from(trigger.clone(), 2, 4)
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
        assert_eq!(
            published.semantic_target_value(
                &SemanticId::parse("switch.area_entry_trigger.at_218_93.overlap_extent_tiles",)
                    .unwrap(),
            ),
            Some(sim_definition::SemanticValue::Integer(4))
        );

        let package_root = session
            .backend()
            .campaign
            .simulation()
            .session
            .state
            .live
            .imported_switch_roots
            .iter()
            .find(|root| root.authored_index == TRIGGER_RECORD)
            .copied()
            .unwrap();
        assert_eq!(package_root.word_10, 2);
        place_player_at_package_boundary(&mut session);
        assert!(!step_until_group8(&mut session));

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_reset_hash = session.backend().campaign.state_hash();
        let compatibility = session.backend().campaign.simulation();
        let authored_root = compatibility
            .session
            .state
            .live
            .imported_switch_roots
            .iter()
            .find(|root| root.authored_index == TRIGGER_RECORD)
            .copied()
            .unwrap();
        assert_eq!(authored_root.word_10, 4);
        place_player_at_package_boundary(&mut session);
        assert!(step_until_group8(&mut session));
        let fired = &session.backend().campaign.simulation().entities()[usize::from(TRIGGER_SLOT)];
        assert!(fired.active && fired.drawing_disabled());

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert_eq!(
            reset
                .session
                .state
                .live
                .imported_switch_roots
                .iter()
                .find(|root| root.authored_index == TRIGGER_RECORD)
                .map(|root| root.word_10),
            Some(4)
        );
        place_player_at_package_boundary(&mut session);
        assert!(step_until_group8(&mut session));

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: proves all package-present Area Entry triggers expose their
        // source word-10 overlap extent, and one real Level 3 reset-imported
        // trigger binds 2-to-4 across guarded publication, old-session
        // isolation, strict overlap, exact group-8 activation, consumption,
        // and reset. It does not author Area Exit/Level Exit/Objective triggers,
        // target groups, cadence, placement, player bounds, save/replay, or UI.
    }
