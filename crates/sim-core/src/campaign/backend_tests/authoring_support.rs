

    fn publish_player_max_forward_speed(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        idempotency_key: &str,
        speed: i64,
    ) -> GameDefinition {
        let change_set = ChangeSetBuilder::new(
            "campaign-flight-authoring",
            active,
            idempotency_key,
            RequestedTiming::SessionReset,
        )
        .set_integer(IntegerParameter::PlayerMaxForwardSpeed, speed)
        .build()
        .expect("typed flight change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("flight change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("flight change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_fireball_mana_cost(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        idempotency_key: &str,
        mana_cost: i64,
    ) -> GameDefinition {
        let change_set = ChangeSetBuilder::new(
            "campaign-fireball-authoring",
            active,
            idempotency_key,
            RequestedTiming::SessionReset,
        )
        .set_integer(IntegerParameter::FireballManaCost, mana_cost)
        .build()
        .expect("typed Fireball cost change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("Fireball cost change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("Fireball cost change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_experience_scroll_award(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        entity: sim_definition::level_definition::LevelEntityId,
        award: u32,
    ) -> GameDefinition {
        let change_set = ChangeSetBuilder::new(
            "campaign-experience-scroll-award",
            active,
            "publish-experience-scroll-award",
            RequestedTiming::SessionReset,
        )
        .set_experience_scroll_award_from(entity, 4, award)
        .build()
        .expect("typed Experience Scroll change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("Experience Scroll change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("Experience Scroll change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_enemy_goat_policy(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        idempotency_key: &str,
        option: &str,
    ) -> GameDefinition {
        let change_set = ChangeSetBuilder::new(
            "campaign-goat-policy-authoring",
            active,
            idempotency_key,
            RequestedTiming::SessionReset,
        )
        .select_option(OptionParameter::EnemyDefaultPolicy, option)
        .build()
        .expect("typed Goat policy change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("Goat policy change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("Goat policy change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_fireball_projectile_asset(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        artifact_id: &str,
    ) -> GameDefinition {
        let change_set = ChangeSetBuilder::new(
            "campaign-fireball-presentation-authoring",
            active,
            "bind-fireball-projectile-presentation",
            RequestedTiming::PackageReload,
        )
        .bind_asset(
            PresentationAssetSlot::FireballProjectile,
            ArtifactId::parse(artifact_id).expect("stable retained asset ID"),
        )
        .build()
        .expect("typed presentation change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("presentation change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("presentation change publishes");
        store.active_definition().expect("published definition")
    }

    fn assert_level_one_fireball_cost_mirrors(
        session: &GameSession<Mc2CampaignBackend>,
        expected: i32,
    ) {
        let compatibility = session.backend().campaign.simulation();
        let shared = compatibility.shared_spells();
        let holder_index = shared.players()[0].enabled_spell_holders[0];
        let holder = shared
            .holders()
            .iter()
            .find(|holder| holder.index == holder_index)
            .expect("local player Fireball holder remains typed");
        let imported = &compatibility.entities()[usize::from(holder_index)];
        let context = compatibility
            .session
            .state
            .live
            .core
            .context
            .spell_fire
            .as_ref()
            .expect("ordinary spell-fire context remains materialized");
        let context_holder = context
            .holders
            .iter()
            .find(|candidate| candidate.entity_index == holder_index)
            .expect("ordinary context retains the local Fireball holder");
        assert_eq!(
            [
                holder.max_mana,
                holder.mana_cost,
                i32::from_le_bytes(holder.record_bytes()[144..148].try_into().unwrap()),
                imported.max_mana,
                imported.mana_cost,
                i32::from_le_bytes(imported.record_bytes()[144..148].try_into().unwrap()),
                shared.fireball_holder().mana_cost,
                context_holder.mana_cost,
            ],
            [expected; 8]
        );
        assert_eq!(
            ResetReceipt::from_state(&compatibility.session.state.live),
            compatibility.session.baseline_hash,
            "the authored live carrier must be sealed as the reset baseline"
        );
    }

    fn player_spell_projectile_count(session: &GameSession<Mc2CampaignBackend>) -> usize {
        session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .fireball_projectiles()
            .iter()
            .filter(|projectile| projectile.origin == FireballProjectileOrigin::PlayerSpell)
            .count()
    }

    fn publish_start_trigger_move(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        idempotency_key: &str,
        position: TilePosition,
    ) -> GameDefinition {
        let entity = sim_definition::adapter::stable_entity_id("switch.start_area_exit").unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-placement-authoring",
            active,
            idempotency_key,
            RequestedTiming::SessionReset,
        )
        .move_entity_from(entity, TilePosition { x: 74, y: 212 }, position)
        .build()
        .expect("typed placement change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("placement change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("placement change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_objective(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        workspace: &str,
        objective_id: &str,
        original: ObjectiveCondition,
        authored: ObjectiveCondition,
    ) -> GameDefinition {
        let objective = sim_definition::adapter::stable_objective_id(objective_id).unwrap();
        let change_set = ChangeSetBuilder::new(
            workspace,
            active,
            "author-objective-condition",
            RequestedTiming::SessionReset,
        )
        .put_objective_from(objective, original, authored)
        .build()
        .expect("typed objective change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("objective change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("objective change publishes");
        store.active_definition().expect("published definition")
    }

    fn publish_countdown_delay(
        store: &WorkspaceStore,
        catalog: &SemanticCatalog,
        active: &GameDefinition,
        workspace: &str,
        entity_id: &str,
        original: u32,
        authored: u32,
    ) -> GameDefinition {
        let entity = sim_definition::adapter::stable_entity_id(entity_id).unwrap();
        let change_set = ChangeSetBuilder::new(
            workspace,
            active,
            "author-countdown-delay",
            RequestedTiming::SessionReset,
        )
        .set_mechanic_countdown_from(entity, original, authored)
        .build()
        .expect("typed countdown change set");
        let validation = store
            .validate(catalog, change_set.clone())
            .expect("countdown change validates");
        assert!(validation.accepted, "{:#?}", validation.diagnostics);
        store
            .apply(
                catalog,
                change_set,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .expect("countdown change publishes");
        store.active_definition().expect("published definition")
    }

    fn assert_package_content(
        root: &Path,
        expected_creatures: &[(CreatureKind, usize)],
        expected_reset_live_creatures: &[(CreatureKind, usize)],
        expected_spells: &[(SpellKind, TilePosition, Option<u16>)],
        expected_scenery: &[(SceneryKind, usize)],
        expected_items: &[(ItemKind, usize)],
        expected_buildings: &[(BuildingKind, usize)],
        expected_writable_houses: usize,
        expected_switches: &[(SwitchKind, usize)],
        expected_countdowns: &[(MechanicKind, TilePosition, Option<u16>)],
        expected_objectives: &[ObjectiveCondition],
        expected_activation_groups: &[u16],
    ) -> GameDefinition {
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign(root, &catalog).unwrap();
        let level = definition
            .level_definition()
            .expect("the campaign package exposes semantic level content");
        assert_eq!(
            level.creature_kinds().collect::<Vec<_>>(),
            expected_creatures
                .iter()
                .map(|(kind, _)| *kind)
                .collect::<Vec<_>>()
        );
        for (kind, count) in expected_creatures {
            assert_eq!(level.authored_creature_count(*kind), *count);
        }
        for (kind, count) in expected_reset_live_creatures {
            assert_eq!(
                level
                    .entities()
                    .iter()
                    .filter(|entity| {
                        entity.kind() == LevelEntityKind::Creature(*kind)
                            && entity.activation_group().is_none()
                            && entity.position_access() == LevelEntityPositionAccess::SessionReset
                    })
                    .count(),
                *count
            );
        }
        for entity in level
            .entities()
            .iter()
            .filter(|entity| matches!(entity.kind(), LevelEntityKind::Creature(_)))
        {
            let LevelEntityKind::Creature(kind) = entity.kind() else {
                unreachable!("filtered to semantic creatures")
            };
            let reset_live = entity.activation_group().is_none()
                && expected_reset_live_creatures
                    .iter()
                    .any(|(expected, _)| *expected == kind);
            let expected_access = if supports_authorable_creature_placement(kind)
                && (entity.activation_group().is_some() || reset_live)
            {
                LevelEntityPositionAccess::SessionReset
            } else {
                LevelEntityPositionAccess::ReadOnly
            };
            assert_eq!(
                entity.position_access(),
                expected_access,
                "creature placement access diverged for {}",
                entity.id().as_str()
            );
            if kind == CreatureKind::Goat {
                let health = entity
                    .creature_health()
                    .expect("every package-present Goat has a health binding");
                assert_eq!(health.default_max_life(), 600);
                assert_eq!(health.max_life(), 600);
                assert_eq!(
                    health.max_life_access(),
                    LevelEntityParameterAccess::SessionReset
                );
            }
            if kind == CreatureKind::Trader {
                let health = entity
                    .creature_health()
                    .expect("every package-present Trader has a health binding");
                assert_eq!(health.default_max_life(), 1_000);
                assert_eq!(health.max_life(), 1_000);
                assert_eq!(
                    health.max_life_access(),
                    LevelEntityParameterAccess::SessionReset
                );
            }
            if kind == CreatureKind::Villager {
                let health = entity
                    .creature_health()
                    .expect("every package-present Villager has a health binding");
                assert_eq!(health.default_max_life(), 1_000);
                assert_eq!(health.max_life(), 1_000);
                assert_eq!(
                    health.max_life_access(),
                    LevelEntityParameterAccess::SessionReset
                );
            }
        }
        if expected_creatures
            .iter()
            .any(|(kind, _)| *kind == CreatureKind::Goat)
        {
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == GOAT_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }
        if expected_creatures
            .iter()
            .any(|(kind, _)| *kind == CreatureKind::Trader)
        {
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == TRADER_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }
        if expected_creatures
            .iter()
            .any(|(kind, _)| *kind == CreatureKind::Villager)
        {
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == VILLAGER_MAX_LIFE_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }
        assert_eq!(
            level.spell_kinds().collect::<Vec<_>>(),
            expected_spells
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        );
        for kind in level.spell_kinds() {
            assert_eq!(
                level.authored_spell_pickup_count(kind),
                expected_spells
                    .iter()
                    .filter(|(expected_kind, _, _)| *expected_kind == kind)
                    .count()
            );
        }
        assert_eq!(
            level
                .entities()
                .iter()
                .filter_map(|entity| match entity.kind() {
                    LevelEntityKind::Creature(_)
                    | LevelEntityKind::Scenery(_)
                    | LevelEntityKind::Item(_)
                    | LevelEntityKind::Building(_)
                    | LevelEntityKind::Switch(_)
                    | LevelEntityKind::Mechanic(_) => None,
                    LevelEntityKind::SpellPickup(kind) => Some((
                        kind,
                        entity.position(),
                        entity.activation_group().map(ActivationGroupId::get),
                    )),
                })
                .collect::<Vec<_>>(),
            expected_spells
        );
        assert_eq!(
            level
                .scenery_kinds()
                .map(|kind| (kind, level.authored_scenery_count(kind)))
                .collect::<Vec<_>>(),
            expected_scenery
        );
        assert_eq!(
            level
                .item_kinds()
                .map(|kind| (kind, level.authored_item_count(kind)))
                .collect::<Vec<_>>(),
            expected_items
        );
        let experience_scrolls = level
            .entities()
            .iter()
            .filter(|entity| entity.kind() == LevelEntityKind::Item(ItemKind::ExperienceScroll))
            .collect::<Vec<_>>();
        assert_eq!(
            experience_scrolls.len(),
            expected_items
                .iter()
                .find(|(kind, _)| *kind == ItemKind::ExperienceScroll)
                .map_or(0, |(_, count)| *count)
        );
        assert!(experience_scrolls.iter().all(|entity| {
            entity.experience_scroll().is_some_and(|config| {
                config.default_experience_award() == 4
                    && config.experience_award() == 4
                    && config.experience_award_access() == LevelEntityParameterAccess::SessionReset
            })
        }));
        if !experience_scrolls.is_empty() {
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == EXPERIENCE_SCROLL_AWARD_CAPABILITY_ID
                            && requirement.exact_version == 1
                    })
            );
        }
        assert_eq!(
            level
                .building_kinds()
                .map(|kind| (kind, level.authored_building_count(kind)))
                .collect::<Vec<_>>(),
            expected_buildings
        );
        assert_eq!(
            level
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Building(BuildingKind::House)
                        && entity.position_access() == LevelEntityPositionAccess::SessionReset
                })
                .count(),
            expected_writable_houses
        );
        assert_eq!(
            level
                .switch_kinds()
                .map(|kind| (kind, level.authored_switch_count(kind)))
                .collect::<Vec<_>>(),
            expected_switches
        );
        // Read the retained source placements independently of the semantic
        // importer. Each tuple pins kind, tile, group, and authored row order.
        use crate::level_definition::{EffectKind, FieldKind};
        let authored = std::fs::read(root.join("authored-level.bin")).unwrap();
        let expected_mechanics = crate::mission_content::authored_feature::parse_authored_features(
            &authored,
        )
        .unwrap()
        .into_iter()
        .filter_map(|feature| {
            let kind = match (feature.kind, feature.subtype) {
                (10, 22) => MechanicKind::Field {
                    kind: FieldKind::Wind,
                },
                (11, 16) => MechanicKind::AbsenceCountdown {
                    creature: CreatureKind::Worm,
                },
                (11, 17) => MechanicKind::AbsenceCountdown {
                    creature: CreatureKind::Archer,
                },
                (10, model) => MechanicKind::EnvironmentalEffect {
                    kind: match model {
                        1 => EffectKind::RadialExplosion,
                        5 => EffectKind::Ash,
                        6 => EffectKind::GroundFire,
                        13 => EffectKind::Smoke,
                        60 => EffectKind::AmbientSmoke,
                        76 => EffectKind::FireSpheres,
                        _ => return None,
                    },
                },
                _ => return None,
            };
            let position = TilePosition {
                x: feature.tile_x,
                y: feature.tile_y,
            };
            let group = u16::try_from(feature.activation_group).ok().filter(|group| *group != 0);
            Some((kind, position, group))
        })
        .collect::<Vec<_>>();
        assert_eq!(
            expected_mechanics
                .iter()
                .copied()
                .filter(|(kind, _, _)| matches!(kind, MechanicKind::AbsenceCountdown { .. }))
                .collect::<Vec<_>>(),
            expected_countdowns
        );
        assert_eq!(
            level.mechanic_kinds().collect::<Vec<_>>(),
            expected_mechanics
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        );
        for kind in level.mechanic_kinds() {
            assert_eq!(
                level.authored_mechanic_count(kind),
                expected_mechanics
                    .iter()
                    .filter(|(expected_kind, _, _)| *expected_kind == kind)
                    .count()
            );
        }
        assert_eq!(
            level
                .entities()
                .iter()
                .filter_map(|entity| match entity.kind() {
                    LevelEntityKind::Creature(_)
                    | LevelEntityKind::SpellPickup(_)
                    | LevelEntityKind::Scenery(_)
                    | LevelEntityKind::Item(_)
                    | LevelEntityKind::Building(_)
                    | LevelEntityKind::Switch(_) => None,
                    LevelEntityKind::Mechanic(kind) => Some((
                        kind,
                        entity.position(),
                        entity.activation_group().map(ActivationGroupId::get),
                    )),
                })
                .collect::<Vec<_>>(),
            expected_mechanics
        );
        assert_eq!(
            level.objective_conditions().collect::<Vec<_>>(),
            expected_objectives
        );
        assert_eq!(
            level
                .activation_groups()
                .map(ActivationGroupId::get)
                .collect::<Vec<_>>(),
            expected_activation_groups
        );
        definition
    }
