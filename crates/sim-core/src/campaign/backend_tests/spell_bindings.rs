

    #[test]
    fn campaign_backend_level_one_fireball_cost_rejects_when_authored_above_player_mana() {
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let baseline = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            62,
            Mc2CampaignInputs::new(&root),
        ).unwrap();
        assert_eq!(baseline.backend().campaign.simulation().spell_menu_help(0).unwrap().tier_mana_costs,
            [100, 250, 2_500]);
        let workspace_root = temporary_workspace_path("campaign-fireball-cost-1100");
        let store =
            WorkspaceStore::create(&workspace_root, "campaign-fireball-authoring", base.clone())
                .unwrap();
        let authored = publish_fireball_mana_cost(
            &store,
            &catalog,
            &base,
            "publish-fireball-cost-1100",
            1_100,
        );
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(authored),
            62,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let fireball_price = |session: &GameSession<Mc2CampaignBackend>| {
            let simulation = session.backend().campaign.simulation();
            let slot = simulation.shared_spells().local_player().enabled_spell_holders[0];
            simulation.entities()[usize::from(slot)].max_mana
        };
        assert_eq!(fireball_price(&session), 1_100);
        let simulation = session.backend().campaign.simulation();
        assert_eq!(simulation.spell_menu_help(0).unwrap().tier_mana_costs, [1_100; 3]);
        let live = &simulation.session.state.live;
        let local = live.shared_spells.local_player().entity_index;
        assert_eq!(live.source_spell_profile(0, 2, local).unwrap().max_mana, 1_100);
        assert_eq!(live.source_spell_profile(0, 2, local.wrapping_add(1)).unwrap().max_mana, 2_500);
        session.step(guard(&session), GameCommand {
            assign_spell: Some(SpellAssignment {
                spell_id: SemanticId::parse("spell.fireball").unwrap(),
                tier: 0,
                hand: SpellAssignmentHand::Left,
                holder_actor: None,
            }),
            ..GameCommand::default()
        }).unwrap();
        assert_eq!(fireball_price(&session), 1_100);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .mana,
            1_000
        );
        let mana_regen_before = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .player_entity()
            .mana_regen;
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_left: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(player_spell_projectile_count(&session), 0);
        assert_eq!(
            compatibility.shared_spells().player_entity().mana_regen,
            mana_regen_before,
            "insufficient mana must not publish a source charge"
        );
        assert!(
            compatibility
                .effect_journal()
                .records()
                .iter()
                .any(|record| matches!(
                    record.effect,
                    CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::NotEnoughMana,
                        ..
                    })
                ))
        );

        session.reset(guard(&session)).unwrap();
        assert_level_one_fireball_cost_mirrors(&session, 1_100);
        assert_eq!(player_spell_projectile_count(&session), 0);
        session.backend_mut().campaign.simulation_mut().stage_no_castle_retry_for_test();
        session.reset(guard(&session)).unwrap();
        assert_eq!(fireball_price(&session), 1_100);
        // The carried retry baseline remains source-unbound across another
        // reset and when the published change is undone.
        session.reset(guard(&session)).unwrap();
        assert_eq!(fireball_price(&session), 1_100);
        session.reopen(guard(&session), Arc::new(base)).unwrap();
        assert_eq!(fireball_price(&session), 100);
        assert_eq!(session.backend().campaign.simulation().spell_menu_help(0).unwrap().tier_mana_costs,
            [100, 250, 2_500]);
        std::fs::remove_dir_all(workspace_root).unwrap();
        // No-Claim: this is the same real Level 1 activation boundary as the
        // accepted-cost gate. It does not prove arbitrary mana sources,
        // mid-session edits, higher tiers, or other spell families.
    }

    #[test]
    fn campaign_backend_speed_binding_reaches_acquired_public_cast_and_reset() {
        fn holder_timers(simulation: &crate::campaign::Mc2Simulation, slot: u16) -> (i16, i16) {
            let shared = simulation.shared_spells();
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|row| row.index == slot)
                .expect("acquired Speed holder");
            (holder.active_value, holder.activation_value as i16)
        }
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = generated.join("mc-bhq8-level1-collision-v5-night");
        let cache = generated.join("mc-oi62-environment-level1-v2");
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign_with_owner_cache(&root, &cache, &catalog).unwrap();
        let workspace = temporary_workspace_path("campaign-speed-multiplier");
        let store =
            WorkspaceStore::create(&workspace, "campaign-speed-authoring", base.clone()).unwrap();
        let change = ChangeSetBuilder::new(
            "campaign-speed-authoring",
            &base,
            "speed-tier0-multiplier",
            RequestedTiming::SessionReset,
        )
        .set_integer(IntegerParameter::SpeedTier0Multiplier, 65_541)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change.clone()).unwrap();
        assert!(validation.accepted, "{:?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let authored = store.active_definition().unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base),
            61,
            Mc2CampaignInputs::with_owner_cache(&root, &cache),
        )
        .unwrap();
        let default_receipt = crate::campaign::state::CampaignDefinition::from_simulation(
            session.backend().campaign.simulation(),
        )
        .identity_receipt;
        session.reopen(guard(&session), Arc::new(authored)).unwrap();
        let authored_definition = crate::campaign::state::CampaignDefinition::from_simulation(
            session.backend().campaign.simulation(),
        );
        assert_eq!(authored_definition.speed_multipliers, [65_541, 3, 4]);
        assert_ne!(authored_definition.identity_receipt, default_receipt);

        let (holder_slot, player_slot, minimum_speed) = {
            let simulation = session.backend_mut().campaign.simulation_mut();
            simulation
                .activate_authored_group_prerequisite_for_test(11)
                .unwrap();
            let pickup = simulation
                .world_objects()
                .spell_pickups()
                .iter()
                .find(|source| source.authored_index == 100)
                .copied()
                .expect("authored Speed pickup");
            let player = simulation.state.entity_index;
            simulation
                .set_entity_position(player, pickup.position)
                .unwrap();
            (
                pickup.source_entity_index,
                player,
                i16::from_le_bytes(
                    simulation.entities()[usize::from(player)].record[136..138]
                        .try_into()
                        .unwrap(),
                ),
            )
        };
        for _ in 0..8 {
            if session.backend().campaign.simulation().players()[0].enabled_spell_holders[3]
                == holder_slot
            {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert_eq!(
            session.backend().campaign.simulation().players()[0].enabled_spell_holders[3],
            holder_slot
        );
        {
            let simulation = session.backend_mut().campaign.simulation_mut();
            simulation
                .fixture_shared_spells_mut()
                .set_local_player_mana_for_test(10_000);
            let parent =
                &mut simulation.session.state.live.arena.entities[usize::from(player_slot)];
            parent.mana = 10_000;
            parent.record[148..152].copy_from_slice(&10_000_i32.to_le_bytes());
            if let Some(fire) = simulation
                .session
                .state
                .live
                .core
                .context
                .spell_fire
                .as_mut()
            {
                fire.caster.mana = 10_000;
            }
            simulation
                .set_entity_position(
                    player_slot,
                    crate::Position {
                        x: 0x6000,
                        y: 0x6000,
                        z: 10_000,
                    },
                )
                .unwrap();
        }
        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.speed").unwrap()),
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let (active, activation) =
            holder_timers(session.backend().campaign.simulation(), holder_slot);
        if active == activation {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let simulation = session.backend().campaign.simulation();
        assert_eq!(holder_timers(simulation, holder_slot).0, activation - 1);
        assert_eq!(simulation.state.target_speed, minimum_speed.wrapping_mul(6));
        assert_eq!(simulation.state.actual_speed, minimum_speed.wrapping_mul(6));
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let simulation = session.backend().campaign.simulation();
        assert_eq!(simulation.state.target_speed, minimum_speed.wrapping_mul(5));
        assert_eq!(simulation.state.actual_speed, minimum_speed.wrapping_mul(5));

        session.reset(guard(&session)).unwrap();
        let restored = crate::campaign::state::CampaignDefinition::from_simulation(
            session.backend().campaign.simulation(),
        );
        assert_eq!(restored.speed_multipliers, [65_541, 3, 4]);
        assert_eq!(
            restored.identity_receipt,
            authored_definition.identity_receipt
        );
        // Carry admission is a destination-entry operation; Level 1 already
        // has its direct-start holders. Use the established Level 2 entry
        // constructor before any destination holder allocation.
        let destination_root = generated.join("level2-day-block32-campaign-v2");
        let destination_base = load_mc2_campaign(&destination_root, &catalog).unwrap();
        let destination_workspace = temporary_workspace_path("campaign-speed-carry");
        let destination_store = WorkspaceStore::create(
            &destination_workspace,
            "campaign-speed-carry",
            destination_base.clone(),
        )
        .unwrap();
        let change = ChangeSetBuilder::new(
            "campaign-speed-carry",
            &destination_base,
            "speed-carry-multiplier",
            RequestedTiming::SessionReset,
        )
        .set_integer(IntegerParameter::SpeedTier0Multiplier, 65_541)
        .build()
        .unwrap();
        let validation = destination_store
            .validate(&catalog, change.clone())
            .unwrap();
        assert!(validation.accepted, "{:?}", validation.diagnostics);
        destination_store
            .apply(
                &catalog,
                change,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let mut destination = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(destination_store.active_definition().unwrap()),
            62,
            Mc2CampaignInputs::new(&destination_root),
        )
        .unwrap();
        let before_carry = crate::campaign::state::CampaignDefinition::from_simulation(
            destination.backend().campaign.simulation(),
        );
        let carried = vec![SpellKind::Speed];
        assert_ne!(
            destination
                .backend()
                .semantic_spell_state_for_test()
                .unwrap(),
            (carried.clone(), Some(SpellKind::Speed))
        );
        destination
            .backend_mut()
            .install_semantic_spell_carry_for_test(carried, Some(SpellKind::Speed))
            .unwrap();
        let after_carry = crate::campaign::state::CampaignDefinition::from_simulation(
            destination.backend().campaign.simulation(),
        );
        assert_eq!(after_carry.speed_multipliers, [65_541, 3, 4]);
        assert_eq!(after_carry.identity_receipt, before_carry.identity_receipt);
    }

    #[test]
    fn campaign_backend_speed_binding_survives_same_revision_replay() {
        use crate::game_runtime::GameRuntime;

        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let root = generated.join("mc-bhq8-level1-collision-v5-night");
        let cache = generated.join("mc-oi62-environment-level1-v2");
        let resolver = Mc2RuntimePackageResolver::load([
            Mc2CampaignInputs::with_owner_cache(&root, &cache),
            Mc2CampaignInputs::new(
                generated.join("mc-cf02-campaign-package-v2-b/qualified-level2"),
            ),
            Mc2CampaignInputs::new(
                generated.join("mc-cf14-campaign-package-v1-a/qualified-level3"),
            ),
        ])
        .unwrap();
        let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(891).unwrap();
        let runtime_guard = runtime.identity().guard();
        let loading = resolver.new_game(&mut runtime, runtime_guard).unwrap();
        resolver
            .open_pending(&mut runtime, loading.guard(), 891)
            .unwrap();
        let base = runtime.session().unwrap().definition().as_ref().clone();
        let catalog = default_catalog().unwrap();
        let workspace = temporary_workspace_path("campaign-speed-replay");
        let store =
            WorkspaceStore::create(&workspace, "campaign-speed-replay", base.clone()).unwrap();
        let change = ChangeSetBuilder::new(
            "campaign-speed-replay",
            &base,
            "speed-replay-value",
            RequestedTiming::SessionReset,
        )
        .set_integer(IntegerParameter::SpeedTier1Multiplier, -7)
        .build()
        .unwrap();
        let validation = store.validate(&catalog, change.clone()).unwrap();
        assert!(validation.accepted, "{:?}", validation.diagnostics);
        store
            .apply(
                &catalog,
                change,
                &validation.receipt_hash,
                PublicationFault::None,
            )
            .unwrap();
        let authored = Arc::new(store.active_definition().unwrap());
        {
            let session = runtime.session_mut().unwrap();
            session.reopen(guard(session), authored.clone()).unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let expected = runtime.session().unwrap().snapshot().value;
        let saved = resolver.save_replay(&runtime).unwrap();
        let mut restored = GameRuntime::<Mc2CampaignBackend>::title(892).unwrap();
        let guard = restored.identity().guard();
        resolver
            .load_replay(&mut restored, guard, 892, &saved)
            .unwrap();
        let restored_session = restored.session().unwrap();
        assert_eq!(
            restored_session.definition().definition_hash(),
            authored.definition_hash()
        );
        assert_eq!(restored_session.snapshot().value, expected);
        assert_eq!(
            crate::campaign::state::CampaignDefinition::from_simulation(
                restored_session.backend().campaign.simulation()
            )
            .speed_multipliers,
            [2, -7, 4]
        );
    }

    #[test]
    fn campaign_definitions_without_a_local_fireball_holder_reject_cost_publication() {
        let catalog = default_catalog().unwrap();
        for (label, root) in [
            ("level-two", descriptor_fixture_path()),
            ("level-three", level_three_descriptor_fixture_path()),
        ] {
            let base = load_mc2_campaign(&root, &catalog).unwrap();
            assert!(base.required_capabilities().iter().all(|requirement| {
                requirement.id.as_str() != FIREBALL_MANA_COST_CAPABILITY_ID
            }));
            let workspace_root = temporary_workspace_path(label);
            let store = WorkspaceStore::create(
                &workspace_root,
                "campaign-fireball-authoring",
                base.clone(),
            )
            .unwrap();
            let before = store.state_bytes().unwrap();
            let change_set = ChangeSetBuilder::new(
                "campaign-fireball-authoring",
                &base,
                "unsupported-fireball-cost",
                RequestedTiming::SessionReset,
            )
            .set_integer(IntegerParameter::FireballManaCost, 200)
            .build()
            .unwrap();
            let rejected = store.validate(&catalog, change_set).unwrap();
            assert!(!rejected.accepted);
            assert_eq!(rejected.diagnostics[0].code, "DEPENDENCY_FAILED");
            assert_eq!(store.state_bytes().unwrap(), before);
            std::fs::remove_dir_all(workspace_root).unwrap();
        }
        // No-Claim: this proves package-conditional publication refusal only;
        // it does not add Fireball acquisition or ownership to Level 2/3.
    }


    #[test]
    fn published_hosted_speed_jar_acquires_prices_and_casts_through_original_runtime() {
        use sim_definition::{DefinitionOperation, authored_world::EntityClassProperties};
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let inputs = Mc2CampaignInputs::new(&root);
        let original = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(base.clone()), 72, inputs.clone(),
        ).unwrap();
        let original_spells = original.backend().campaign.simulation().shared_spells();
        assert_eq!(original_spells.local_player().enabled_spell_holders[3], 0);
        assert_eq!(
            original.backend().campaign.simulation().spell_menu_help(3).unwrap().tier_mana_costs,
            [1_000, 2_500, 5_000],
        );
        let start = original.backend().campaign.simulation().state.position;
        let entity = sim_definition::level_definition::LevelEntityId::parse("entity.hosted_speed").unwrap();
        let workspace = temporary_workspace_path("campaign-hosted-speed");
        let limits = crate::campaign::hosted_placement_limits(&root, &base).unwrap();
        let store = WorkspaceStore::create_with_hosted_placement_limits(
            &workspace, "campaign-hosted-speed", base.clone(), limits,
        ).unwrap();
        let change = ChangeSetBuilder::new(
            "campaign-hosted-speed", &base, "place-speed", RequestedTiming::SessionReset,
        ).operation(DefinitionOperation::CreateEntity {
            entity,
            kind: LevelEntityKind::SpellPickup(SpellKind::Speed),
            position: TilePosition { x: start.x >> 8, y: start.y >> 8 },
            properties: EntityClassProperties::SpellPickup,
        }).operation(DefinitionOperation::SetSpellManaCost {
            spell: SpellKind::Speed, tier: 0, mana_cost: 173,
        }).operation(DefinitionOperation::SetSpellManaCost {
            spell: SpellKind::Speed, tier: 1, mana_cost: 913,
        }).build().unwrap();
        let validation = store.validate(&catalog, change.clone()).unwrap();
        assert!(validation.accepted, "{:?}", validation.diagnostics);
        store.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
        let authored = Arc::new(store.active_definition().unwrap());
        let mut session = GameSession::open(&Mc2CampaignAdapter, authored.clone(), 73, inputs.clone()).unwrap();
        let (slot, player) = {
            let simulation = session.backend_mut().campaign.simulation_mut();
            let pickup = *simulation.world_objects().spell_pickups().iter().find(|row| {
                usize::from(row.authored_index) >= crate::mission_content::authored_feature::AUTHORED_FEATURE_COUNT
            }).expect("published pickup exists in the original arena");
            let player = simulation.state.entity_index;
            simulation.set_entity_position(player, pickup.position).unwrap();
            (pickup.source_entity_index, player)
        };
        for _ in 0..8 {
            if session.backend().campaign.simulation().shared_spells()
                .local_player().enabled_spell_holders[3] == slot {
                break;
            }
            session.step(guard(&session), GameCommand::default()).unwrap();
        }
        let simulation = session.backend_mut().campaign.simulation_mut();
        assert_eq!(simulation.shared_spells().local_player().enabled_spell_holders[3], slot);
        let mut altitude = simulation.state.position;
        altitude.z = altitude.z.saturating_add(8_192);
        simulation.set_entity_position(player, altitude).unwrap();
        let speed = session.snapshot().value.player_spells.into_iter()
            .find(|spell| spell.id == SpellKind::Speed.semantic_id()).unwrap();
        assert_eq!(speed.mana_cost, 173);
        assert_eq!(speed.menu_help.unwrap().tier_mana_costs, [173, 913, 5_000]);
        assert!(speed.holder_actor.is_some());
        session.step(guard(&session), GameCommand {
            assign_spell: Some(SpellAssignment {
                spell_id: speed.id,
                tier: 0,
                hand: SpellAssignmentHand::Left,
                holder_actor: speed.holder_actor,
            }),
            ..GameCommand::default()
        }).unwrap();
        let before_mana = session.backend().campaign.simulation().shared_spells().player_entity().mana;
        assert!(before_mana >= speed.mana_cost);
        session.step(guard(&session), GameCommand { cast_left: true, ..GameCommand::default() }).unwrap();
        let cast_sound = |session: &GameSession<Mc2CampaignBackend>| {
            session.backend().campaign.simulation().effect_journal().records().iter().any(|record| {
                record.audio.is_some()
                    && record.audio_cue.map(crate::campaign::journal::CampaignAudioCue::spell_role)
                        == Some(sim_definition::CampaignSpellAudioRole::SpeedCast)
                    && matches!(
                        record.effect,
                        CampaignEffect::Flight(FlightEvent::PrepareSound {
                            audio_site: crate::MissionAudioSite::SpeedSpellActivation,
                            ..
                        })
                    )
            })
        };
        for _ in 0..3 {
            if cast_sound(&session) {
                break;
            }
            session.step(guard(&session), GameCommand::default()).unwrap();
        }
        assert!(cast_sound(&session));
        let simulation = session.backend().campaign.simulation();
        assert_ne!(simulation.state.actual_speed, 0);
        let first_pulse = simulation.shared_spells().player_entity().mana_regen;
        if first_pulse < 0 {
            assert_eq!(first_pulse, -173);
        }
        let charged = simulation.shared_spells().player_entity();
        assert!(charged.mana == before_mana - speed.mana_cost || charged.mana_regen == -speed.mana_cost);
        let cold = GameSession::open(&Mc2CampaignAdapter, authored, 74, inputs).unwrap();
        assert_eq!(
            cold.backend().campaign.simulation().spell_menu_help(3).unwrap().tier_mana_costs,
            [173, 913, 5_000],
        );
        assert!(cold.backend().campaign.simulation().world_objects().spell_pickups().iter().any(|row| {
            row.family == 3 && usize::from(row.authored_index) >= crate::mission_content::authored_feature::AUTHORED_FEATURE_COUNT
        }));
        std::fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn published_fireball_power_reaches_original_held_and_unowned_source_rows() {
        use sim_definition::{DefinitionOperation, authored_world::EntityClassProperties};
        use crate::game_session::{SpellAssignment, SpellAssignmentHand};

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let inputs = Mc2CampaignInputs::new(&root);
        let original = GameSession::open(&Mc2CampaignAdapter, Arc::new(base.clone()), 76, inputs.clone()).unwrap();
        let start = original.backend().campaign.simulation().state.position;
        let workspace = temporary_workspace_path("campaign-spell-power");
        let limits = crate::campaign::hosted_placement_limits(&root, &base).unwrap();
        let store = WorkspaceStore::create_with_hosted_placement_limits(
            &workspace, "campaign-spell-power", base.clone(), limits,
        ).unwrap();
        let change = ChangeSetBuilder::new(
            "campaign-spell-power", &base, "fireball-power", RequestedTiming::SessionReset,
        ).operation(DefinitionOperation::CreateEntity {
            entity: sim_definition::level_definition::LevelEntityId::parse("entity.hosted_fireball").unwrap(),
            kind: LevelEntityKind::SpellPickup(SpellKind::Fireball),
            position: TilePosition { x: (start.x >> 8).wrapping_add(4) & 255, y: start.y >> 8 },
            properties: EntityClassProperties::SpellPickup,
        }).operation(DefinitionOperation::SetSpellPower {
            spell: SpellKind::Fireball, tier: 0, power: 143,
        }).operation(DefinitionOperation::SetSpellManaCost {
            spell: SpellKind::Fireball, tier: 0, mana_cost: 233,
        }).build().unwrap();
        let validation = store.validate(&catalog, change.clone()).unwrap();
        assert!(validation.accepted, "{:?}", validation.diagnostics);
        store.apply(&catalog, change, &validation.receipt_hash, PublicationFault::None).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, Arc::new(store.active_definition().unwrap()), 76, inputs,
        ).unwrap();
        let simulation = session.backend().campaign.simulation();
        let player = simulation.shared_spells().local_player().entity_index;
        let holder = simulation.shared_spells().local_player().enabled_spell_holders[0];
        assert_eq!(simulation.entities()[usize::from(holder)].subspell_index, 143);
        let jar = simulation.world_objects().spell_pickups().iter()
            .find(|row| usize::from(row.authored_index) >= crate::mission_content::authored_feature::AUTHORED_FEATURE_COUNT)
            .unwrap().source_entity_index;
        let jar_row = &simulation.entities()[usize::from(jar)];
        assert_eq!(jar_row.source_spell_parent_entity_index(), 0);
        assert_eq!(jar_row.subspell_index, 143);
        let menu = session.snapshot().value.player_spells;
        assert_eq!(menu.iter().map(|row| row.menu_slot).collect::<std::collections::BTreeSet<_>>().len(), 26);
        let row = menu.into_iter().find(|row| row.id == SpellKind::Fireball.semantic_id()).unwrap();
        assert_eq!(row.published_tier_powers, Some([Some(143), None, None]));
        assert_eq!(row.mana_cost, 233);
        session.step(guard(&session), GameCommand {
            assign_spell: Some(SpellAssignment {
                spell_id: row.id, tier: 0, hand: SpellAssignmentHand::Left, holder_actor: row.holder_actor,
            }),
            ..GameCommand::default()
        }).unwrap();
        let before = session.backend().campaign.simulation().shared_spells().player_entity().mana;
        session.step(guard(&session), GameCommand { cast_left: true, ..GameCommand::default() }).unwrap();
        assert!(session.backend().campaign.simulation().world_objects().fireball_projectiles().iter()
            .any(|shot| shot.owner_entity_index == player && shot.source_subspell_index == 143));
        session.step(guard(&session), GameCommand::default()).unwrap();
        let after = session.backend().campaign.simulation().shared_spells().player_entity().mana;
        assert_eq!(before - after, 233);
        std::fs::remove_dir_all(workspace).unwrap();
    }
