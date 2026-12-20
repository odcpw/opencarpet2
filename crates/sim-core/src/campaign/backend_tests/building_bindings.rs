

    #[test]
    fn campaign_backend_moves_real_level_one_house_before_ordinary_action_52_after_reopen() {
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let workspace_root = temporary_workspace_path("campaign-house-placement");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-house-placement", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            90,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let house_bindings = base
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter(|entity| {
                entity.kind() == LevelEntityKind::Building(BuildingKind::House)
                    && entity.position_access() == LevelEntityPositionAccess::SessionReset
            })
            .filter_map(|entity| {
                match session
                    .backend()
                    .campaign
                    .definition()
                    .movable_entity_binding(entity.id())
                    .unwrap()
                {
                    crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                        initial_source_slot,
                        kind,
                        ..
                    } => {
                        assert_eq!(*kind, LevelEntityKind::Building(BuildingKind::House));
                        Some((entity, *initial_source_slot))
                    }
                    crate::campaign::spec::Mc2EntityRuntimeBinding::AuthoredFeature { .. } => None,
                    crate::campaign::spec::Mc2EntityRuntimeBinding::InitialMultipartFamily {
                        ..
                    } => panic!("semantic House cannot bind a multipart carrier"),
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(house_bindings.len(), 23);
        assert_eq!(
            house_bindings
                .iter()
                .map(|(_, source_slot)| *source_slot)
                .collect::<BTreeSet<_>>()
                .len(),
            house_bindings.len(),
            "duplicate semantic House tiles must bind distinct source occurrences"
        );
        let package_house = session
            .backend()
            .campaign
            .simulation()
            .ordinary()
            .houses()
            .iter()
            .find(|house| {
                house.active
                    && house.action == 52
                    && house_bindings
                        .iter()
                        .any(|(_, source_slot)| *source_slot == house.entity_index)
            })
            .copied()
            .expect("real Level 1 contains a position-bound ordinary action-52 House");
        let (house_entity, source_slot) = house_bindings
            .into_iter()
            .find(|(_, source_slot)| *source_slot == package_house.entity_index)
            .expect("ordinary action-52 House has one semantic identity");
        let house_id = house_entity.id().clone();
        let package_tile = house_entity.position();
        let authored_tile = TilePosition {
            x: if package_tile.x < u16::from(u8::MAX) {
                package_tile.x + 1
            } else {
                package_tile.x - 1
            },
            y: package_tile.y,
        };
        assert_eq!(source_slot, package_house.entity_index);
        assert_eq!(
            (package_house.position.x >> 8, package_house.position.y >> 8),
            (package_tile.x, package_tile.y)
        );

        let change_set = ChangeSetBuilder::new(
            "campaign-house-placement",
            &base,
            "move-one-level-one-house",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(house_id, package_tile, authored_tile)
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
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.entity_index == source_slot)
                .copied(),
            Some(package_house)
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(
            (
                reopened.identity.generation,
                reopened.identity.definition_revision
            ),
            (2, 2)
        );
        let authored = session
            .backend()
            .campaign
            .simulation()
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.entity_index == source_slot)
            .copied()
            .unwrap();
        assert_eq!(
            (authored.position.x >> 8, authored.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility.entities()[usize::from(source_slot)].position,
            authored.position
        );
        assert_eq!(
            compatibility.world_objects().map_chains().tile_of(source_slot),
            u16::from_le_bytes([
                u8::try_from(authored_tile.x).unwrap(),
                u8::try_from(authored_tile.y).unwrap(),
            ])
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let visited = session
            .backend()
            .campaign
            .simulation()
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.entity_index == source_slot)
            .copied()
            .expect("ordinary House remains live after action 52");
        assert_eq!(visited.phase, authored.phase.wrapping_add(1));
        assert_eq!(
            (visited.position.x >> 8, visited.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::House {
                        source_slot: actual,
                        ..
                    } if *actual == source_slot
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.entity_index == source_slot)
                .copied(),
            Some(authored)
        );
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(source_slot)].position,
            authored.position
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 1 House crosses guarded
        // publication, old-session isolation, the exact private occurrence
        // binding, raw/typed/map synchronization, explicit reopen, one real
        // action-52 visit, and reset. It does not prove the other eighty-four
        // writable placements, construction parameters, ownership, population,
        // damage/destruction, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_moves_real_grouped_level_one_house_through_construction_after_reopen() {
        const HOUSE_RECORD: u16 = 107;
        const GROUP: u16 = 13;

        fn trigger_group_thirteen(session: &mut GameSession<Mc2CampaignBackend>) -> u16 {
            let trigger_id =
                sim_definition::adapter::stable_entity_id("switch.area_entry_trigger.at_165_211")
                    .unwrap();
            let trigger_slot = match session
                .backend()
                .campaign
                .definition()
                .movable_entity_binding(&trigger_id)
                .unwrap()
            {
                crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    kind: LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger),
                    ..
                } => *initial_source_slot,
                binding => panic!("group-13 trigger has the wrong runtime binding: {binding:?}"),
            };
            let (player_slot, trigger_position) = {
                let compatibility = session.backend().campaign.simulation();
                (
                    compatibility.state.entity_index,
                    compatibility.entities()[usize::from(trigger_slot)].position,
                )
            };
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player_slot, trigger_position)
                .unwrap();

            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot,
                            group: GROUP,
                            authored_indices,
                            ..
                        } if *source_slot == trigger_slot
                            && authored_indices.contains(&HOUSE_RECORD)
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
                        source_slot,
                        group: GROUP,
                        authored_indices,
                        ..
                    } if *source_slot == trigger_slot
                        && authored_indices.contains(&HOUSE_RECORD)
                )
            }));
            assert!(
                compatibility
                    .dispatch_events()
                    .iter()
                    .all(|event| { !matches!(event, Mc2DispatchEvent::Error { .. }) })
            );
            compatibility
                .world_objects()
                .authored_house_source_slot(HOUSE_RECORD)
                .expect("the real group-13 producer constructs House record 107")
        }

        fn expected_house_position(
            session: &GameSession<Mc2CampaignBackend>,
            tile: TilePosition,
        ) -> crate::Position {
            let compatibility = session.backend().campaign.simulation();
            crate::house::authored_level_one_house_position(
                crate::Position {
                    x: tile.x << 8,
                    y: tile.y << 8,
                    z: 0,
                },
                Some(compatibility.canonical_terrain()),
            )
        }

        fn constructed_house(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> crate::house::HouseState {
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.active && house.entity_index == source_slot)
                .copied()
                .expect("the authored House remains in the ordinary shared family")
        }

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let house_id =
            sim_definition::adapter::stable_entity_id("building.house.at_156_215").unwrap();
        let house = base.level_definition().unwrap().entity(&house_id).unwrap();
        let package_tile = TilePosition { x: 156, y: 215 };
        let authored_tile = TilePosition { x: 164, y: 216 };
        assert_eq!(house.kind(), LevelEntityKind::Building(BuildingKind::House));
        assert_eq!(house.position(), package_tile);
        assert_eq!(
            house.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-grouped-house-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-house-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            94,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        assert!(matches!(
            session
                .backend()
                .campaign
                .definition()
                .movable_entity_binding(&house_id),
            Some(
                crate::campaign::spec::Mc2EntityRuntimeBinding::AuthoredFeature {
                    authored_record: HOUSE_RECORD,
                    kind: LevelEntityKind::Building(BuildingKind::House),
                }
            )
        ));

        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-house-placement",
            &base,
            "move-level-one-grouped-house",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(house_id, package_tile, authored_tile)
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

        let package_slot = trigger_group_thirteen(&mut session);
        let package_house = constructed_house(&session, package_slot);
        assert_eq!(
            package_house.position,
            expected_house_position(&session, package_tile),
            "publication must not mutate the already-open package generation"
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
                .find(|feature| feature.index == HOUSE_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        let authored_slot = trigger_group_thirteen(&mut session);
        let authored = constructed_house(&session, authored_slot);
        let authored_position = expected_house_position(&session, authored_tile);
        assert_eq!(authored.position, authored_position);
        assert_ne!(
            authored.position,
            expected_house_position(&session, package_tile)
        );
        assert_eq!(authored.action, crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION);
        assert_eq!(
            authored.building_index,
            crate::house::AUTHORED_HOUSE_BUILDING_INDEX
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .map_chains()
                .is_linked(authored_slot)
        );
        let starting_life = authored.life;
        assert!((1..=30).contains(&starting_life));
        let mut saw_construction_pass = session.backend().campaign.events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::House {
                    source_slot,
                    events,
                    ..
                } if *source_slot == authored_slot
                    && events.iter().any(|event| matches!(
                        event,
                        crate::house::HouseStepEvent::ConstructionPass { .. }
                    ))
            )
        });
        let mut visits = 0_usize;
        while constructed_house(&session, authored_slot).action
            == crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION
        {
            assert!(visits < usize::try_from(starting_life).unwrap());
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            visits += 1;
            saw_construction_pass |= session.backend().campaign.events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::House {
                        source_slot,
                        events,
                        ..
                    } if *source_slot == authored_slot
                        && events.iter().any(|event| matches!(
                            event,
                            crate::house::HouseStepEvent::ConstructionPass { .. }
                        ))
                )
            });
        }
        let live = constructed_house(&session, authored_slot);
        assert!(saw_construction_pass);
        assert_eq!(visits, usize::try_from(starting_life).unwrap());
        assert_eq!(live.action, crate::house::HOUSE_LIVE_ACTION);
        assert_eq!(live.life, 20_000);
        assert_eq!(
            (live.position.x, live.position.y),
            (authored_position.x, authored_position.y)
        );
        let terrain = session.backend().campaign.simulation().canonical_terrain();
        assert_ne!(live.position.z, authored_position.z);
        assert_eq!(
            live.position.z,
            crate::FlightWorld::ground_height(terrain, live.position)
        );
        assert!(session.backend().campaign.events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::House {
                    source_slot,
                    events,
                    ..
                } if *source_slot == authored_slot
                    && events.iter().any(|event| matches!(
                        event,
                        crate::house::HouseStepEvent::ConstructionCompleted { .. }
                    ))
            )
        }));
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .map_chains()
                .is_linked(authored_slot)
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert_eq!(
            reset.world_objects().authored_house_source_slot(HOUSE_RECORD),
            None
        );
        assert!(
            reset
                .ordinary()
                .houses()
                .iter()
                .all(|house| { house.entity_index != authored_slot || !house.active })
        );
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == HOUSE_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let reset_slot = trigger_group_thirteen(&mut session);
        assert_eq!(
            constructed_house(&session, reset_slot).position,
            authored_position
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one positive-group Level 1 House placement
        // crosses guarded publication, old-session isolation, the real
        // group-13 area-entry producer, source-correct construction, the
        // ordinary action-51 countdown/completion, map retention, and reset.
        // It does not prove the other thirty-three grouped placements,
        // construction parameter authoring, ownership, residents, damage or
        // destruction, the read-only group--1 Houses, Level 2/3 grouped Houses,
        // save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_grouped_house_life_mana_scalar_before_construction_damage_after_reopen_and_reset()
     {
        const HOUSE_RECORD: u16 = 107;
        const GROUP: u16 = 13;

        fn trigger_group_thirteen(session: &mut GameSession<Mc2CampaignBackend>) -> u16 {
            let trigger_id =
                sim_definition::adapter::stable_entity_id("switch.area_entry_trigger.at_165_211")
                    .unwrap();
            let trigger_slot = match session
                .backend()
                .campaign
                .definition()
                .movable_entity_binding(&trigger_id)
                .unwrap()
            {
                crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    kind: LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger),
                    ..
                } => *initial_source_slot,
                binding => panic!("group-13 trigger has the wrong runtime binding: {binding:?}"),
            };
            let (player_slot, trigger_position) = {
                let compatibility = session.backend().campaign.simulation();
                (
                    compatibility.state.entity_index,
                    compatibility.entities()[usize::from(trigger_slot)].position,
                )
            };
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player_slot, trigger_position)
                .unwrap();
            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot,
                            group: GROUP,
                            authored_indices,
                            ..
                        } if *source_slot == trigger_slot
                            && authored_indices.contains(&HOUSE_RECORD)
                    )
                }) {
                    break;
                }
            }
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_house_source_slot(HOUSE_RECORD)
                .expect("the real group-13 producer constructs House record 107")
        }

        fn house(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> crate::house::HouseState {
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.active && house.entity_index == source_slot)
                .copied()
                .expect("grouped House remains in the ordinary typed family")
        }

        fn finish_construction(
            session: &mut GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> (crate::house::HouseState, usize) {
            let initial_life = house(session, source_slot).life;
            let mut visits = usize::try_from(30_i32.wrapping_sub(initial_life)).unwrap();
            while house(session, source_slot).action == crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION {
                assert!(visits < 31, "grouped House construction did not complete");
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                visits += 1;
            }
            (house(session, source_slot), visits)
        }

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let house_id =
            sim_definition::adapter::stable_entity_id("building.house.at_156_215").unwrap();
        let package_house = base.level_definition().unwrap().entity(&house_id).unwrap();
        assert_eq!(
            package_house
                .house_construction()
                .expect("grouped House exposes its construction scalar")
                .life_mana_scalar(),
            20
        );
        assert_eq!(
            base.level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| entity.house_construction().is_some())
                .count(),
            34
        );
        assert!(package_house.creature_health().is_none());
        assert!(package_house.absence_countdown().is_none());

        let workspace_root = temporary_workspace_path("campaign-grouped-house-scalar");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-house-scalar",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            95,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();

        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-house-scalar",
            &base,
            "set-level-one-grouped-house-scalar",
            RequestedTiming::SessionReset,
        )
        .set_house_life_mana_scalar_from(house_id.clone(), 20, 40)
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
            published
                .level_definition()
                .unwrap()
                .entity(&house_id)
                .unwrap()
                .house_construction()
                .unwrap()
                .life_mana_scalar(),
            40
        );

        let fake = ChangeSetBuilder::new(
            "campaign-grouped-house-scalar",
            &published,
            "reject-house-max-life-countdown-fake",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life(house_id.clone(), 40)
        .set_mechanic_countdown(house_id.clone(), 40)
        .build()
        .unwrap();
        let fake_validation = store.validate(&catalog, fake).unwrap();
        assert!(!fake_validation.accepted);

        let package_slot = trigger_group_thirteen(&mut session);
        let (package_live, package_visits) = finish_construction(&mut session, package_slot);
        assert_eq!(package_visits, 30);
        assert_eq!(package_live.parameter.life_mana_scalar, 20);
        assert_eq!(package_live.life, 20_000);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_ordinary_mut()
            .inject_house_damage(package_slot, 25_000, 1)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            house(&session, package_slot).action,
            crate::house::HOUSE_REMOVE_ACTION
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_reset_hash = session.backend().campaign.state_hash();
        let authored_slot = trigger_group_thirteen(&mut session);
        let (authored_live, authored_visits) = finish_construction(&mut session, authored_slot);
        assert_eq!(authored_visits, 30);
        assert_eq!(authored_live.parameter.life_mana_scalar, 40);
        assert_eq!(authored_live.life, 40_000);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_ordinary_mut()
            .inject_house_damage(authored_slot, 25_000, 1)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let surviving = house(&session, authored_slot);
        assert_eq!(surviving.action, crate::house::HOUSE_LIVE_ACTION);
        let prior_damage = if authored_live.pending_attacker != 0 {
            authored_live.pending_damage
        } else {
            0
        };
        assert_eq!(surviving.life, authored_live.life - prior_damage - 25_000,
            "the injected hit adds to the existing source mailbox");

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_slot = trigger_group_thirteen(&mut session);
        let (reset_live, reset_visits) = finish_construction(&mut session, reset_slot);
        assert_eq!(reset_visits, 30);
        assert_eq!(reset_live.parameter.life_mana_scalar, 40);
        assert_eq!(reset_live.life, 40_000);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: proves one source-derived construction parameter across guarded publication, old-session isolation, real group production, action-51 completion, action-52 damage discrimination and reset for the 34 complete-lifecycle Level-1 grouped Houses. It does not author construction countdown, footprint, building selector, ownership, residents, population, the reset-live/unbound Houses, Level 2/3 Houses, save/replay, or Unity UI.
    }

    #[test]
    fn campaign_backend_binds_real_grouped_house_construction_visits_without_changing_live_house_after_reopen_and_reset()
     {
        const HOUSE_RECORD: u16 = 107;
        const GROUP: u16 = 13;

        fn trigger_group_thirteen(session: &mut GameSession<Mc2CampaignBackend>) -> u16 {
            let trigger_id =
                sim_definition::adapter::stable_entity_id("switch.area_entry_trigger.at_165_211")
                    .unwrap();
            let trigger_slot = match session
                .backend()
                .campaign
                .definition()
                .movable_entity_binding(&trigger_id)
                .unwrap()
            {
                crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    kind: LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger),
                    ..
                } => *initial_source_slot,
                binding => panic!("group-13 trigger has the wrong runtime binding: {binding:?}"),
            };
            let (player_slot, trigger_position) = {
                let compatibility = session.backend().campaign.simulation();
                (
                    compatibility.state.entity_index,
                    compatibility.entities()[usize::from(trigger_slot)].position,
                )
            };
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player_slot, trigger_position)
                .unwrap();
            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot,
                            group: GROUP,
                            authored_indices,
                            ..
                        } if *source_slot == trigger_slot
                            && authored_indices.contains(&HOUSE_RECORD)
                    )
                }) {
                    break;
                }
            }
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_house_source_slot(HOUSE_RECORD)
                .expect("the real group-13 producer constructs House record 107")
        }

        fn house(
            session: &GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> crate::house::HouseState {
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.active && house.entity_index == source_slot)
                .copied()
                .expect("grouped House remains in the ordinary typed family")
        }

        fn finish_construction(
            session: &mut GameSession<Mc2CampaignBackend>,
            source_slot: u16,
        ) -> (crate::house::HouseState, usize) {
            let initial = house(session, source_slot);
            let mut visits = usize::try_from(initial.max_life.wrapping_sub(initial.life)).unwrap();
            while house(session, source_slot).action == crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION {
                assert!(visits < 31, "grouped House construction did not complete");
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                visits += 1;
            }
            (house(session, source_slot), visits)
        }

        fn live_shape(house: crate::house::HouseState) -> (crate::Position, i16, i16, i16, u8) {
            (
                house.position,
                house.collision_half_width,
                house.collision_half_depth,
                house.capacity,
                house.building_index,
            )
        }

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let house_id =
            sim_definition::adapter::stable_entity_id("building.house.at_156_215").unwrap();
        let configured = base
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter_map(|entity| entity.house_construction())
            .collect::<Vec<_>>();
        assert_eq!(configured.len(), 34);
        assert!(configured.iter().all(|config| {
            config.default_construction_visits() == 30
                && config.construction_visits() == 30
                && config.construction_visits_access() == LevelEntityParameterAccess::SessionReset
        }));

        let workspace_root = temporary_workspace_path("campaign-grouped-house-countdown");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-house-countdown",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            99,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();

        let fake = ChangeSetBuilder::new(
            "campaign-grouped-house-countdown",
            &base,
            "reject-live-health-as-construction-countdown",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life(house_id.clone(), 5)
        .build()
        .unwrap();
        assert!(!store.validate(&catalog, fake).unwrap().accepted);

        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-house-countdown",
            &base,
            "shorten-level-one-grouped-house-countdown",
            RequestedTiming::SessionReset,
        )
        .set_house_construction_visits_from(house_id.clone(), 30, 5)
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
                &SemanticId::parse("building.house.at_156_215.construction_visits").unwrap(),
            ),
            Some(sim_definition::SemanticValue::Integer(5))
        );

        let package_slot = trigger_group_thirteen(&mut session);
        let (package_live, package_visits) = finish_construction(&mut session, package_slot);
        let package_shape = live_shape(package_live);
        assert_eq!(package_visits, 30);
        assert_eq!(package_live.parameter.life_mana_scalar, 20);
        assert_eq!(package_live.life, 20_000);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_ordinary_mut()
            .inject_house_damage(package_slot, 5_000, 1)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let package_prior_damage = if package_live.pending_attacker != 0 {
            package_live.pending_damage
        } else {
            0
        };
        assert_eq!(house(&session, package_slot).life, package_live.life - package_prior_damage - 5_000,
            "the injected hit adds to the existing source mailbox");

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_reset_hash = session.backend().campaign.state_hash();
        let authored_slot = trigger_group_thirteen(&mut session);
        let (authored_live, authored_visits) = finish_construction(&mut session, authored_slot);
        assert_eq!(authored_visits, 5);
        assert_eq!(authored_live.parameter.life_mana_scalar, 20);
        assert_eq!(authored_live.life, 20_000);
        assert_eq!(live_shape(authored_live), package_shape);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .fixture_ordinary_mut()
            .inject_house_damage(authored_slot, 5_000, 1)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let authored_prior_damage = if authored_live.pending_attacker != 0 {
            authored_live.pending_damage
        } else {
            0
        };
        assert_eq!(house(&session, authored_slot).life, authored_live.life - authored_prior_damage - 5_000,
            "the injected hit adds to the existing source mailbox");

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_slot = trigger_group_thirteen(&mut session);
        let (reset_live, reset_visits) = finish_construction(&mut session, reset_slot);
        assert_eq!(reset_visits, 5);
        assert_eq!(reset_live.life, 20_000);
        assert_eq!(live_shape(reset_live), package_shape);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: proves the source-derived thirty-visit action-51 countdown
        // for all 34 complete-lifecycle Level-1 grouped Houses and one real
        // 30-to-5 publication across old-session isolation, group construction,
        // identical footprint/live health, ordinary damage, and reset. It does
        // not author footprint, building selector, ownership, residents,
        // population, other Houses, save/replay, or Unity presentation.
    }
