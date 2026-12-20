

    #[test]
    fn semantic_content_definitions_follow_level_one_two_and_three_packages() {
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = assert_package_content(
            &root,
            &[
                (CreatureKind::Goat, 33),
                (CreatureKind::Worm, 4),
                (CreatureKind::Archer, 4),
                (CreatureKind::Villager, 28),
                (CreatureKind::Firefly, 6),
            ],
            &[(CreatureKind::Goat, 33), (CreatureKind::Villager, 28)],
            &[
                (SpellKind::Castle, TilePosition { x: 194, y: 213 }, Some(1)),
                (SpellKind::Speed, TilePosition { x: 202, y: 212 }, Some(11)),
            ],
            &[
                (SceneryKind::Tree, 18),
                (SceneryKind::Stone, 1),
                (SceneryKind::Dolmen, 3),
                (SceneryKind::ExitPortal, 1),
            ],
            &[(ItemKind::ExperienceScroll, 5)],
            &[(BuildingKind::House, 81)],
            57,
            &[
                (SwitchKind::AreaEntryTrigger, 24),
                (SwitchKind::AreaExitTrigger, 2),
                (SwitchKind::LevelExitGate, 1),
                (SwitchKind::ExitSequenceTrigger, 1),
                (SwitchKind::ObjectiveGate, 4),
            ],
            &[
                (
                    MechanicKind::AbsenceCountdown {
                        creature: CreatureKind::Archer,
                    },
                    TilePosition { x: 144, y: 255 },
                    Some(3),
                ),
                (
                    MechanicKind::AbsenceCountdown {
                        creature: CreatureKind::Worm,
                    },
                    TilePosition { x: 134, y: 98 },
                    Some(4),
                ),
            ],
            &[
                ObjectiveCondition::ReachLocation(TilePosition { x: 115, y: 212 }),
                ObjectiveCondition::ReachLocation(TilePosition { x: 194, y: 213 }),
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Archer),
                ObjectiveCondition::CastleManaPercent(15),
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Firefly),
            ],
            &[
                1, 2, 3, 4, 5, 6, 8, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
                26, 27, 28, 29, 30, 31, 32, 33, 34,
            ],
        );
        let level_one_countdowns = definition
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter_map(|entity| {
                entity.absence_countdown().map(|config| {
                    (
                        entity.id().as_str(),
                        config.default_arming_ticks(),
                        config.arming_ticks(),
                        config.arming_ticks_access(),
                    )
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            level_one_countdowns,
            vec![
                (
                    "mechanic.absence_countdown.archer.at_144_255",
                    16,
                    16,
                    LevelEntityParameterAccess::SessionReset,
                ),
                (
                    "mechanic.absence_countdown.worm.at_134_98",
                    16,
                    16,
                    LevelEntityParameterAccess::SessionReset,
                ),
            ]
        );
        let level_one_movable = definition
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter(|entity| entity.position_access() == LevelEntityPositionAccess::SessionReset)
            .collect::<Vec<_>>();
        assert_eq!(
            level_one_movable
                .iter()
                .filter(|entity| entity.kind() == LevelEntityKind::Creature(CreatureKind::Goat))
                .count(),
            33
        );
        assert_eq!(
            level_one_movable
                .iter()
                .filter(|entity| {
                    !matches!(
                        entity.kind(),
                        LevelEntityKind::Creature(CreatureKind::Goat | CreatureKind::Villager)
                            | LevelEntityKind::Building(BuildingKind::House)
                    )
                })
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            vec![
                "switch.start_area_exit",
                "switch.area_entry_trigger.at_165_211",
                "item.experience_scroll.at_216_213",
                "spell_pickup.castle.at_194_213",
                "switch.area_entry_trigger.at_165_198",
                "spell_pickup.speed.at_202_212",
                "creature.archer.at_202_209",
                "creature.archer.at_202_217",
                "creature.archer.at_195_217",
                "switch.area_entry_trigger.at_198_213",
                "creature.archer.at_195_209",
                "creature.firefly.at_217_126",
                "scenery.exit_portal.at_97_221",
                "switch.area_entry_trigger.at_165_186",
                "creature.firefly.at_213_125",
                "creature.firefly.at_211_132",
                "switch.exit_sequence_trigger.at_75_218",
                "item.experience_scroll.at_214_215",
                "item.experience_scroll.at_214_211",
                "switch.area_entry_trigger.at_172_182",
                "switch.area_entry_trigger.at_185_182",
                "switch.area_entry_trigger.at_196_182",
                "switch.area_entry_trigger.at_208_182",
                "switch.area_entry_trigger.at_221_182",
                "switch.area_entry_trigger.at_233_182",
                "scenery.stone.at_75_218",
                "scenery.tree.at_110_96",
                "scenery.tree.at_102_91",
                "scenery.tree.at_104_101",
                "scenery.tree.at_141_72",
                "scenery.tree.at_145_70",
                "scenery.tree.at_143_63",
                "scenery.tree.at_129_63",
                "scenery.tree.at_117_49",
                "scenery.tree.at_109_37",
                "scenery.tree.at_98_33",
                "scenery.tree.at_37_10",
                "scenery.tree.at_40_237",
                "scenery.tree.at_102_214",
                "scenery.tree.at_72_172",
                "scenery.tree.at_70_170",
                "scenery.tree.at_71_165",
                "scenery.tree.at_67_165",
                "scenery.tree.at_55_185",
                "switch.area_entry_trigger.at_233_194",
                "creature.firefly.at_209_129",
                "creature.firefly.at_215_129",
                "switch.area_entry_trigger.at_233_228",
                "switch.area_entry_trigger.at_233_240",
                "switch.area_entry_trigger.at_221_240",
                "switch.area_entry_trigger.at_209_240",
                "switch.area_entry_trigger.at_196_240",
                "switch.area_entry_trigger.at_185_240",
                "switch.area_entry_trigger.at_172_240",
                "switch.area_entry_trigger.at_165_236",
                "switch.area_entry_trigger.at_165_224",
                "switch.area_entry_trigger.at_234_212",
                "switch.area_exit_trigger.at_189_212",
                "switch.area_entry_trigger.at_199_213",
                "item.experience_scroll.at_218_211",
                "switch.area_entry_trigger.at_116_213",
                "item.experience_scroll.at_218_215",
                "switch.area_entry_trigger.at_217_213",
                "creature.firefly.at_217_210",
                "creature.worm.at_110_97",
                "creature.worm.at_90_37",
                "creature.worm.at_51_32",
                "creature.worm.at_53_147",
            ]
        );
        assert_eq!(
            level_one_movable
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Creature(CreatureKind::Villager)
                })
                .count(),
            28
        );
        assert_eq!(
            level_one_movable
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Building(BuildingKind::House)
                })
                .count(),
            57
        );
        let level_two = assert_package_content(
            &descriptor_fixture_path(),
            &[
                (CreatureKind::Goat, 36),
                (CreatureKind::Bee, 12),
                (CreatureKind::Worm, 6),
                (CreatureKind::Archer, 4),
                (CreatureKind::Skeleton, 6),
                (CreatureKind::Villager, 29),
                (CreatureKind::Trader, 27),
            ],
            &[(CreatureKind::Goat, 36), (CreatureKind::Villager, 29)],
            &[
                (SpellKind::Shield, TilePosition { x: 138, y: 219 }, Some(22)),
                (
                    SpellKind::Invisibility,
                    TilePosition { x: 138, y: 237 },
                    Some(27),
                ),
                (SpellKind::BeyondSight, TilePosition { x: 1, y: 152 }, None),
                (SpellKind::Speed, TilePosition { x: 167, y: 59 }, None),
            ],
            &[
                (SceneryKind::Tree, 12),
                // One ordinary Stone and four authored BadStones share the
                // typed scenery role; their MC2 constructors remain distinct.
                (SceneryKind::Stone, 5),
                (SceneryKind::Dolmen, 3),
                (SceneryKind::ExitPortal, 1),
            ],
            &[(ItemKind::ExperienceScroll, 24)],
            &[(BuildingKind::House, 25)],
            13,
            &[
                (SwitchKind::AreaEntryTrigger, 17),
                (SwitchKind::AreaExitTrigger, 4),
                (SwitchKind::LevelExitGate, 1),
                (SwitchKind::ExitSequenceTrigger, 1),
                (SwitchKind::ObjectiveGate, 6),
            ],
            &[],
            &[
                ObjectiveCondition::ReachLocation(TilePosition { x: 2, y: 152 }),
                ObjectiveCondition::DefeatRivalWizard(
                    sim_definition::adapter::stable_rival_wizard_id("rival_wizard.nyphur").unwrap(),
                ),
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Bee),
                ObjectiveCondition::ReachLocation(TilePosition { x: 154, y: 229 }),
                ObjectiveCondition::NoStandingBuildings,
            ],
            &[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
                24, 25, 26, 27, 28, 29, 31,
            ],
        );
        assert!(
            level_two
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .all(|entity| entity.absence_countdown().is_none())
        );
        let level_two_movable = level_two
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter(|entity| entity.position_access() == LevelEntityPositionAccess::SessionReset)
            .collect::<Vec<_>>();
        assert_eq!(level_two_movable.len(), 201);
        for (kind, expected) in [
            (CreatureKind::Goat, 36),
            (CreatureKind::Archer, 4),
            (CreatureKind::Bee, 12),
            (CreatureKind::Worm, 6),
            (CreatureKind::Skeleton, 6),
            (CreatureKind::Trader, 27),
            (CreatureKind::Villager, 29),
        ] {
            assert_eq!(
                level_two_movable
                    .iter()
                    .filter(|entity| entity.kind() == LevelEntityKind::Creature(kind))
                    .count(),
                expected
            );
        }
        assert_eq!(
            level_two_movable
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Building(BuildingKind::House)
                })
                .count(),
            13
        );
        assert_eq!(
            level_two_movable
                .iter()
                .filter(|entity| matches!(entity.kind(), LevelEntityKind::SpellPickup(_)))
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            vec![
                "spell_pickup.shield.at_138_219",
                "spell_pickup.invisibility.at_138_237",
                "spell_pickup.beyond_sight.at_1_152",
                "spell_pickup.speed.at_167_59",
            ]
        );
        assert_eq!(
            level_two_movable
                .iter()
                .filter(|entity| {
                    matches!(
                        entity.kind(),
                        LevelEntityKind::Item(ItemKind::ExperienceScroll)
                    )
                })
                .count(),
            24
        );
        assert_eq!(
            level_two_movable
                .iter()
                .filter(|entity| {
                    matches!(entity.kind(), LevelEntityKind::Scenery(SceneryKind::Stone))
                })
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            [
                "scenery.stone.at_2_203",
                "scenery.stone.at_2_103",
                "scenery.stone.at_51_154",
                "scenery.stone.at_208_154",
                "scenery.stone.at_157_155",
            ]
        );
        assert_eq!(
            level_two_movable
                .iter()
                .filter(|entity| {
                    matches!(entity.kind(), LevelEntityKind::Scenery(SceneryKind::Tree))
                })
                .count(),
            12
        );
        for (kind, expected) in [
            (SwitchKind::AreaEntryTrigger, 17),
            (SwitchKind::AreaExitTrigger, 4),
            (SwitchKind::ExitSequenceTrigger, 1),
        ] {
            assert_eq!(
                level_two_movable
                    .iter()
                    .filter(|entity| entity.kind() == LevelEntityKind::Switch(kind))
                    .count(),
                expected
            );
        }
        let level_three = assert_package_content(
            &level_three_descriptor_fixture_path(),
            &[
                (CreatureKind::Dragon, 5),
                (CreatureKind::Goat, 11),
                (CreatureKind::Bee, 6),
                (CreatureKind::Worm, 5),
                (CreatureKind::Archer, 18),
                (CreatureKind::Skeleton, 11),
            ],
            &[(CreatureKind::Worm, 5), (CreatureKind::Skeleton, 11)],
            &[
                (SpellKind::Shield, TilePosition { x: 85, y: 85 }, None),
                (
                    SpellKind::Invisibility,
                    TilePosition { x: 136, y: 85 },
                    None,
                ),
                (SpellKind::Morph, TilePosition { x: 110, y: 109 }, Some(4)),
            ],
            &[
                (SceneryKind::Tree, 37),
                (SceneryKind::Stone, 12),
                (SceneryKind::BallisticObject, 1),
                (SceneryKind::ExitPortal, 1),
            ],
            &[(ItemKind::ExperienceScroll, 10)],
            &[(BuildingKind::House, 97)],
            49,
            &[
                (SwitchKind::AreaEntryTrigger, 4),
                (SwitchKind::LevelExitGate, 1),
                (SwitchKind::ExitSequenceTrigger, 1),
                (SwitchKind::ObjectiveGate, 5),
            ],
            &[(
                MechanicKind::AbsenceCountdown {
                    creature: CreatureKind::Worm,
                },
                TilePosition { x: 160, y: 106 },
                None,
            )],
            &[
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Skeleton),
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon),
                ObjectiveCondition::CastleManaPercent(30),
                ObjectiveCondition::ReachLocation(TilePosition { x: 110, y: 110 }),
                ObjectiveCondition::NoLivingCreatures(CreatureKind::Bee),
            ],
            &[1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12],
        );
        assert_eq!(
            level_three
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter_map(|entity| entity.absence_countdown().map(|config| (
                    entity.id().as_str(),
                    config.default_arming_ticks(),
                    config.arming_ticks(),
                    config.arming_ticks_access(),
                )))
                .collect::<Vec<_>>(),
            vec![(
                "mechanic.absence_countdown.worm.at_160_106",
                16,
                16,
                LevelEntityParameterAccess::SessionReset,
            )]
        );
        let level_three_movable = level_three
            .level_definition()
            .unwrap()
            .entities()
            .iter()
            .filter(|entity| entity.position_access() == LevelEntityPositionAccess::SessionReset)
            .collect::<Vec<_>>();
        assert_eq!(level_three_movable.len(), 173);
        for (kind, expected) in [
            (CreatureKind::Goat, 11),
            (CreatureKind::Archer, 18),
            (CreatureKind::Bee, 6),
            (CreatureKind::Dragon, 5),
            (CreatureKind::Worm, 5),
        ] {
            assert_eq!(
                level_three_movable
                    .iter()
                    .filter(|entity| entity.kind() == LevelEntityKind::Creature(kind))
                    .count(),
                expected
            );
        }
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Building(BuildingKind::House)
                })
                .count(),
            49
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| matches!(entity.kind(), LevelEntityKind::SpellPickup(_)))
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            vec![
                "spell_pickup.shield.at_85_85",
                "spell_pickup.invisibility.at_136_85",
                "spell_pickup.morph.at_110_109",
            ]
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    matches!(entity.kind(), LevelEntityKind::Scenery(SceneryKind::Stone))
                })
                .count(),
            12
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    matches!(entity.kind(), LevelEntityKind::Scenery(SceneryKind::Tree))
                })
                .count(),
            37
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    matches!(
                        entity.kind(),
                        LevelEntityKind::Item(ItemKind::ExperienceScroll)
                    )
                })
                .count(),
            10
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    matches!(
                        entity.kind(),
                        LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger)
                    )
                })
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            vec![
                "switch.area_entry_trigger.at_110_110",
                "switch.area_entry_trigger.at_218_93",
                "switch.area_entry_trigger.at_249_118",
                "switch.area_entry_trigger.at_57_10",
            ]
        );
        assert_eq!(
            level_three_movable
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Switch(SwitchKind::ExitSequenceTrigger)
                })
                .map(|entity| entity.id().as_str())
                .collect::<Vec<_>>(),
            vec!["switch.exit_sequence_trigger.at_213_220"]
        );
        let level = definition
            .level_definition()
            .expect("the campaign package exposes semantic level content");

        let swapped = level
            .entities()
            .iter()
            .map(|entity| match entity.kind() {
                LevelEntityKind::Creature(kind) => {
                    let wrong_kind = match kind {
                        CreatureKind::Archer => CreatureKind::Firefly,
                        _ => CreatureKind::Archer,
                    };
                    entity_definition(
                        entity.id().clone(),
                        LevelEntityKind::Creature(wrong_kind),
                        entity.position(),
                        entity.activation_group(),
                    )
                }
                LevelEntityKind::SpellPickup(_)
                | LevelEntityKind::Scenery(_)
                | LevelEntityKind::Item(_)
                | LevelEntityKind::Building(_)
                | LevelEntityKind::Switch(_)
                | LevelEntityKind::Mechanic(_) => entity.clone(),
            })
            .collect();
        let activation_groups = level.activation_groups().collect::<Vec<_>>();
        let tampered = with_level_definition(
            definition.clone(),
            build_level_definition(
                swapped,
                level.objectives().to_vec(),
                activation_groups.clone(),
            )
            .unwrap(),
        );
        let error = Mc2CampaignAdapter
            .open_backend(&tampered, Mc2CampaignInputs::new(&root))
            .expect_err("raw and semantic creature identities must not diverge");
        assert!(matches!(error, CampaignBackendError::Definition(_)));

        let mut wrong_objectives = level.objectives().to_vec();
        let wrong_objective_id = wrong_objectives[0].id().clone();
        wrong_objectives[0] = objective_definition(
            wrong_objective_id,
            ObjectiveCondition::CastleManaPercent(99),
            LevelObjectiveConditionAccess::ReadOnly,
        );
        let tampered = with_level_definition(
            definition.clone(),
            build_level_definition(
                level.entities().to_vec(),
                wrong_objectives,
                activation_groups,
            )
            .unwrap(),
        );
        let error = Mc2CampaignAdapter
            .open_backend(&tampered, Mc2CampaignInputs::new(&root))
            .expect_err("raw and semantic objective conditions must not diverge");
        assert!(matches!(error, CampaignBackendError::Definition(_)));

        let alias_package = game_package(
            "mc2.campaign.alias",
            definition.package_version(),
            definition.required_capabilities().to_vec(),
            definition.artifacts().to_vec(),
            Vec::new(),
            definition.provenance().clone(),
        )
        .unwrap();
        let alias_definition = with_level_definition(
            GameDefinition::from_package(alias_package, &engine_capabilities().unwrap(), &catalog)
                .unwrap(),
            level.clone(),
        );
        assert_eq!(alias_definition.level_definition(), Some(level));
        let error = Mc2CampaignAdapter
            .open_backend(&alias_definition, Mc2CampaignInputs::new(&root))
            .expect_err("matching semantic content must not bypass package identity");
        assert!(matches!(error, CampaignBackendError::Definition(_)));

        Mc2CampaignAdapter
            .open_backend(&definition, Mc2CampaignInputs::new(&root))
            .expect("the package-derived semantic definition opens the shared campaign engine");
    }

    #[test]
    fn semantic_objective_ids_and_access_follow_first_three_packages() {
        let catalog = default_catalog().unwrap();
        // Absence targets include every package-present creature with a
        // complete lifecycle, including Goats in group 0 (Levels 1–2) and
        // authored group 5 (Level 3), even before that group is activated.
        let cases = [
            (
                level_one_descriptor_fixture_path(),
                [
                    "objective.reach.my_beacon",
                    "objective.reach.foot_of_spire",
                    "objective.clear.spire_archers",
                    "objective.charge.first_castle",
                    "objective.clear.lethal_fireflies",
                ],
                [true, true, true, true, true],
                &["goat", "archer", "firefly"][..],
                false,
                false,
            ),
            (
                descriptor_fixture_path(),
                [
                    "objective.reach.sight_beacon",
                    "objective.defeat.nyphur",
                    "objective.clear.plague_bees",
                    "objective.reach.payahandra_ruins",
                    "objective.clear.payahandra_vaults",
                ],
                [true, false, true, true, false],
                &["goat", "bee", "archer", "skeleton"][..],
                true,
                true,
            ),
            (
                level_three_descriptor_fixture_path(),
                [
                    "objective.clear.undead_horde",
                    "objective.clear.guardian_dragons",
                    "objective.charge.reveal_entrance",
                    "objective.reach.revealed_way",
                    "objective.clear.final_bees",
                ],
                [true, true, true, true, true],
                &["dragon", "goat", "bee", "archer", "skeleton"][..],
                false,
                false,
            ),
        ];
        let mut writable = 0;
        for (
            root,
            expected_ids,
            expected_writable,
            expected_no_living_kinds,
            expects_standing_building_capability,
            expects_rival_wizard_capability,
        ) in cases
        {
            let definition = load_mc2_campaign(root, &catalog).unwrap();
            assert!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == "engine.objective.no_living_creatures"
                            && requirement.exact_version == 1
                    })
            );
            assert_eq!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == "engine.objective.no_standing_buildings"
                            && requirement.exact_version == 1
                    }),
                expects_standing_building_capability
            );
            assert_eq!(
                definition
                    .required_capabilities()
                    .iter()
                    .any(|requirement| {
                        requirement.id.as_str() == "engine.objective.defeat_rival_wizard"
                            && requirement.exact_version == 1
                    }),
                expects_rival_wizard_capability
            );
            let objectives = definition.level_definition().unwrap().objectives();
            assert_eq!(objectives.len(), 5);
            assert_eq!(
                objectives
                    .iter()
                    .map(|objective| objective.id().as_str())
                    .collect::<Vec<_>>(),
                expected_ids
            );
            for (objective, expected_writable) in
                objectives.iter().zip(expected_writable.into_iter())
            {
                assert_eq!(
                    objective.condition_access() == LevelObjectiveConditionAccess::SessionReset,
                    expected_writable
                );
                if matches!(
                    objective.condition(),
                    ObjectiveCondition::NoLivingCreatures(_)
                ) {
                    let target =
                        SemanticId::parse(&format!("{}.condition", objective.id().as_str()))
                            .unwrap();
                    assert_eq!(
                        definition
                            .level_objective_condition_descriptor(&target)
                            .unwrap()
                            .enum_values,
                        expected_no_living_kinds
                    );
                }
                writable += usize::from(expected_writable);
            }
        }
        assert_eq!(writable, 13);
    }

    #[test]
    fn installed_four_level_flow_preserves_opening_replay_and_admits_cave() {
        use crate::game_runtime::{GameRuntime, RuntimeMode};
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let opening_inputs = vec![
            Mc2CampaignInputs::with_owner_cache(
                generated.join("mc-bhq8-level1-collision-v5-night"),
                generated.join("mc2-level1-night-cache-v2"),
            ),
            Mc2CampaignInputs::with_owner_cache(
                generated.join("level2-day-block32-campaign-v2"),
                generated.join("level2-day-spell-owner-cache-audio-v4/components/material"),
            ),
            Mc2CampaignInputs::with_owner_cache(
                generated.join("level3-day-block32-campaign-recipe-v2"),
                generated.join("level3-day-spell-owner-cache-audio-v4/components/material"),
            ),
        ];
        let opening = Mc2RuntimePackageResolver::load(opening_inputs.clone()).unwrap();
        let mut original = GameRuntime::<Mc2CampaignBackend>::title(7101).unwrap();
        let guard = original.identity().guard();
        let loading = opening.new_game(&mut original, guard).unwrap();
        opening
            .open_pending(&mut original, loading.guard(), 7101)
            .unwrap();
        let guard = original.session().unwrap().identity().guard();
        original
            .session_mut()
            .unwrap()
            .step(guard, Default::default())
            .unwrap();
        let guard = original.identity().guard();
        original.pause(guard).unwrap();
        let saved = opening.save_replay(&original).unwrap();
        let prior = original.session().unwrap().snapshot().value;
        let prior_hash = original
            .session()
            .unwrap()
            .definition()
            .definition_hash()
            .to_owned();

        let cave_input = Mc2CampaignInputs::with_owner_cache(
            generated.join("mc-bhq6-ordinary-20261025-zclu5fjj/level4"),
            generated.join("mc-oi62-environment-level4-audio-v3"),
        );
        let mut inputs = opening_inputs;
        inputs.push(cave_input.clone());
        inputs.reverse(); // The package list cannot select the campaign order.
        let installed = Mc2RuntimePackageResolver::load(inputs).unwrap();
        assert_eq!(installed.flow().entries().len(), 4);
        let cave_id = SemanticLevelId::parse("level.magic_carpet_2.spider_cave").unwrap();
        assert_eq!(
            installed.flow().entries()[2].completion_destination(),
            &RuntimeFlowDestination::Level {
                level_id: cave_id.clone()
            }
        );
        assert!(installed.flow().continues_catalog(opening.flow()));

        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(7102).unwrap();
        let guard = restored.identity().guard();
        installed
            .load_replay(&mut restored, guard, 7102, &saved)
            .unwrap();
        assert_eq!(restored.identity().mode, RuntimeMode::Paused);
        assert_eq!(restored.session().unwrap().snapshot().value, prior);
        assert_eq!(
            restored.session().unwrap().definition().definition_hash(),
            prior_hash
        );
        assert_eq!(installed.save_replay(&restored).unwrap(), saved);
        installed
            .exact_package_for_definition(restored.session().unwrap().definition())
            .unwrap();

        let mut fresh = GameRuntime::<Mc2CampaignBackend>::title(7103).unwrap();
        let guard = fresh.identity().guard();
        let loading = installed.new_game(&mut fresh, guard).unwrap();
        installed
            .open_pending(&mut fresh, loading.guard(), 7103)
            .unwrap();
        assert_eq!(
            fresh
                .session()
                .unwrap()
                .definition()
                .runtime_flow()
                .unwrap()
                .entries()
                .len(),
            4
        );
        let cave = installed.package(&cave_id).unwrap();
        assert_eq!(cave.selection, CampaignSelection::ordinary(4).unwrap());
        let session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&cave.definition),
            7104,
            cave_input,
        )
        .unwrap();
        assert_eq!(
            session
                .definition()
                .runtime_flow()
                .unwrap()
                .bound_level_id(),
            &cave_id
        );
        assert_eq!(session.identity().tick, 0);
    }

    #[test]
    fn semantic_runtime_flow_binds_the_first_three_packages_without_source_identity() {
        let catalog = default_catalog().unwrap();
        let cases = [
            (
                level_one_descriptor_fixture_path(),
                "level.magic_carpet_2.night_spire",
            ),
            (
                descriptor_fixture_path(),
                "level.magic_carpet_2.payahandra_ruins",
            ),
            (
                level_three_descriptor_fixture_path(),
                "level.magic_carpet_2.revealed_way",
            ),
        ];
        let expected_levels = [
            "level.magic_carpet_2.night_spire",
            "level.magic_carpet_2.payahandra_ruins",
            "level.magic_carpet_2.revealed_way",
        ];
        let mut definitions = Vec::new();
        for (root, expected_bound) in cases {
            let definition = load_mc2_campaign(root, &catalog).unwrap();
            let flow = definition
                .runtime_flow()
                .expect("qualified campaign definitions carry semantic runtime flow");
            assert_eq!(flow.game_id().as_str(), "game.magic_carpet_2");
            assert_eq!(flow.bound_level_id().as_str(), expected_bound);
            assert_eq!(flow.entry_level_id().as_str(), expected_levels[0]);
            assert_eq!(
                flow.entries()
                    .iter()
                    .map(|entry| entry.level_id().as_str())
                    .collect::<Vec<_>>(),
                expected_levels
            );
            assert!(matches!(
                flow.entries()[0].completion_destination(),
                RuntimeFlowDestination::Level { level_id }
                    if level_id.as_str() == expected_levels[1]
            ));
            assert!(matches!(
                flow.entries()[1].completion_destination(),
                RuntimeFlowDestination::Level { level_id }
                    if level_id.as_str() == expected_levels[2]
            ));
            assert!(matches!(
                flow.entries()[2].completion_destination(),
                RuntimeFlowDestination::Title { node_id }
                    if node_id.as_str() == "flow.magic_carpet_2.return_to_title"
            ));
            let public_json = serde_json::to_string(flow).unwrap();
            for private in [
                "external_level",
                "internal_level",
                "map_type",
                "package_path",
                "level1",
                "level2",
                "level3",
                "source_slot",
            ] {
                assert!(!public_json.contains(private), "{private}: {public_json}");
            }
            definitions.push(definition);
        }

        let base = &definitions[0];
        let mut rebound_json = serde_json::to_value(base.runtime_flow().unwrap()).unwrap();
        rebound_json["bound_level_id"] = serde_json::json!("level.magic_carpet_2.payahandra_ruins");
        let rebound_flow: RuntimeFlowDefinition = serde_json::from_value(rebound_json).unwrap();
        let rebound = with_level_and_runtime_flow(
            base.clone(),
            base.level_definition().unwrap().clone(),
            rebound_flow,
        );
        assert_ne!(rebound.definition_hash(), base.definition_hash());
        assert!(rebound.verify_semantic_variant_of(base, &catalog).is_err());

        let mut skipped_json = serde_json::to_value(base.runtime_flow().unwrap()).unwrap();
        skipped_json["entries"][0]["completion_destination"]["level_id"] =
            serde_json::json!("level.magic_carpet_2.revealed_way");
        assert!(serde_json::from_value::<RuntimeFlowDefinition>(skipped_json).is_err());

        // No-Claim: this binds one immutable three-level semantic catalog and
        // the currently selected level. It does not consume completion, find
        // the next package, execute transitions/results, or prove save/replay
        // and client presentation.
    }

    pub(super) fn guard(session: &GameSession<Mc2CampaignBackend>) -> SessionGuard {
        let identity = session.identity();
        SessionGuard {
            session_id: identity.session_id,
            generation: identity.generation,
            expected_tick: identity.tick,
        }
    }

    #[test]
    fn campaign_wall_help_observation_tracks_real_contact_and_decay() {
        use crate::{FlightWorld, Position};
        use sim_session::LongitudinalControl;

        // This unmodified Level 3 owner terrain has dry type 3 at (79,80)
        // and source material 256/type 8 immediately east at (80,80).
        // The declared starting pose is one unit west of that boundary;
        // ordinary player acceleration, not a counter write, reaches it.
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = load_mc2_campaign(&root, &catalog).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(definition), 8192, Mc2CampaignInputs::new(&root),
        ).unwrap();
        let baseline = session.snapshot();
        assert_eq!(baseline.value.player_wall_contact_counter, 0);
        // Speech-enabled English does not automatically open a textbox. This
        // raw owner's zero is the unsuppressed source state, not an expired
        // textbox or a pending-context-help claim.
        assert_eq!(baseline.value.objective_textbox_ticks, 0);
        assert!(baseline.value.player_vitals.life >= 0);
        let sim = session.backend().campaign.simulation();
        let player = sim.state.entity_index;
        let west = Position { x: (80 << 8) - 1, y: (80 << 8) + 128, z: 0 };
        let east = Position { x: 80 << 8, ..west };
        assert_ne!(sim.canonical_terrain().material_mask(west), crate::MOVEMENT_REDIRECT_MASK);
        assert_eq!(sim.canonical_terrain().material_mask(east), crate::MOVEMENT_REDIRECT_MASK);
        let spawn = Position { z: sim.canonical_terrain().ground_height(west) + 512, ..west };
        let sim = session.backend_mut().campaign.simulation_mut();
        sim.set_entity_position(player, spawn).unwrap();
        sim.set_level2_player_aim_for_test(512, 0);

        let mut contact = None;
        for _ in 0..16 {
            let observed = session.step(guard(&session), GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                ..GameCommand::default()
            }).unwrap();
            if observed.value.player_wall_contact_counter != 0 {
                contact = Some(observed);
                break;
            }
        }
        let contact = contact.expect("ordinary flight must reach the source material boundary");
        assert_eq!(contact.value.player_wall_contact_counter, 1);
        assert!(contact.value.player_vitals.life >= 0);
        assert_eq!(contact.value.objective_textbox_ticks, 0,
            "a visible objective suppresses ordinary help polling");
        let render = session.backend().render_observation();
        assert_eq!(render.player_wall_contact_counter, 1);
        assert_eq!(serde_json::to_value(&render).unwrap()["player_wall_contact_counter"], 1);
        assert_eq!(serde_json::to_value(&contact.value).unwrap()["player_wall_contact_counter"], 1);
        let reread = session.snapshot();
        assert_eq!(reread.value.state_hash, contact.value.state_hash);
        assert_eq!(reread.value.player_wall_contact_counter, 1,
            "observation cannot consume the source help predicate");

        // A declared retreat to the dry tile lets the next real flight pass
        // perform the source's normal decrement without another contact.
        session.backend_mut().campaign.simulation_mut().set_entity_position(player,
            Position { x: (79 << 8) + 128, ..spawn }).unwrap();
        let dry = session.step(guard(&session), GameCommand::default()).unwrap();
        assert_eq!(dry.value.player_wall_contact_counter, 0);
        let dry_render = session.backend().render_observation();
        assert_eq!(dry_render.player_wall_contact_counter, 0);
        session.reset(guard(&session)).unwrap();
        let reset = session.snapshot();
        assert_eq!(reset.value.player_wall_contact_counter, 0);
        assert_eq!(reset.value.state_hash, baseline.value.state_hash);
        let reset_render = session.backend().render_observation();
        assert_eq!(reset_render.player_wall_contact_counter, 0);
        if let Some(path) = std::env::var_os("MC_WALL_HELP_RECEIPT") {
            // An optional, create-only handoff of these actual observations
            // lets the existing managed consumer check the same producer.
            let file = std::fs::OpenOptions::new().write(true).create_new(true).open(path).unwrap();
            serde_json::to_writer(file, &serde_json::json!({
                "contact": { "snapshot": contact, "render": render },
                "dry": { "snapshot": dry, "render": dry_render },
                "reset": { "snapshot": reset, "render": reset_render },
            })).unwrap();
        }
    }

    #[test]
    fn public_menu_commands_retain_source_modes_and_reject_stale_transitions() {
        use sim_session::AbandonAction;

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&definition),
            731,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let stale = guard(&session);
        for (action, admitted, map, spells, information) in [
            (AbandonAction::OpenSpellMenu, true, false, true, false),
            (AbandonAction::OpenSpellMenu, false, false, true, false),
            (AbandonAction::CloseSpellMenu, true, false, false, false),
            (AbandonAction::ToggleGameplayMap, true, true, false, false),
            (
                AbandonAction::ShowPlayerInformation,
                true,
                true,
                false,
                true,
            ),
            (AbandonAction::OpenSpellMenu, true, true, true, false),
            (AbandonAction::CloseSpellMenu, true, true, false, false),
            (AbandonAction::ToggleGameplayMap, true, false, false, false),
        ] {
            let observed = session
                .step(
                    guard(&session),
                    GameCommand {
                        abandon_action: Some(action),
                        show_objective: true,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
            let menu = observed.value.source_menu_admission.unwrap();
            assert_eq!(menu.action, action);
            assert_eq!(menu.admitted, admitted);
            assert_eq!(
                (
                    menu.map_open,
                    menu.spells_open,
                    menu.player_information_open
                ),
                (map, spells, information)
            );
            assert_eq!(menu.tick, observed.identity.tick);
            if information {
                assert_eq!(observed.value.objective_textbox_ticks, 0);
            } else {
                assert!(observed.value.objective_textbox_ticks > 0);
            }
            assert_eq!(session.backend().flight_assistance_menu_open(), spells);
        }
        let before = session.snapshot();
        assert!(
            session
                .step(
                    stale,
                    GameCommand {
                        abandon_action: Some(AbandonAction::OpenSpellMenu),
                        ..GameCommand::default()
                    }
                )
                .is_err()
        );
        assert_eq!(session.snapshot(), before);
        let fireball = before
            .value
            .player_spells
            .iter()
            .find(|spell| spell.id.as_str() == "spell.fireball")
            .unwrap();
        let artwork = fireball.menu_artwork.as_ref().unwrap();
        assert_eq!(artwork.grid_icon, 97);
        assert_eq!(artwork.tier_icons, [179, 180, 181]);
        for (action, admitted, returns_to_title) in [
            (AbandonAction::ConfirmAbandon, false, false),
            (AbandonAction::OpenAbandonConfirmation, true, false),
            (AbandonAction::ConfirmAbandon, true, true),
        ] {
            if action == AbandonAction::ConfirmAbandon && admitted {
                // Model an already occupied source input slot, then submit the
                // ordinary guarded command rather than writing a result word.
                let live = &mut session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .session
                    .state
                    .live;
                let slot = usize::from(live.core.runtime.local_player_slot);
                live.core.runtime.player_inputs[slot].opcode = 27;
                let blocked = session
                    .step(
                        guard(&session),
                        GameCommand {
                            abandon_action: Some(AbandonAction::ConfirmAbandon),
                            ..GameCommand::default()
                        },
                    )
                    .unwrap();
                assert!(!blocked.value.source_menu_admission.unwrap().admitted);
                assert!(!blocked.value.return_to_title_requested);
                assert!(
                    !session
                        .backend()
                        .campaign
                        .simulation()
                        .secret_banishment_result()
                );
                // Release the test's occupied input so the following command
                // exercises the positive confirmation in the same menu.
                let live = &mut session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .session
                    .state
                    .live;
                let slot = usize::from(live.core.runtime.local_player_slot);
                live.core.runtime.player_inputs[slot].opcode = 0;
            }
            let observed = session
                .step(
                    guard(&session),
                    GameCommand {
                        abandon_action: Some(action),
                        show_objective: true,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
            assert_eq!(
                observed.value.source_menu_admission.unwrap().admitted,
                admitted
            );
            assert_eq!(observed.value.return_to_title_requested, returns_to_title);
            if admitted {
                assert_eq!(observed.value.objective_textbox_ticks, 0);
            } else {
                assert!(observed.value.objective_textbox_ticks > 0);
            }
            assert_eq!(
                session.backend().completion_status(),
                GameCompletionStatus::InProgress
            );
        }

        let mut keyboard = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::clone(&definition),
            733,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let runtime = &mut keyboard
            .backend_mut()
            .campaign
            .simulation_mut()
            .session
            .state
            .live
            .core
            .runtime;
        runtime.clear_objective_textbox();
        runtime.objective_presentation_phase = 0;
        let slot = usize::from(runtime.local_player_slot);
        runtime.player_inputs[slot].opcode = 27;
        let blocked = keyboard
            .paused_frame_timed(guard(&keyboard), 0, true)
            .unwrap();
        assert_eq!(blocked.value.objective_textbox_ticks, 0);
        keyboard
            .backend_mut()
            .campaign
            .simulation_mut()
            .session
            .state
            .live
            .core
            .runtime
            .player_inputs[slot]
            .opcode = 0;
        let allowed = keyboard
            .paused_frame_timed(guard(&keyboard), 0, true)
            .unwrap();
        assert_eq!(allowed.value.objective_textbox_ticks, 1);

        let mut notification = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            732,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        notification.backend_mut().set_speech_enabled(false);
        // PresentObjective services a pending notification after PlayerEvents
        // clears the old textbox. Its new display lifetime must survive.
        let runtime = &mut notification
            .backend_mut()
            .campaign
            .simulation_mut()
            .session
            .state
            .live
            .core
            .runtime;
        runtime.objective_presentation_phase = 1;
        runtime.objective_presentation_palette_mod = 3;
        let observed = notification
            .step(
                guard(&notification),
                GameCommand {
                    abandon_action: Some(AbandonAction::OpenAbandonConfirmation),
                    show_objective: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert!(observed.value.source_menu_admission.unwrap().admitted);
        assert_eq!(observed.value.objective_textbox_ticks, 200);

        // While the confirmation remains open, held O is not processed by
        // either source outer-frame branch. It must not replace the freshly
        // issued notification with a one-tick keyboard display.
        let paused = notification
            .paused_frame_timed(guard(&notification), 0, true)
            .unwrap();
        assert_eq!(paused.value.objective_textbox_ticks, 199);
        let confirm = notification
            .step(
                guard(&notification),
                GameCommand {
                    abandon_action: Some(AbandonAction::ConfirmAbandon),
                    show_objective: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        assert!(confirm.value.source_menu_admission.unwrap().admitted);
        assert_eq!(confirm.value.objective_textbox_ticks, 198);
    }
