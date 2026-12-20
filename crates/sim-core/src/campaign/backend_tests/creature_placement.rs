

    #[test]
    fn campaign_backend_moves_real_grouped_worm_and_body_chain_before_ordinary_visit_after_reopen()
    {
        const WORM_RECORD: u16 = 307;
        const GROUP_FOUR_ROWS: &[u16] =
            &[21, 132, 137, 138, 139, 140, 141, 233, 304, 305, 307, 308];
        const AUTHORED_MAP_TILE: u16 = u16::from_le_bytes([111, 97]);

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let worm = sim_definition::adapter::stable_entity_id("creature.worm.at_110_97").unwrap();
        let package_tile = TilePosition { x: 110, y: 97 };
        let authored_tile = TilePosition { x: 111, y: 97 };
        let package_entity = base.level_definition().unwrap().entity(&worm).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Worm)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-grouped-worm-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-worm-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            81,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-worm-placement",
            &base,
            "move-level-one-grouped-worm",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(worm.clone(), package_tile, authored_tile)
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

        let construct_group_four = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 4,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_FOUR_ROWS
            )));
            let root = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == WORM_RECORD)
                .copied()
                .unwrap();
            let children = compatibility
                .world_objects()
                .authored_class5_model3_children()
                .iter()
                .filter(|child| child.parent_entity_index == root.source_entity_index)
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(children.len(), 16);
            (root, children)
        };

        let (package_worm, package_children) = construct_group_four(&mut session);
        assert_eq!(
            (package_worm.position.x >> 8, package_worm.position.y >> 8),
            (package_tile.x, package_tile.y),
            "publication must not mutate an already-open session"
        );
        assert!(
            package_children
                .iter()
                .all(|child| child.position == package_worm.position)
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
                .find(|feature| feature.index == WORM_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        let (authored_worm, authored_children) = construct_group_four(&mut session);
        assert_eq!(
            (authored_worm.position.x >> 8, authored_worm.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );
        assert!(
            authored_children
                .iter()
                .all(|child| child.position == authored_worm.position)
        );
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility
                .world_objects()
                .map_chains()
                .tile_of(authored_worm.source_entity_index),
            AUTHORED_MAP_TILE
        );
        assert!(authored_children.iter().all(|child| {
            compatibility
                .world_objects()
                .map_chains()
                .tile_of(child.source_entity_index)
                == AUTHORED_MAP_TILE
        }));

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let visited = compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == authored_worm.source_entity_index)
            .copied()
            .unwrap();
        assert_eq!(
            visited.source_byte_3e,
            authored_worm.source_byte_3e.wrapping_add(2)
        );
        assert_ne!(visited.position, authored_worm.position);
        assert!(visited.active && visited.drawing_enabled);
        assert!(
            compatibility
                .world_objects()
                .map_chains()
                .is_linked(visited.source_entity_index)
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        source_slot,
                        kind: crate::native_world::ArenaObjectKind::AuthoredClass5,
                        ..
                    } if *source_slot == visited.source_entity_index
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
                    Mc2DispatchEvent::Error { source_slot, .. }
                        if *source_slot == visited.source_entity_index
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert!(reset.world_objects().authored_class5().is_empty());
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == WORM_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let (reset_worm, reset_children) = construct_group_four(&mut session);
        assert_eq!(
            (reset_worm.position.x >> 8, reset_worm.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );
        assert_eq!(reset_children.len(), 16);
        assert!(
            reset_children
                .iter()
                .all(|child| child.position == reset_worm.position)
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven real Level 1 group-4
        // boundary to prove one authored Worm placement crosses guarded
        // publication, explicit reopen, its full root/body/map constructor,
        // ordinary action-25 movement, and reset. It does not prove organic
        // prior objectives/group activation, Worm combat/death, the other nine
        // authored Worm placements, Level 3 reset-live Worm relocation,
        // health/population authoring, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_imported_worm_family_before_ordinary_visit_after_reopen()
     {
        const ROOT_SLOT: u16 = 201;
        const BODY_COUNT: usize = 16;
        const LAST_BODY_SLOT: u16 = 217;
        const AUTHORED_MAP_TILE: u16 = u16::from_le_bytes([151, 19]);

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let worm = sim_definition::adapter::stable_entity_id("creature.worm.at_150_19").unwrap();
        let package_tile = TilePosition { x: 150, y: 19 };
        let authored_tile = TilePosition { x: 151, y: 19 };
        let package_entity = base.level_definition().unwrap().entity(&worm).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Worm)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-imported-worm-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-imported-worm-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            82,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-imported-worm-placement",
            &base,
            "move-one-level-three-imported-worm-family",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(worm, package_tile, authored_tile)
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

        let family = |session: &GameSession<Mc2CampaignBackend>| {
            session.backend().campaign.simulation().entities()
                [usize::from(ROOT_SLOT)..=usize::from(ROOT_SLOT) + BODY_COUNT]
                .to_vec()
        };
        let package_family = family(&session);
        assert_eq!(package_family.len(), BODY_COUNT + 1);
        assert_eq!(
            (
                package_family[0].class,
                package_family[0].model,
                package_family[0].action,
                package_family[0].source_id,
            ),
            (5, 3, 31, ROOT_SLOT)
        );
        for (offset, body) in package_family[1..].iter().enumerate() {
            assert_eq!(
                (body.class, body.model, body.action, body.source_id),
                (5, 3, 232, ROOT_SLOT)
            );
            let expected_next = if offset + 1 == BODY_COUNT {
                0
            } else {
                ROOT_SLOT + u16::try_from(offset).unwrap() + 2
            };
            assert_eq!(
                u16::from_le_bytes(body.record_bytes()[56..58].try_into().unwrap()),
                expected_next
            );
        }
        assert_eq!(
            (
                package_family[0].position.x >> 8,
                package_family[0].position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let authored_family = family(&session);
        for (package, authored) in package_family.iter().zip(&authored_family) {
            assert_eq!(authored.position.x, package.position.x.wrapping_add(1 << 8));
            assert_eq!(authored.position.y, package.position.y);
            assert_eq!(authored.position.z, package.position.z);
        }
        let compatibility = session.backend().campaign.simulation();
        assert!(authored_family.iter().all(|entity| {
            compatibility.world_objects().map_chains().tile_of(entity.index) == AUTHORED_MAP_TILE
        }));
        let worm_census = compatibility
            .creature_runtime_census()
            .entries()
            .iter()
            .filter(|identity| identity.root_slot == ROOT_SLOT)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(worm_census.len(), BODY_COUNT + 1);
        assert_eq!(
            worm_census
                .iter()
                .filter(|identity| {
                    identity.role
                        == crate::campaign::source_arena::CreatureRuntimeRole::MultipartPart
                })
                .count(),
            BODY_COUNT
        );
        let authored_frame_zero = session.snapshot().value;

        // These root/body rows are already imported at reset; they have no
        // authored-class5 allocation receipt to wait for. Observe four ordinary
        // scheduler visits on the relocated family itself. Four visits also
        // cover the action-232 child's phase & 3 predecessor-copy cadence.
        for visit in 1_u8..=4 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            for (authored, visited) in authored_family.iter().zip(family(&session)) {
                assert_eq!(visited.index, authored.index);
                assert_eq!(visited.phase, authored.phase.wrapping_add(visit));
            }
        }
        let visited_family = family(&session);
        assert_ne!(visited_family[0].position, authored_family[0].position);
        assert_ne!(visited_family[1].position, authored_family[1].position);
        for (authored, visited) in authored_family.iter().zip(&visited_family) {
            assert_eq!(visited.phase, authored.phase.wrapping_add(4));
            let expected_tile = u16::from_le_bytes([
                u8::try_from(visited.position.x >> 8).unwrap(),
                u8::try_from(visited.position.y >> 8).unwrap(),
            ]);
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .map_chains()
                    .tile_of(visited.index),
                expected_tile
            );
        }
        assert!(session.backend().campaign.events().iter().all(|event| {
            !matches!(
                event,
                Mc2DispatchEvent::Error { source_slot, .. }
                    if (ROOT_SLOT..=LAST_BODY_SLOT).contains(source_slot)
            )
        }));

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, authored_frame_zero);
        assert_eq!(family(&session), authored_family);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 3 Worm placement crosses
        // guarded publication, old-session isolation, explicit reopen, the
        // exact imported root/body/map relocation, ordinary action-31/232
        // visits, and reset. It does not prove the other four L3 Worm
        // placements, organic combat/death, authored population or health,
        // save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_dynamic_and_imported_worm_max_life_before_child_damage_after_reopen_and_reset()
     {
        const DYNAMIC_RECORD: u16 = 307;
        const IMPORTED_ROOT: u16 = 201;
        const BODY_COUNT: usize = 16;
        const PACKAGE_MAX_LIFE: u32 = 9_000;
        const AUTHORED_MAX_LIFE: u32 = 18_000;
        const DAMAGE: i32 = 10_000;

        let catalog = default_catalog().unwrap();

        let level_one_root = level_one_descriptor_fixture_path();
        let level_one_base = load_mc2_campaign(&level_one_root, &catalog).unwrap();
        let dynamic_worm =
            sim_definition::adapter::stable_entity_id("creature.worm.at_110_97").unwrap();
        let dynamic_entity = level_one_base
            .level_definition()
            .unwrap()
            .entity(&dynamic_worm)
            .unwrap();
        assert_eq!(
            dynamic_entity.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );
        assert!(
            level_one_base
                .required_capabilities()
                .iter()
                .any(|requirement| {
                    requirement.id.as_str() == WORM_MAX_LIFE_CAPABILITY_ID
                        && requirement.exact_version == 1
                })
        );

        let level_one_workspace = temporary_workspace_path("campaign-dynamic-worm-max-life");
        let level_one_store = WorkspaceStore::create(
            &level_one_workspace,
            "campaign-dynamic-worm-max-life",
            level_one_base.clone(),
        )
        .unwrap();
        let level_one_change = ChangeSetBuilder::new(
            "campaign-dynamic-worm-max-life",
            &level_one_base,
            "raise-one-dynamic-worm-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(dynamic_worm, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
        .build()
        .unwrap();
        let level_one_validation = level_one_store
            .validate(&catalog, level_one_change.clone())
            .unwrap();
        assert!(
            level_one_validation.accepted,
            "{:#?}",
            level_one_validation.diagnostics
        );
        level_one_store
            .apply(
                &catalog,
                level_one_change,
                &level_one_validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let level_one_published = level_one_store.active_definition().unwrap();
        let mut dynamic_session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(level_one_base),
            91,
            Mc2CampaignInputs::new(&level_one_root),
        )
        .unwrap();
        let construct_dynamic = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            let root = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == DYNAMIC_RECORD)
                .copied()
                .unwrap();
            let children = compatibility
                .world_objects()
                .authored_class5_model3_children()
                .iter()
                .filter(|child| child.parent_entity_index == root.source_entity_index)
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(children.len(), BODY_COUNT);
            (root, children)
        };
        let damage_dynamic = |session: &mut GameSession<Mc2CampaignBackend>| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            let (_, child_slot) = session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_world_objects_mut()
                .stage_authored_worm_child_mailbox_for_test(DYNAMIC_RECORD, 12, attacker, DAMAGE)
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let child = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5_model3_children()
                .iter()
                .find(|child| child.source_entity_index == child_slot)
                .copied()
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let root = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == DYNAMIC_RECORD)
                .copied()
                .unwrap();
            (child, root)
        };

        let (package_dynamic, package_children) = construct_dynamic(&mut dynamic_session);
        assert_eq!(
            (package_dynamic.max_life, package_dynamic.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        assert!(package_children.iter().all(|child| {
            (child.max_life, child.life)
                == (
                    PACKAGE_MAX_LIFE.cast_signed(),
                    PACKAGE_MAX_LIFE.cast_signed(),
                )
        }));
        let (package_child_after, package_root_after) = damage_dynamic(&mut dynamic_session);
        assert_eq!(package_child_after.life, -1_000);
        assert_eq!(package_root_after.action, 28);

        dynamic_session
            .reopen(guard(&dynamic_session), Arc::new(level_one_published))
            .unwrap();
        let dynamic_authored_reset_hash = dynamic_session.backend().campaign.state_hash();
        let (authored_dynamic, authored_children) = construct_dynamic(&mut dynamic_session);
        assert_eq!(
            (authored_dynamic.max_life, authored_dynamic.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        assert!(authored_children.iter().all(|child| {
            (child.max_life, child.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));
        let (authored_child_after, authored_root_after) = damage_dynamic(&mut dynamic_session);
        assert_eq!(authored_child_after.life, 8_000);
        assert!(authored_root_after.active && authored_root_after.action != 28);

        dynamic_session.reset(guard(&dynamic_session)).unwrap();
        assert_eq!(
            dynamic_session.backend().campaign.state_hash(),
            dynamic_authored_reset_hash
        );
        let (reset_dynamic, reset_children) = construct_dynamic(&mut dynamic_session);
        assert_eq!(
            (reset_dynamic.max_life, reset_dynamic.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        assert!(reset_children.iter().all(|child| {
            (child.max_life, child.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));

        let level_three_root = level_three_descriptor_fixture_path();
        let level_three_base = load_mc2_campaign(&level_three_root, &catalog).unwrap();
        let imported_worm =
            sim_definition::adapter::stable_entity_id("creature.worm.at_150_19").unwrap();
        let imported_entity = level_three_base
            .level_definition()
            .unwrap()
            .entity(&imported_worm)
            .unwrap();
        assert_eq!(
            imported_entity.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );
        assert!(
            level_three_base
                .required_capabilities()
                .iter()
                .any(|requirement| {
                    requirement.id.as_str() == WORM_MAX_LIFE_CAPABILITY_ID
                        && requirement.exact_version == 1
                })
        );

        let level_three_workspace = temporary_workspace_path("campaign-imported-worm-max-life");
        let level_three_store = WorkspaceStore::create(
            &level_three_workspace,
            "campaign-imported-worm-max-life",
            level_three_base.clone(),
        )
        .unwrap();
        let level_three_change = ChangeSetBuilder::new(
            "campaign-imported-worm-max-life",
            &level_three_base,
            "raise-one-imported-worm-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(imported_worm, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
        .build()
        .unwrap();
        let level_three_validation = level_three_store
            .validate(&catalog, level_three_change.clone())
            .unwrap();
        assert!(
            level_three_validation.accepted,
            "{:#?}",
            level_three_validation.diagnostics
        );
        level_three_store
            .apply(
                &catalog,
                level_three_change,
                &level_three_validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let level_three_published = level_three_store.active_definition().unwrap();
        let mut imported_session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(level_three_base),
            92,
            Mc2CampaignInputs::new(&level_three_root),
        )
        .unwrap();
        let imported_family = |session: &GameSession<Mc2CampaignBackend>| {
            session.backend().campaign.simulation().entities()
                [usize::from(IMPORTED_ROOT)..=usize::from(IMPORTED_ROOT) + BODY_COUNT]
                .to_vec()
        };
        let damage_imported = |session: &mut GameSession<Mc2CampaignBackend>| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            let child_slot = session
                .backend_mut()
                .campaign
                .simulation_mut()
                .stage_imported_worm_child_mailbox_for_test(IMPORTED_ROOT, 0, attacker, DAMAGE)
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let child =
                session.backend().campaign.simulation().entities()[usize::from(child_slot)].clone();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let root = session.backend().campaign.simulation().entities()
                [usize::from(IMPORTED_ROOT)]
            .clone();
            (child, root)
        };

        let package_imported = imported_family(&imported_session);
        assert!(package_imported.iter().all(|row| {
            (row.max_life, row.life)
                == (
                    PACKAGE_MAX_LIFE.cast_signed(),
                    PACKAGE_MAX_LIFE.cast_signed(),
                )
        }));
        let (package_imported_child, package_imported_root) =
            damage_imported(&mut imported_session);
        assert_eq!(package_imported_child.life, -1_000);
        assert_eq!(package_imported_root.action, 28);

        imported_session
            .reopen(guard(&imported_session), Arc::new(level_three_published))
            .unwrap();
        let imported_authored_reset_hash = imported_session.backend().campaign.state_hash();
        let authored_imported = imported_family(&imported_session);
        assert_eq!(authored_imported.len(), BODY_COUNT + 1);
        assert!(authored_imported.iter().all(|row| {
            (row.max_life, row.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));
        let (authored_imported_child, authored_imported_root) =
            damage_imported(&mut imported_session);
        assert_eq!(authored_imported_child.life, 8_000);
        assert!(authored_imported_root.active && authored_imported_root.action != 28);

        imported_session.reset(guard(&imported_session)).unwrap();
        assert_eq!(
            imported_session.backend().campaign.state_hash(),
            imported_authored_reset_hash
        );
        assert!(imported_family(&imported_session).iter().all(|row| {
            (row.max_life, row.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));

        std::fs::remove_dir_all(&level_one_workspace).unwrap();
        std::fs::remove_dir_all(&level_three_workspace).unwrap();
        // No-Claim: this stages one already-proven Level-1 group-4 constructor
        // and one child mailbox in each real carrier. It proves guarded Worm
        // maximum-life publication, old-session isolation, all sixteen copied
        // dynamic and imported body values, explicit reopen/reset, and ordinary
        // child-damage/root-death consumption. It does not prove organic group
        // progression, every Worm instance, targeting/projectiles, population
        // authoring, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_packages_bind_every_first_three_level_worm_health_descriptor() {
        let catalog = default_catalog().unwrap();
        for (root, expected_worms) in [
            (level_one_descriptor_fixture_path(), 4_usize),
            (descriptor_fixture_path(), 6),
            (level_three_descriptor_fixture_path(), 5),
        ] {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let worms = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind()
                        == sim_definition::level_definition::LevelEntityKind::Creature(
                            CreatureKind::Worm,
                        )
                })
                .collect::<Vec<_>>();
            assert_eq!(worms.len(), expected_worms);
            assert!(worms.iter().all(|entity| {
                entity.creature_health().is_some_and(|health| {
                    health.default_max_life() == 9_000
                        && health.max_life() == 9_000
                        && health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
            }));
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == WORM_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }

        // No-Claim: this is the closed first-three-package Worm descriptor
        // census. The separate causal gate owns one real dynamic and imported
        // child-damage visit; this census does not claim every Worm was
        // constructed, damaged, killed, or observed through a client.
    }

    #[test]
    fn campaign_backend_moves_real_level_two_grouped_trader_before_ordinary_action113_after_reopen()
    {
        const TRADER_RECORD: u16 = 125;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let trader =
            sim_definition::adapter::stable_entity_id("creature.trader.at_57_155").unwrap();
        let package_tile = TilePosition { x: 57, y: 155 };
        let authored_tile = TilePosition { x: 60, y: 156 };
        let package_entity = base.level_definition().unwrap().entity(&trader).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Trader)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-grouped-trader-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-trader-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            83,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-trader-placement",
            &base,
            "move-one-level-two-grouped-trader",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(trader, package_tile, authored_tile)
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

        let construct_group_three = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(3)
                .unwrap();
            let expected_group = (43_u16..=64)
                .chain(std::iter::once(108))
                .chain(125..=151)
                .chain(std::iter::once(439))
                .collect::<Vec<_>>();
            let events = compatibility.dispatch_events();
            assert!(
                events.iter().any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        group: 3,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == expected_group.as_slice()
                )),
                "group-3 Trader activation events: {events:?}"
            );
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == TRADER_RECORD)
                .copied()
                .unwrap()
        };

        let package_trader = construct_group_three(&mut session);
        assert_eq!(
            (
                package_trader.position.x >> 8,
                package_trader.position.y >> 8
            ),
            (package_tile.x, package_tile.y),
            "publication must not mutate the already-open package authority"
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
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == TRADER_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        let authored_trader = construct_group_three(&mut session);
        assert_eq!(
            (
                authored_trader.position.x >> 8,
                authored_trader.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        let source_slot = authored_trader.source_entity_index;
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let visited = compatibility
            .world_objects()
            .authored_class5()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .copied()
            .unwrap();
        assert_eq!(
            visited.source_byte_3e,
            authored_trader.source_byte_3e.wrapping_add(1)
        );
        // The authored Level 2 route puts these Traders into action 119;
        // action 113 starts only after the waypoint and wait stages finish.
        assert_eq!((visited.model, visited.action), (14, 119));
        assert!(visited.active && visited.drawing_enabled);
        assert_eq!(
            compatibility.world_objects().map_chains().tile_of(source_slot),
            u16::from_le_bytes([
                u8::try_from(visited.position.x >> 8).unwrap(),
                u8::try_from(visited.position.y >> 8).unwrap(),
            ])
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        source_slot: actual,
                        kind: crate::native_world::ArenaObjectKind::AuthoredClass5,
                        ..
                    } if *actual == source_slot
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
                    Mc2DispatchEvent::Error {
                        source_slot: actual,
                        ..
                    } if *actual == source_slot
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .is_empty()
        );
        let reset_trader = construct_group_three(&mut session);
        assert_eq!(
            (reset_trader.position.x >> 8, reset_trader.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven Level 2 group-3 boundary
        // and proves one grouped Trader placement crosses guarded publication,
        // old-session isolation, explicit reopen, the real constructor,
        // ordinary routed action-119 scheduling/map membership, and reset. It does
        // not re-prove organic groups 1-3, Trader targeting/combat/death, the
        // other twenty-six placements, Villager placement, save/replay, or
        // Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_level_two_grouped_trader_max_life_before_scripted_route_damage_after_reopen_and_reset()
     {
        const TRADER_RECORD: u16 = 125;
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;
        const DAMAGE: i32 = 1_500;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let trader =
            sim_definition::adapter::stable_entity_id("creature.trader.at_57_155").unwrap();
        let package_entity = base.level_definition().unwrap().entity(&trader).unwrap();
        assert_eq!(
            package_entity.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );

        let workspace_root = temporary_workspace_path("campaign-trader-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-trader-max-life", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            84,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-trader-max-life",
            &base,
            "raise-one-level-two-trader-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(trader, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let construct_group_three = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(3)
                .unwrap();
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == TRADER_RECORD)
                .copied()
                .unwrap()
        };
        let stage_damage = |session: &mut GameSession<Mc2CampaignBackend>, source_slot| {
            assert!(
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .fixture_world_objects_mut()
                    .stage_trader_mailbox_damage_for_test(source_slot, 1, DAMAGE)
            );
        };
        let trader_after_step = |session: &GameSession<Mc2CampaignBackend>, source_slot| {
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .copied()
                .unwrap()
        };

        let package_trader = construct_group_three(&mut session);
        assert_eq!((package_trader.model, package_trader.action), (14, 119));
        assert_eq!(
            (package_trader.max_life, package_trader.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        stage_damage(&mut session, package_trader.source_entity_index);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let package_after = trader_after_step(&session, package_trader.source_entity_index);
        assert_eq!((package_after.life, package_after.action), (-500, 116));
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
        let authored_reset_hash = session.backend().campaign.state_hash();
        let authored_trader = construct_group_three(&mut session);
        assert_eq!(authored_trader.action, package_trader.action);
        assert_eq!(
            (authored_trader.max_life, authored_trader.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        stage_damage(&mut session, authored_trader.source_entity_index);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let authored_after = trader_after_step(&session, authored_trader.source_entity_index);
        assert_eq!((authored_after.life, authored_after.action), (500, 118));

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_trader = construct_group_three(&mut session);
        assert_eq!(
            (reset_trader.max_life, reset_trader.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
    }

    #[test]
    fn campaign_backend_binds_real_level_two_imported_villager_max_life_before_ordinary_damage_after_reopen_and_reset()
     {
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;
        const DAMAGE: i32 = 1_500;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let villager =
            sim_definition::adapter::stable_entity_id("creature.villager.at_121_180").unwrap();
        let package_entity = base.level_definition().unwrap().entity(&villager).unwrap();
        assert_eq!(
            package_entity.creature_health().map(|health| (
                health.default_max_life(),
                health.max_life(),
                health.max_life_access(),
            )),
            Some((
                PACKAGE_MAX_LIFE,
                PACKAGE_MAX_LIFE,
                LevelEntityParameterAccess::SessionReset,
            ))
        );

        let workspace_root = temporary_workspace_path("campaign-villager-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-villager-max-life", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            95,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let source_slot = match session
            .backend()
            .campaign
            .definition()
            .movable_entity_binding(&villager)
            .unwrap()
        {
            crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                initial_source_slot,
                kind: LevelEntityKind::Creature(CreatureKind::Villager),
                ..
            } => *initial_source_slot,
            binding => panic!("Villager has the wrong runtime binding: {binding:?}"),
        };
        let villager_state = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .villagers()
                .iter()
                .find(|state| state.entity_index == source_slot)
                .cloned()
                .unwrap()
        };
        let stage_damage = |session: &mut GameSession<Mc2CampaignBackend>| {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_ordinary_mut()
                .inject_villager_damage(source_slot, DAMAGE, 1)
                .unwrap();
        };

        let change_set = ChangeSetBuilder::new(
            "campaign-villager-max-life",
            &base,
            "raise-one-level-two-villager-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(villager, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let package_state = villager_state(&session);
        assert_eq!(
            (package_state.max_life, package_state.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        stage_damage(&mut session);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let package_after = villager_state(&session);
        assert_eq!(
            (package_after.life, package_after.action),
            (-500, crate::villager::VILLAGER_DEATH_ACTION)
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
        let authored = villager_state(&session);
        assert_eq!(
            (authored.max_life, authored.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        let raw = &session.backend().campaign.simulation().entities()[usize::from(source_slot)];
        assert_eq!((raw.max_life, raw.life), (authored.max_life, authored.life));
        let authored_reset_hash = session.backend().campaign.state_hash();

        stage_damage(&mut session);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let authored_after = villager_state(&session);
        assert_eq!(
            (authored_after.life, authored_after.action),
            (500, crate::villager::VILLAGER_HIT_ACTION)
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = villager_state(&session);
        assert_eq!(reset, authored);
        let raw_reset =
            &session.backend().campaign.simulation().entities()[usize::from(source_slot)];
        assert_eq!(
            (raw_reset.max_life, raw_reset.life),
            (reset.max_life, reset.life)
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 2 Villager maximum-life
        // edit crosses guarded publication, old-session isolation, raw/typed
        // frame-zero synchronization, explicit reopen/reset, and the ordinary
        // damage mailbox. It does not prove organic targeting/building entry,
        // death cleanup/population effects, other Villagers, save/replay, or UI.
    }

    #[test]
    fn campaign_backend_moves_real_level_two_imported_villager_before_ordinary_visit_after_reopen()
    {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let villager =
            sim_definition::adapter::stable_entity_id("creature.villager.at_121_180").unwrap();
        let package_tile = TilePosition { x: 121, y: 180 };
        let authored_tile = TilePosition { x: 130, y: 180 };
        let package_entity = base.level_definition().unwrap().entity(&villager).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Villager)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-imported-villager-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-imported-villager-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            89,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let mut package_occurrences = session
            .backend()
            .campaign
            .simulation()
            .ordinary()
            .villagers()
            .iter()
            .filter(|state| {
                (state.position.x >> 8, state.position.y >> 8) == (package_tile.x, package_tile.y)
            })
            .map(|state| state.entity_index)
            .collect::<Vec<_>>();
        package_occurrences.sort_unstable();
        assert_eq!(package_occurrences.len(), 2);
        let source_slot = package_occurrences[0];
        let villager_bindings = base
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter(|entity| entity.kind() == LevelEntityKind::Creature(CreatureKind::Villager))
            .map(|entity| {
                let crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                    initial_source_slot,
                    kind,
                    ..
                } = session
                    .backend()
                    .campaign
                    .definition()
                    .movable_entity_binding(entity.id())
                    .unwrap()
                else {
                    panic!("semantic Villager must bind one reset-live source slot");
                };
                assert_eq!(*kind, LevelEntityKind::Creature(CreatureKind::Villager));
                *initial_source_slot
            })
            .collect::<Vec<_>>();
        assert_eq!(villager_bindings.len(), 29);
        assert_eq!(
            villager_bindings
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .len(),
            29,
            "duplicate semantic tiles must still bind distinct source occurrences"
        );
        assert!(matches!(
            session
                .backend()
                .campaign
                .definition()
                .movable_entity_binding(&villager),
            Some(crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {
                initial_source_slot,
                kind: LevelEntityKind::Creature(CreatureKind::Villager),
                ..
            }) if *initial_source_slot == source_slot
        ));
        let villager_state = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .backend()
                .campaign
                .simulation()
                .ordinary()
                .villagers()
                .iter()
                .find(|state| state.entity_index == source_slot)
                .cloned()
                .unwrap()
        };
        let package_state = villager_state(&session);
        assert_eq!(
            (package_state.position.x >> 8, package_state.position.y >> 8),
            (package_tile.x, package_tile.y)
        );

        let change_set = ChangeSetBuilder::new(
            "campaign-imported-villager-placement",
            &base,
            "move-one-level-two-imported-villager",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(villager, package_tile, authored_tile)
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
        assert_eq!(villager_state(&session), package_state);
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
        let authored = villager_state(&session);
        assert_eq!(
            (authored.position.x >> 8, authored.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );
        assert_eq!(authored.entity_index, source_slot);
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
        let visited = villager_state(&session);
        assert_eq!(visited.phase, authored.phase.wrapping_add(1));
        assert!(
            (visited.position.x >> 8).abs_diff(authored_tile.x) <= 1,
            "ordinary Villager movement must start from the authored tile: {visited:?}"
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::Villager {
                        source_slot: actual,
                        ..
                    } if *actual == source_slot
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = villager_state(&session);
        assert_eq!(reset, authored);
        assert_eq!(
            session.backend().campaign.simulation().entities()[usize::from(source_slot)].position,
            authored.position
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 2 Villager crosses
        // guarded publication, old-session isolation, the exact private
        // source-record binding, raw/typed/map synchronization, explicit
        // reopen, one ordinary Villager visit, and reset. It does not prove
        // the other fifty-six placements, organic targeting/building entry,
        // combat/death, population changes, save/replay, or Unity presentation.
    }
