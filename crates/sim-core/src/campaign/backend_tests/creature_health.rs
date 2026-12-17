

    #[test]
    fn campaign_backend_moves_real_grouped_firefly_before_ordinary_creature_visit_after_reopen() {
        const FIREFLY_RECORD: u16 = 134;
        const GROUP_SIX_ROWS: &[u16] = &[108, 134, 135, 154, 189, 193];

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let firefly =
            sim_definition::adapter::stable_entity_id("creature.firefly.at_213_125").unwrap();
        let package_tile = TilePosition { x: 213, y: 125 };
        let authored_tile = TilePosition { x: 220, y: 126 };
        let package_entity = base.level_definition().unwrap().entity(&firefly).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Firefly)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-grouped-firefly-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-grouped-firefly-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            77,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-grouped-firefly-placement",
            &base,
            "move-level-one-grouped-firefly",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(firefly.clone(), package_tile, authored_tile)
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

        let construct_group_six = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(6)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 6,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_SIX_ROWS
            )));
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == FIREFLY_RECORD)
                .copied()
                .unwrap()
        };

        let package_firefly = construct_group_six(&mut session);
        assert_eq!(
            (
                package_firefly.position.x >> 8,
                package_firefly.position.y >> 8
            ),
            (package_tile.x, package_tile.y),
            "publication must not mutate an already-open session"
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
                .find(|feature| feature.index == FIREFLY_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        let authored_firefly = construct_group_six(&mut session);
        assert_eq!(
            (
                authored_firefly.position.x >> 8,
                authored_firefly.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        assert_ne!(
            (
                authored_firefly.position.x >> 8,
                authored_firefly.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );
        let source_slot = authored_firefly.source_entity_index;
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .map_chains()
                .is_linked(source_slot)
        );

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
            authored_firefly.source_byte_3e.wrapping_add(1)
        );
        assert_ne!(visited.position, authored_firefly.position);
        assert!(visited.active && visited.drawing_enabled);
        assert!(compatibility.world_objects().map_chains().is_linked(source_slot));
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
        let reset = session.backend().campaign.simulation();
        assert!(reset.world_objects().authored_class5().is_empty());
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == FIREFLY_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let reset_firefly = construct_group_six(&mut session);
        assert_eq!(
            (reset_firefly.position.x >> 8, reset_firefly.position.y >> 8),
            (authored_tile.x, authored_tile.y)
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven Level 1 group-6 boundary to
        // prove that one grouped complete-lifecycle creature placement crosses
        // guarded publication, explicit reopen, ordinary Firefly movement/map
        // consumption, and reset. It does not re-prove creature combat/death,
        // each family's distinct callback, organic prior objectives, reset-live
        // Skeleton placement, unsupported creature families, save/replay, or
        // Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_real_firefly_max_life_before_damage_after_reopen_and_reset() {
        const FIREFLY_RECORD: u16 = 134;
        const GROUP_SIX_ROWS: &[u16] = &[108, 134, 135, 154, 189, 193];
        const PACKAGE_MAX_LIFE: u32 = 600;
        const AUTHORED_MAX_LIFE: u32 = 1_200;

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let firefly =
            sim_definition::adapter::stable_entity_id("creature.firefly.at_213_125").unwrap();
        let target = base.level_definition().unwrap().entity(&firefly).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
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
        assert_eq!(
            base.level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.creature_health().is_some()
                        && entity.kind()
                            == sim_definition::level_definition::LevelEntityKind::Creature(
                                CreatureKind::Firefly,
                            )
                })
                .count(),
            6,
            "all package-present Fireflies share this bound constructor parameter"
        );
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == FIREFLY_MAX_LIFE_CAPABILITY_ID
                && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-firefly-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-firefly-max-life", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            78,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-firefly-max-life",
            &base,
            "raise-one-level-one-firefly-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(firefly.clone(), PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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
                .entity(&firefly)
                .and_then(|entity| entity.creature_health())
                .map(|health| (health.default_max_life(), health.max_life())),
            Some((PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE))
        );

        let construct_group_six = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(6)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 6,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_SIX_ROWS
            )));
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == FIREFLY_RECORD)
                .copied()
                .unwrap()
        };
        let apply_two_impacts = |session: &mut GameSession<Mc2CampaignBackend>, source_slot| {
            let (position, attacker) = {
                let compatibility = session.backend().campaign.simulation();
                let source = compatibility
                    .world_objects()
                    .authored_class5()
                    .iter()
                    .find(|source| source.source_entity_index == source_slot)
                    .unwrap();
                (source.position, compatibility.state.entity_index)
            };
            for _ in 0..2 {
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .apply_fireball_impact_to_firefly_for_test(position, attacker, 500);
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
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

        let package_firefly = construct_group_six(&mut session);
        assert_eq!(
            (package_firefly.max_life, package_firefly.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            ),
            "publication must not mutate the already-open package authority"
        );
        let package_after_damage =
            apply_two_impacts(&mut session, package_firefly.source_entity_index);
        assert_eq!(package_after_damage.life, -400);
        assert_eq!(package_after_damage.action, 156);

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
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let authored_firefly = construct_group_six(&mut session);
        assert_eq!(
            (authored_firefly.max_life, authored_firefly.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed(),
            )
        );
        let authored_after_damage =
            apply_two_impacts(&mut session, authored_firefly.source_entity_index);
        assert_eq!(authored_after_damage.life, 200);
        assert!(authored_after_damage.active && authored_after_damage.drawing_enabled);
        assert!(!matches!(authored_after_damage.action, 156 | 157));

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let reset_firefly = construct_group_six(&mut session);
        assert_eq!(
            (reset_firefly.max_life, reset_firefly.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed(),
            )
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven Level 1 group-6 producer
        // and two source-sized Fireball impacts. It proves guarded per-instance
        // Firefly maximum-life publication, old-session isolation, explicit
        // reopen/reset construction, and the ordinary damage/pre-kill branch.
        // It does not author the other five Fireflies in this transaction,
        // other creature families or parameters, organic objective progression,
        // projectile travel/impact production, save/replay, or Unity UI.
    }

    #[test]
    fn campaign_backend_binds_real_archer_max_life_before_mailbox_damage_after_reopen_and_reset() {
        const ARCHER_RECORD: u16 = 101;
        const GROUP_THREE_ROWS: &[u16] = &[101, 102, 103, 106, 109, 153];
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;
        const DAMAGE: i32 = 1_100;

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let archer =
            sim_definition::adapter::stable_entity_id("creature.archer.at_202_209").unwrap();
        let target = base.level_definition().unwrap().entity(&archer).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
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
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == ARCHER_MAX_LIFE_CAPABILITY_ID
                && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-archer-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-archer-max-life", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            79,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-archer-max-life",
            &base,
            "raise-one-level-one-archer-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(archer.clone(), PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 3,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_THREE_ROWS
            )));
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == ARCHER_RECORD)
                .copied()
                .unwrap()
        };
        let apply_mailbox_damage = |session: &mut GameSession<Mc2CampaignBackend>, source_slot| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            assert!(
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .fixture_world_objects_mut()
                    .stage_archer_mailbox_damage_for_test(source_slot, attacker, DAMAGE)
            );
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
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

        let package_archer = construct_group_three(&mut session);
        assert_eq!(
            (package_archer.max_life, package_archer.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            ),
            "publication must not mutate the already-open package authority"
        );
        let package_after_damage =
            apply_mailbox_damage(&mut session, package_archer.source_entity_index);
        assert_eq!(package_after_damage.life, -100);
        assert_eq!(
            package_after_damage.action,
            crate::native_world::creatures::archer::ARCHER_ACTION_HIT
        );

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
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let authored_archer = construct_group_three(&mut session);
        assert_eq!(
            (authored_archer.max_life, authored_archer.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        let authored_after_damage =
            apply_mailbox_damage(&mut session, authored_archer.source_entity_index);
        assert_eq!(authored_after_damage.life, 900);
        assert!(authored_after_damage.active && authored_after_damage.drawing_enabled);
        assert_ne!(
            authored_after_damage.action,
            crate::native_world::creatures::archer::ARCHER_ACTION_HIT
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let reset_archer = construct_group_three(&mut session);
        assert_eq!(
            (reset_archer.max_life, reset_archer.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven Level 1 group-3 producer
        // and one source mailbox hit. It proves guarded per-instance Archer
        // maximum-life publication, old-session isolation, explicit
        // reopen/reset construction, and the ordinary damage/hit branch. It
        // does not author the other package Archers in this transaction,
        // Archer targeting/children or organic combat, other creature
        // families or parameters, save/replay, or Unity UI.
    }

    #[test]
    fn campaign_packages_bind_every_first_three_level_archer_health_descriptor() {
        let catalog = default_catalog().unwrap();
        for (root, expected_archers) in [
            (level_one_descriptor_fixture_path(), 4_usize),
            (descriptor_fixture_path(), 4),
            (level_three_descriptor_fixture_path(), 18),
        ] {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let archers = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind()
                        == sim_definition::level_definition::LevelEntityKind::Creature(
                            CreatureKind::Archer,
                        )
                })
                .collect::<Vec<_>>();
            assert_eq!(archers.len(), expected_archers);
            assert!(archers.iter().all(|entity| {
                entity.creature_health().is_some_and(|health| {
                    health.default_max_life() == 1_000
                        && health.max_life() == 1_000
                        && health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
            }));
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == ARCHER_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }

        // No-Claim: this is the closed first-three-package Archer descriptor
        // census. The separate causal gate owns one real constructor and
        // damage visit; this census does not claim all Archer instances were
        // constructed, damaged, killed, or observed through a client.
    }

    #[test]
    fn campaign_level_two_group_twenty_constructs_authored_archer_health_after_reopen_and_reset() {
        const ARCHER_RECORD: u16 = 232;
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let archer =
            sim_definition::adapter::stable_entity_id("creature.archer.at_150_144").unwrap();
        let workspace_root = temporary_workspace_path("campaign-level-two-archer-max-life");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-level-two-archer-max-life",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            80,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-level-two-archer-max-life",
            &base,
            "raise-one-level-two-archer-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(archer, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let construct_group_twenty = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(20)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 20, .. }
            )));
            compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == ARCHER_RECORD)
                .copied()
                .unwrap()
        };

        let package_archer = construct_group_twenty(&mut session);
        assert_eq!(
            (package_archer.max_life, package_archer.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let authored_archer = construct_group_twenty(&mut session);
        assert_eq!(
            (authored_archer.max_life, authored_archer.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let reset_archer = construct_group_twenty(&mut session);
        assert_eq!(
            (reset_archer.max_life, reset_archer.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves only the distinct real Level 2 group-20
        // producer consumes the same immutable Archer health binding after
        // reopen/reset. The Level 1 causal gate owns ordinary mailbox damage;
        // this test does not duplicate it or claim organic group activation,
        // Archer targeting/children, death, save/replay, or clients.
    }

    #[test]
    fn campaign_backend_binds_real_dragon_root_and_body_max_life_before_body_damage_after_reopen_and_reset()
     {
        const DRAGON_RECORD: u16 = 141;
        const GROUP_ONE_ROWS: &[u16] = &[141, 142];
        const PACKAGE_MAX_LIFE: u32 = 4_000;
        const AUTHORED_MAX_LIFE: u32 = 8_000;
        const DAMAGE: i32 = 4_500;

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let dragon =
            sim_definition::adapter::stable_entity_id("creature.dragon.at_79_143").unwrap();
        let target = base.level_definition().unwrap().entity(&dragon).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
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
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == DRAGON_MAX_LIFE_CAPABILITY_ID
                && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-dragon-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-dragon-max-life", base.clone())
                .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            81,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-dragon-max-life",
            &base,
            "raise-one-level-three-dragon-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(dragon, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let construct_group_one = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(1)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 1,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_ONE_ROWS
            )));
            let root = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .find(|source| source.authored_index == DRAGON_RECORD)
                .copied()
                .unwrap();
            let parts = compatibility
                .world_objects()
                .authored_dragon_parts()
                .iter()
                .filter(|part| part.entity_id == root.source_entity_index)
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(parts.len(), 16);
            (root, parts)
        };
        let apply_body_damage = |session: &mut GameSession<Mc2CampaignBackend>, body_slot| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            assert!(
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .fixture_world_objects_mut()
                    .stage_dragon_mailbox_damage_for_test(body_slot, attacker, DAMAGE)
            );
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_dragon_parts()
                .iter()
                .find(|part| part.source_entity_index == body_slot)
                .copied()
                .unwrap()
        };

        let (package_dragon, package_parts) = construct_group_one(&mut session);
        assert_eq!(
            (package_dragon.max_life, package_dragon.life),
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        assert!(package_parts.iter().all(|part| {
            (part.max_life, part.life)
                == (
                    PACKAGE_MAX_LIFE.cast_signed(),
                    PACKAGE_MAX_LIFE.cast_signed(),
                )
        }));
        let package_after_damage =
            apply_body_damage(&mut session, package_parts[0].source_entity_index);
        assert_eq!(package_after_damage.life, -500);

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let (authored_dragon, authored_parts) = construct_group_one(&mut session);
        assert_eq!(
            (authored_dragon.max_life, authored_dragon.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        assert!(authored_parts.iter().all(|part| {
            (part.max_life, part.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));
        let authored_after_damage =
            apply_body_damage(&mut session, authored_parts[0].source_entity_index);
        assert_eq!(authored_after_damage.life, 3_500);

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let (reset_dragon, reset_parts) = construct_group_one(&mut session);
        assert_eq!(
            (reset_dragon.max_life, reset_dragon.life),
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        assert!(reset_parts.iter().all(|part| {
            (part.max_life, part.life)
                == (
                    AUTHORED_MAX_LIFE.cast_signed(),
                    AUTHORED_MAX_LIFE.cast_signed(),
                )
        }));

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven real Level 3 group-1
        // producer and one body mailbox hit. It proves guarded per-instance
        // Dragon maximum-life publication, old-session isolation, all sixteen
        // source-copied body carriers, explicit reopen/reset construction, and
        // one ordinary body damage visit. It does not prove organic objective
        // progression, Dragon targeting/combat/death, body motion/fireballs,
        // other Dragon instances or creature families, save/replay, or clients.
    }

    #[test]
    fn campaign_packages_bind_only_level_three_dragons_to_the_health_capability() {
        let catalog = default_catalog().unwrap();
        for (root, expected_dragons) in [
            (level_one_descriptor_fixture_path(), 0_usize),
            (descriptor_fixture_path(), 0),
            (level_three_descriptor_fixture_path(), 5),
        ] {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let dragons = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind()
                        == sim_definition::level_definition::LevelEntityKind::Creature(
                            CreatureKind::Dragon,
                        )
                })
                .collect::<Vec<_>>();
            assert_eq!(dragons.len(), expected_dragons);
            assert!(dragons.iter().all(|entity| {
                entity.creature_health().is_some_and(|health| {
                    health.default_max_life() == 4_000
                        && health.max_life() == 4_000
                        && health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
            }));
            assert_eq!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == DRAGON_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    }),
                expected_dragons > 0
            );
        }

        // No-Claim: this is only the closed first-three-package Dragon
        // descriptor/capability census. The separate causal gate owns one
        // real root/body construction and one ordinary body damage visit.
    }

    #[test]
    fn campaign_backend_binds_real_bee_max_life_before_mailbox_damage_after_reopen_and_reset() {
        const BEE_RECORD: u16 = 229;
        const GROUP_TWENTY_ONE_ROWS: &[u16] = &[229, 230, 231];
        const PACKAGE_MAX_LIFE: u32 = 3_000;
        const AUTHORED_MAX_LIFE: u32 = 40_000;
        const DAMAGE: i32 = 3_500;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let bee = sim_definition::adapter::stable_entity_id("creature.bee.at_97_17").unwrap();
        let target = base.level_definition().unwrap().entity(&bee).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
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
        let descriptor = base
            .level_creature_max_life_descriptor(
                &sim_definition::SemanticId::parse("creature.bee.at_97_17.max_life").unwrap(),
            )
            .unwrap();
        assert_eq!(
            (descriptor.minimum, descriptor.maximum),
            (Some(1), Some(i64::from(i32::MAX)))
        );
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == BEE_MAX_LIFE_CAPABILITY_ID && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-bee-max-life");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-bee-max-life", base.clone()).unwrap();
        let before_rejection = store.state_bytes().unwrap();
        let out_of_range = ChangeSetBuilder::new(
            "campaign-bee-max-life",
            &base,
            "reject-source-width-bee-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(bee.clone(), PACKAGE_MAX_LIFE, i32::MAX as u32 + 1)
        .build()
        .unwrap();
        let rejection = store.validate(&catalog, out_of_range).unwrap();
        assert!(!rejection.accepted);
        assert_eq!(rejection.diagnostics[0].code, "OUT_OF_RANGE");
        assert_eq!(store.state_bytes().unwrap(), before_rejection);
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            83,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-bee-max-life",
            &base,
            "raise-one-level-two-bee-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(bee, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let construct_group_twenty_one = |session: &mut GameSession<Mc2CampaignBackend>| {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(21)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    group: 21,
                    authored_indices,
                    ..
                } if authored_indices.as_ref() == GROUP_TWENTY_ONE_ROWS
            )));
            compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|source| source.authored_index() == Some(BEE_RECORD))
                .copied()
                .unwrap()
        };
        let apply_damage = |session: &mut GameSession<Mc2CampaignBackend>, source_slot| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            assert!(
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .fixture_world_objects_mut()
                    .stage_bee_mailbox_damage_for_test(source_slot, attacker, DAMAGE)
            );
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .copied()
                .unwrap()
        };
        let drive_to_action_seventeen = |session: &mut GameSession<Mc2CampaignBackend>,
                                         source_slot| {
            for _ in 0..160 {
                let source = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .find(|source| source.source_entity_index == source_slot)
                    .copied()
                    .unwrap();
                if source.action == 17 {
                    return source;
                }
                assert!(!matches!(source.action, 20 | 21));
                let player_position = if source.action == 23 {
                    let mut position = source.position;
                    crate::move_entity(&mut position, source.yaw, 0, 1_000);
                    position.z = source.position.z;
                    position
                } else {
                    crate::Position {
                        x: source.position.x.wrapping_add(20_000),
                        y: source.position.y.wrapping_add(20_000),
                        z: source.position.z,
                    }
                };
                let player = session.backend().campaign.simulation().state.entity_index;
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .set_entity_position(player, player_position)
                    .unwrap();
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            panic!("production Bee did not return to action 17")
        };

        let package_bee = construct_group_twenty_one(&mut session);
        assert_eq!(
            (
                package_bee.max_life,
                package_bee.life,
                package_bee.mana,
                package_bee.action
            ),
            (3_000, 3_000, 1_500, 23)
        );
        let package_bee = drive_to_action_seventeen(&mut session, package_bee.source_entity_index);
        let package_after_damage = apply_damage(&mut session, package_bee.source_entity_index);
        assert_eq!(
            (package_after_damage.life, package_after_damage.action),
            (-500, 20)
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let authored_bee = construct_group_twenty_one(&mut session);
        assert_eq!(
            (
                authored_bee.max_life,
                authored_bee.life,
                authored_bee.mana,
                authored_bee.action
            ),
            (40_000, 40_000, 20_000, 23)
        );
        let authored_bee =
            drive_to_action_seventeen(&mut session, authored_bee.source_entity_index);
        let authored_after_damage = apply_damage(&mut session, authored_bee.source_entity_index);
        assert_eq!(
            (authored_after_damage.life, authored_after_damage.action),
            (36_500, 18)
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let reset_bee = construct_group_twenty_one(&mut session);
        assert_eq!(
            (
                reset_bee.max_life,
                reset_bee.life,
                reset_bee.mana,
                reset_bee.action
            ),
            (40_000, 40_000, 20_000, 23)
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven real Level 2 group-21
        // producer and one action-17 mailbox hit. It proves guarded
        // per-instance Bee maximum-life publication, old-session isolation,
        // the source-derived half-life mana carrier, explicit reopen/reset
        // construction, and one ordinary damage visit. It does not prove
        // organic objective progression, Bee targeting/combat/death, Morph
        // Bees, other Bee instances or creature families, save/replay, or clients.
    }

    #[test]
    fn campaign_packages_bind_only_level_two_and_three_bees_to_the_health_capability() {
        let catalog = default_catalog().unwrap();
        for (root, expected_bees) in [
            (level_one_descriptor_fixture_path(), 0_usize),
            (descriptor_fixture_path(), 12),
            (level_three_descriptor_fixture_path(), 6),
        ] {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let bees = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind()
                        == sim_definition::level_definition::LevelEntityKind::Creature(
                            CreatureKind::Bee,
                        )
                })
                .collect::<Vec<_>>();
            assert_eq!(bees.len(), expected_bees);
            assert!(bees.iter().all(|entity| {
                entity.creature_health().is_some_and(|health| {
                    health.default_max_life() == 3_000
                        && health.max_life() == 3_000
                        && health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
            }));
            assert_eq!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == BEE_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    }),
                expected_bees > 0
            );
        }

        // No-Claim: this is only the closed first-three-package Bee
        // descriptor/capability census. The separate causal gate owns one
        // real construction and ordinary damage visit.
    }

    #[test]
    fn campaign_backend_binds_real_level_three_reset_skeleton_max_life_before_ordinary_damage_after_reopen_and_reset()
     {
        const SKELETON_SLOT: u16 = 93;
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;
        const DAMAGE: u16 = 1_500;

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let skeleton =
            sim_definition::adapter::stable_entity_id("creature.skeleton.at_75_140").unwrap();
        let target = base.level_definition().unwrap().entity(&skeleton).unwrap();
        assert_eq!(
            target.creature_health().map(|health| (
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
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == SKELETON_MAX_LIFE_CAPABILITY_ID
                && requirement.exact_version == 1
        }));

        let workspace_root = temporary_workspace_path("campaign-reset-skeleton-max-life");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-reset-skeleton-max-life",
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
        let change_set = ChangeSetBuilder::new(
            "campaign-reset-skeleton-max-life",
            &base,
            "raise-one-level-three-reset-skeleton-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(skeleton, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let assert_health = |session: &GameSession<Mc2CampaignBackend>, expected: i32| {
            let source = &session
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .entities[usize::from(SKELETON_SLOT)];
            assert_eq!((source.class, source.model), (5, 9));
            assert_eq!((source.max_life, source.life), (expected, expected));
            assert_eq!(
                i32::from_le_bytes(source.record_bytes()[8..12].try_into().unwrap()),
                expected
            );
            assert_eq!(
                i32::from_le_bytes(source.record_bytes()[12..16].try_into().unwrap()),
                expected
            );
        };
        let drive_to_damage_visit = |session: &mut GameSession<Mc2CampaignBackend>| {
            for _ in 0..24 {
                let action = session
                    .backend()
                    .campaign
                    .simulation()
                    .session
                    .state
                    .live
                    .arena
                    .entities[usize::from(SKELETON_SLOT)]
                .action;
                if action == 79 {
                    return;
                }
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            panic!("real reset Skeleton did not reach its damage-consuming action")
        };
        let apply_damage = |session: &mut GameSession<Mc2CampaignBackend>| {
            let attacker = session.backend().campaign.simulation().state.entity_index;
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .stage_imported_skeleton_fireball_damage_for_test(SKELETON_SLOT, attacker, DAMAGE)
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            session
                .backend()
                .campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .entities[usize::from(SKELETON_SLOT)]
            .clone()
        };

        assert_health(&session, PACKAGE_MAX_LIFE.cast_signed());
        drive_to_damage_visit(&mut session);
        let package_after_damage = apply_damage(&mut session);
        assert_eq!(
            (package_after_damage.life, package_after_damage.action),
            (-500, 76)
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        assert_health(&session, AUTHORED_MAX_LIFE.cast_signed());
        drive_to_damage_visit(&mut session);
        let authored_after_damage = apply_damage(&mut session);
        assert_eq!(
            (authored_after_damage.life, authored_after_damage.action),
            (500, 74)
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        assert_health(&session, AUTHORED_MAX_LIFE.cast_signed());

        let carried = (vec![SpellKind::Fireball], Some(SpellKind::Fireball));
        assert_ne!(
            session.backend().semantic_spell_state_for_test().unwrap(),
            carried
        );
        session
            .backend_mut()
            .install_semantic_spell_carry_for_test(carried.0.clone(), carried.1)
            .unwrap();
        assert_eq!(
            session.backend().semantic_spell_state_for_test().unwrap(),
            carried
        );
        assert_health(&session, AUTHORED_MAX_LIFE.cast_signed());

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages one already-arrived Fireball pulse at the
        // separately proven real Level 3 reset Skeleton. It proves guarded
        // per-instance maximum-life publication, old-session isolation,
        // typed/raw frame-zero binding, explicit reopen/reset, and one
        // ordinary model-9 damage visit. It does not prove organic projectile
        // travel, later death outputs/reclaim/objective completion, other
        // Skeleton instances, save/replay, or clients.
    }

    #[test]
    fn campaign_backend_binds_real_level_two_authored_skeleton_max_life_at_group_twenty_two_after_reopen_and_reset()
     {
        const SKELETON_RECORD: u16 = 239;
        const GROUP_TWENTY_TWO_ROWS: &[u16] = &[238, 239, 240, 241, 242, 243, 245];
        const PACKAGE_MAX_LIFE: u32 = 1_000;
        const AUTHORED_MAX_LIFE: u32 = 2_000;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let skeleton =
            sim_definition::adapter::stable_entity_id("creature.skeleton.at_140_220").unwrap();
        let workspace_root = temporary_workspace_path("campaign-authored-skeleton-max-life");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-authored-skeleton-max-life",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            91,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-authored-skeleton-max-life",
            &base,
            "raise-one-level-two-authored-skeleton-max-life",
            RequestedTiming::SessionReset,
        )
        .set_entity_max_life_from(skeleton, PACKAGE_MAX_LIFE, AUTHORED_MAX_LIFE)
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

        let construct_group_twenty_two = |session: &mut GameSession<Mc2CampaignBackend>| {
            use crate::campaign::source_arena::CreatureRootOrigin;

            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(22)
                .unwrap();
            assert!(compatibility.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 22, .. }
            )));
            // Model9 promotion transfers the real generation into the raw
            // arena; the other authored family remains in the typed carrier.
            let mut rows = compatibility
                .world_objects()
                .authored_class5()
                .iter()
                .map(|source| source.authored_index)
                .collect::<Vec<_>>();
            let census = compatibility.creature_runtime_census();
            let mut target = None;
            for identity in census.roots_of_kind(crate::level_definition::CreatureKind::Skeleton) {
                let CreatureRootOrigin::AuthoredRecord { authored_record } = identity.origin else {
                    continue;
                };
                if !GROUP_TWENTY_TWO_ROWS.contains(&authored_record) {
                    continue;
                }
                assert_eq!(
                    compatibility
                        .source_arena()
                        .handle(identity.handle.source_slot),
                    Some(identity.handle)
                );
                let source = &compatibility.source_arena().entities
                    [usize::from(identity.handle.source_slot)];
                assert_eq!((source.class, source.model), (5, 9));
                assert!(identity.living && source.active && !source.drawing_disabled());
                rows.push(authored_record);
                if authored_record == SKELETON_RECORD {
                    assert!(
                        target.is_none(),
                        "record239 must have exactly one current generation"
                    );
                    assert_eq!(
                        i32::from_le_bytes(source.record_bytes()[8..12].try_into().unwrap()),
                        source.max_life
                    );
                    assert_eq!(
                        i32::from_le_bytes(source.record_bytes()[12..16].try_into().unwrap()),
                        source.life
                    );
                    target = Some((source.max_life, source.life));
                }
            }
            rows.sort_unstable();
            assert_eq!(rows, GROUP_TWENTY_TWO_ROWS);
            target.expect("real authored Skeleton239 with its current generation")
        };

        let package_skeleton = construct_group_twenty_two(&mut session);
        assert_eq!(
            package_skeleton,
            (
                PACKAGE_MAX_LIFE.cast_signed(),
                PACKAGE_MAX_LIFE.cast_signed()
            )
        );
        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let authored_skeleton = construct_group_twenty_two(&mut session);
        assert_eq!(
            authored_skeleton,
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );
        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        let reset_skeleton = construct_group_twenty_two(&mut session);
        assert_eq!(
            reset_skeleton,
            (
                AUTHORED_MAX_LIFE.cast_signed(),
                AUTHORED_MAX_LIFE.cast_signed()
            )
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this stages the already-proven real Level 2 group-22
        // producer and proves its authored Skeleton constructor consumes the
        // same immutable health binding after reopen/reset. The Level 3 gate
        // owns ordinary damage; this test does not duplicate combat/death,
        // organic objective progression, save/replay, or clients.
    }

    #[test]
    fn campaign_packages_bind_only_level_two_and_three_skeletons_to_the_health_capability() {
        let catalog = default_catalog().unwrap();
        for (root, expected_skeletons) in [
            (level_one_descriptor_fixture_path(), 0_usize),
            (descriptor_fixture_path(), 6),
            (level_three_descriptor_fixture_path(), 11),
        ] {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let skeletons = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind()
                        == sim_definition::level_definition::LevelEntityKind::Creature(
                            CreatureKind::Skeleton,
                        )
                })
                .collect::<Vec<_>>();
            assert_eq!(skeletons.len(), expected_skeletons);
            assert!(skeletons.iter().all(|entity| {
                entity.creature_health().is_some_and(|health| {
                    health.default_max_life() == 1_000
                        && health.max_life() == 1_000
                        && health.max_life_access() == LevelEntityParameterAccess::SessionReset
                })
            }));
            assert_eq!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == SKELETON_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    }),
                expected_skeletons > 0
            );
        }

        // No-Claim: this is only the closed first-three-package Skeleton
        // descriptor/capability census. The two focused production gates own
        // the distinct authored constructor and reset-live damage consumers.
    }

    #[test]
    fn campaign_backend_moves_real_level_three_reset_skeleton_before_ordinary_model9_visit_after_reopen()
     {
        const SKELETON_SLOT: u16 = 93;

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let skeleton =
            sim_definition::adapter::stable_entity_id("creature.skeleton.at_75_140").unwrap();
        let package_tile = TilePosition { x: 75, y: 140 };
        let authored_tile = TilePosition { x: 90, y: 150 };
        let package_entity = base.level_definition().unwrap().entity(&skeleton).unwrap();
        assert_eq!(
            package_entity.kind(),
            LevelEntityKind::Creature(CreatureKind::Skeleton)
        );
        assert_eq!(package_entity.position(), package_tile);
        assert!(package_entity.activation_group().is_none());
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-reset-skeleton-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-reset-skeleton-placement",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            79,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let package_source =
            session.backend().campaign.simulation().entities()[usize::from(SKELETON_SLOT)].clone();
        assert_eq!(
            (
                package_source.class,
                package_source.model,
                package_source.action
            ),
            (5, 9, 72)
        );
        assert_eq!(
            (
                package_source.position.x >> 8,
                package_source.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );

        let change_set = ChangeSetBuilder::new(
            "campaign-reset-skeleton-placement",
            &base,
            "move-level-three-reset-skeleton",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(skeleton.clone(), package_tile, authored_tile)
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
            session.backend().campaign.simulation().entities()[usize::from(SKELETON_SLOT)].position,
            package_source.position,
            "publication must not mutate the already-open package authority"
        );

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let authored_position = crate::Position {
            x: (authored_tile.x << 8) | (package_source.position.x & 0xff),
            y: (authored_tile.y << 8) | (package_source.position.y & 0xff),
            z: package_source.position.z,
        };
        let authored_reset_hash = session.backend().campaign.state_hash();
        {
            let compatibility = session.backend().campaign.simulation();
            let source = &compatibility.entities()[usize::from(SKELETON_SLOT)];
            assert_eq!(source.position, authored_position);
            assert_eq!((source.class, source.model, source.action), (5, 9, 72));
            assert_eq!(
                compatibility
                    .session
                    .state
                    .live
                    .arena
                    .map_chains()
                    .tile_of(SKELETON_SLOT),
                u16::from_le_bytes([authored_tile.x as u8, authored_tile.y as u8])
            );
        }

        for _ in 0..24 {
            if session.backend().campaign.simulation().entities()[usize::from(SKELETON_SLOT)].action
                == 79
            {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let movement_start =
            session.backend().campaign.simulation().entities()[usize::from(SKELETON_SLOT)].clone();
        assert_eq!(
            movement_start.action, 79,
            "the real reset Skeleton must reach its ordinary movement callback"
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let moved = &compatibility.entities()[usize::from(SKELETON_SLOT)];
        assert_eq!((moved.class, moved.model), (5, 9));
        assert!(moved.active && !moved.drawing_disabled());
        assert_ne!(moved.position, movement_start.position);
        assert_eq!(moved.phase, movement_start.phase.wrapping_add(1));
        assert!(
            compatibility
                .session
                .state
                .live
                .arena
                .map_chains()
                .is_linked(SKELETON_SLOT)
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
                        source_slot: SKELETON_SLOT,
                        ..
                    }
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = &session.backend().campaign.simulation().entities()[usize::from(SKELETON_SLOT)];
        assert_eq!(reset.position, authored_position);
        assert_eq!((reset.class, reset.model, reset.action), (5, 9, 72));

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves one reset-live Level 3 complete-lifecycle
        // Skeleton placement crosses guarded publication, explicit reopen,
        // its ordinary model-9 movement/map-chain consumer, and reset. It does
        // not re-prove Skeleton combat/death/objective cleanup, grouped creature
        // construction, Goat/Worm/Villager/Trader placement, save/replay, or
        // Unity presentation.
    }
#[test]
fn fixed_campaign_classes_bind_captured_and_grouped_creatures() {
    use crate::campaign::spec::Mc2EntityRuntimeBinding;
    use crate::game_session::{ActorPageRequest, MAX_ACTOR_PAGE_SIZE};
    use crate::presentation::campaign_sprites::CampaignSprites;
    use sha2::{Digest, Sha256};
    use sim_definition::{
        DefinitionOperation as Op,
        authored_class::{AuthoredCreatureClass, AuthoredCreatureProperties, AuthoredGroundCreatureProperties},
        authored_world::{AuthoredAssetKind, ImportedAuthoredAsset},
    };

    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7",
    );
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&package, &catalog).unwrap();
    let directory = temporary_workspace_path("level7-creature-classes");
    let limits = crate::campaign::hosted_placement_limits(&package, &base).unwrap();
    let store = WorkspaceStore::create_with_hosted_placement_limits(
        &directory, "level7-creature-classes", base.clone(), limits,
    ).unwrap();
    let id = |value| SemanticId::parse(value).unwrap();
    let builder = sim_definition::adapter::stable_entity_id("creature.builder.at_66_196").unwrap();
    let spider = sim_definition::adapter::stable_entity_id("creature.spider.at_115_204").unwrap();
    let hosted = sim_definition::adapter::stable_entity_id("creature.spider.hosted").unwrap();
    let builder_class = id("class.bastion_builder");
    let spider_class = id("class.cave_spider");
    let slot = id("presentation.class.cave_spider.sprite");
    let asset = id("custom.cave_spider.sprite");
    let bytes = serde_json::to_vec(&serde_json::json!({
        "schema": sim_definition::INDEXED_SPRITE_SCHEMA,
        "kind": "indexed_sprite",
        "runtime_format": "indexed8-rgba8/v1",
        "width": 2, "height": 2, "frame_count": 1,
        "palette_rgba8": [0, 0, 0, 0, 10, 150, 200, 255],
        "color_contract": "srgb-straight-alpha-rgba8",
        "frame_duration_ms": 0, "origin": "center", "coordinates": "x_right_y_down",
        "dependencies": [],
        "budgets": {"max_bytes": 2048, "max_frames": 1, "max_palette_colors": 2, "max_pixels": 4},
        "indices": [0, 1, 1, 0],
    })).unwrap();
    let change = ChangeSetBuilder::new(
        "level7-creature-classes", &base, "publish", RequestedTiming::SessionReset,
    )
    .operation(Op::PutCreatureClass {
        id: builder_class.clone(),
        class: AuthoredCreatureClass::Builder {
            properties: AuthoredCreatureProperties { max_life: Some(24_000) },
            sprite: None,
        },
    })
    .operation(Op::AssignCreatureClass {
        entity: builder.clone(), class: Some(builder_class),
    })
    .operation(Op::ImportAuthoredAsset {
        artifact: asset.clone(),
        asset: ImportedAuthoredAsset {
            kind: AuthoredAssetKind::IndexedSprite,
            content_address: format!("sha256:{:x}", Sha256::digest(&bytes)),
            bytes,
        },
    })
    .operation(Op::BindAuthoredAsset { slot: slot.clone(), artifact: asset })
    .operation(Op::PutCreatureClass {
        id: spider_class.clone(),
        class: AuthoredCreatureClass::Spider {
            properties: AuthoredGroundCreatureProperties {
                max_life: Some(7200),
                minimum_speed: Some(53),
                attack_damage: Some(260),
                target_range: Some(3072),
                ..Default::default()
            },
            sprite: Some(slot),
        },
    })
    .operation(Op::AssignCreatureClass {
        entity: spider.clone(), class: Some(spider_class.clone()),
    })
    .operation(Op::SetEntityMaxLife {
        entity: spider.clone(), max_life: 6700, expected_max_life: Some(5500),
    })
    .operation(Op::CreateEntity {
        entity: hosted.clone(),
        kind: LevelEntityKind::Creature(CreatureKind::Spider),
        position: TilePosition { x: 67, y: 197 },
        properties: sim_definition::authored_world::EntityClassProperties::Creature { max_life: 5500 },
    })
    .operation(Op::AssignCreatureClass {
        entity: hosted.clone(), class: Some(spider_class),
    })
    .build().unwrap();
    let validation = store.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
    let active = Arc::new(store.active_definition().unwrap());
    let mut session = GameSession::open(
        &Mc2CampaignAdapter, active.clone(), 85, Mc2CampaignInputs::new(&package),
    ).unwrap();

    let actors = |session: &GameSession<Mc2CampaignBackend>| session.actors(
        guard(session), ActorPageRequest::new(0, MAX_ACTOR_PAGE_SIZE).unwrap(),
    ).unwrap().value.actors;
    let builder_actor = actors(&session).into_iter().find(|actor| actor.entity_id.as_ref() == Some(&builder)).unwrap();
    assert_eq!((builder_actor.life, builder_actor.max_life), (Some(24_000), Some(24_000)));
    let hosted_actor = actors(&session).into_iter().find(|actor| actor.entity_id.as_ref() == Some(&hosted)).unwrap();
    assert_eq!((hosted_actor.life, hosted_actor.max_life), (Some(7200), Some(7200)));
    let simulation = session.backend().campaign.simulation();
    let hosted_row = simulation.entities().iter().find(|row| {
        row.class == 5 && row.model == 20 && row.position.x >> 8 == 67 && row.position.y >> 8 == 197
    }).unwrap();
    assert_eq!((hosted_row.actual_speed, hosted_row.minimum_speed(), hosted_row.subspell_index), (53, 53, 260));
    assert!(actors(&session).iter().all(|actor| actor.entity_id.as_ref() != Some(&spider)));
    let definition = session.backend().campaign.definition();
    assert!(matches!(definition.movable_entity_binding(&spider),
        Some(Mc2EntityRuntimeBinding::AuthoredFeature { authored_record: 340, .. })));
    let mut palette = [0; 768];
    palette[6..9].copy_from_slice(&[10, 150, 200]);
    let art = CampaignSprites::bind(&active, definition, &palette).unwrap().unwrap();
    session.backend_mut().campaign.simulation_mut()
        .activate_authored_group_prerequisite_for_test(9).unwrap();
    let spider_actor = actors(&session).into_iter().find(|actor| actor.entity_id.as_ref() == Some(&spider)).unwrap();
    assert_eq!((spider_actor.life, spider_actor.max_life), (Some(6700), Some(6700)));
    let simulation = session.backend().campaign.simulation();
    let group_row = simulation.entities().iter().find(|row| {
        row.class == 5 && row.model == 20 && row.position.x >> 8 == 115 && row.position.y >> 8 == 204
    }).unwrap();
    let live_policy = simulation.session.definition.ground_properties_for_source(
        &simulation.session.state.live.arena, group_row.index,
    ).unwrap();
    assert_eq!((group_row.minimum_speed(), group_row.subspell_index, live_policy.target_range),
        (53, 260, Some(3072)));
    let sprites = simulation.campaign_entity_presentations(0)
        .unwrap().into_iter()
        .filter_map(|row| art.for_actor(simulation, &row).map(|visual| visual.pixels(&row, 0, 2, 2)))
        .collect::<Vec<_>>();
    assert_eq!(sprites, vec![Some(vec![0, 2, 2, 0]); 2]);
    std::fs::remove_dir_all(directory).unwrap();
}
