

    /// Original Level2 source chain: enter11 -> leave41 -> enter42 ->
    /// leave64 -> enter65. These are five fixed player-only poses and normal
    /// neutral public turns, not forced group/objective completion. Every
    /// authored group (including its other actors) is published unchanged.
    fn activate_original_level_two_scroll_group(session: &mut GameSession<Mc2CampaignBackend>) {
        use crate::campaign::schedule::ScheduleReceipt;
        let features = session
            .backend()
            .campaign
            .simulation()
            .mission()
            .authored_features()
            .to_vec();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class14()
                .iter()
                .all(|row| row.authored_index != 248)
        );
        for (authored, model, parent_group, group, inside) in [
            (11_u16, 0_u8, 0_i16, 1_u16, true),
            (41, 1, 1, 2, false),
            (42, 0, 2, 3, true),
            (64, 1, 3, 4, false),
            (65, 0, 4, 5, true),
        ] {
            let feature = features[usize::from(authored)];
            assert_eq!(
                (
                    feature.kind,
                    feature.subtype,
                    feature.activation_group,
                    feature.stage_tag
                ),
                (11, i16::from(model), parent_group, group as i16)
            );
            let sim = session.backend().campaign.simulation();
            let (slot, position, phase, width, depth) = if authored == 11 {
                let row = sim
                    .entities()
                    .iter()
                    .find(|row| {
                        row.active
                            && row.class == 11
                            && row.model == model
                            && row.source_id == group
                            && (row.position.x >> 8, row.position.y >> 8)
                                == (feature.tile_x, feature.tile_y)
                    })
                    .expect("actual frame-zero switch11 carrier");
                (
                    row.index,
                    row.position,
                    row.phase,
                    i16::from_le_bytes(row.record_bytes()[88..90].try_into().unwrap()),
                    i16::from_le_bytes(row.record_bytes()[90..92].try_into().unwrap()),
                )
            } else {
                let row = sim
                    .world_objects()
                    .authored_switch_producers()
                    .iter()
                    .find(|row| row.active && row.authored_index == authored)
                    .expect("preceding ordinary group must construct the next original controller");
                assert_eq!(
                    (row.source_class, row.model, row.action, row.stage_tag),
                    (11, model, model, group)
                );
                (
                    row.source_entity_index,
                    row.position,
                    row.phase,
                    row.word_10.cast_unsigned().wrapping_shl(8).cast_signed(),
                    row.word_10.cast_unsigned().wrapping_shl(8).cast_signed(),
                )
            };
            let handle = sim.source_arena().handle(slot).unwrap();
            let player = sim.state.entity_index;
            let player_row = &sim.entities()[usize::from(player)];
            let half_width =
                i16::from_le_bytes(player_row.record_bytes()[88..90].try_into().unwrap());
            let half_depth =
                i16::from_le_bytes(player_row.record_bytes()[90..92].try_into().unwrap());
            let mut pose = position;
            if !inside {
                pose.x = pose.x.wrapping_add(16_384);
            }
            pose.z = sim
                .canonical_terrain()
                .ground_height(pose)
                .checked_add(sim.profile().ground_clearance)
                .unwrap();
            assert_eq!(
                crate::combat::collision::source_entities_overlap_xy(
                    position, width, depth, pose, half_width, half_depth
                ),
                inside,
                "fixed entry/exit pose must satisfy this actual source controller"
            );
            assert!(!sim.canonical_terrain().cave_collision_blocked(pose));
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player, pose)
                .unwrap();
            let expected = features
                .iter()
                .filter(|row| row.kind != 0 && row.activation_group == group as i16)
                .map(|row| row.index)
                .collect::<Vec<_>>();
            let mut fired = false;
            for turn in 0..16 {
                // eight-phase cadence plus one deferred birth cycle
                session
                    .advance(guard(session), GameCommand::default())
                    .unwrap();
                let sim = session.backend().campaign.simulation();
                assert!(
                    sim.dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "group{group} turn{turn}: {:?}",
                    sim.dispatch_events()
                );
                if let Some(actual) = sim.dispatch_events().iter().find_map(|event| match event {
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot,
                        group: actual,
                        authored_indices,
                        ..
                    } if *source_slot == slot && *actual == group => Some(authored_indices),
                    _ => None,
                }) {
                    assert_eq!(
                        actual.as_ref(),
                        expected.as_slice(),
                        "complete original group must be consumed in source order"
                    );
                    assert!(sim.cf10_production_schedule_receipts().iter().any(|receipt|
                        matches!(receipt,ScheduleReceipt::CallbackCompleted { slot:current,selector,.. }
                            if *current==slot && (authored==11 || selector.observed_dynamic_handle()==Some(handle)))));
                    fired = true;
                    eprintln!(
                        "real Level2 row{authored} {handle:?} phase{phase} fixedinside{inside} -> group{group} turn{turn}"
                    );
                    break;
                }
            }
            assert!(fired, "actual row{authored} must publish group{group}");
        }
        let sim = session.backend().campaign.simulation();
        for authored in 248..=251 {
            let row = sim
                .world_objects()
                .authored_class14()
                .iter()
                .find(|row| row.active && row.authored_index == authored)
                .expect("four real group5 scrolls");
            assert_eq!((row.model, row.action, row.particle), (5, 10, 280));
            assert!(sim.source_arena().handle(row.source_entity_index).is_some());
            let presentations = sim.campaign_entity_presentations(0).unwrap();
            let current = presentations.iter().find(|dto| dto.entity_index == row.source_entity_index);
            assert!(current.is_some_and(|dto| dto.render_parameter_index == 280),
                "actual authored{authored} typed{row:?} handle{:?} raw-shadow{:?} DTO{current:?}",
                sim.source_arena().handle(row.source_entity_index),
                sim.entities().get(usize::from(row.source_entity_index)));
        }
    }

    #[test]
    fn published_award_reaches_imported_evirith_gor_scroll_and_reclaims_it() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/original-campaign/evirith_gor/package");
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let scroll_tile = TilePosition { x: 7, y: 19 };
        let scroll = base.level_definition().unwrap().entities().iter().find(|entity| {
            entity.position() == scroll_tile
                && entity.experience_scroll().is_some()
                && entity.activation_group().is_none()
        }).unwrap();
        let workspace = temporary_workspace_path("evirith-imported-scroll");
        let store = WorkspaceStore::create(&workspace, "campaign-experience-scroll-award", base.clone()).unwrap();
        let published = publish_experience_scroll_award(&store, &catalog, &base, scroll.id().clone(), 8);
        let mut session = GameSession::open(&Mc2CampaignAdapter, Arc::new(published), 1, Mc2CampaignInputs::new(&root)).unwrap();
        // This retail mission has no local reset holder. Enter with the
        // ordinary learned spell carried from an earlier campaign mission.
        assert_eq!(session.backend_mut().campaign.rebuild_for_spell_carry(&[0], Some(0)).unwrap(), Some(0));
        let sim = session.backend().campaign.simulation();
        let player = sim.state.entity_index;
        let before = sim.shared_spells().spell_experience()[0];
        let source = &sim.entities()[98];
        assert!(crate::world::items::is_experience_scroll(source));
        assert_eq!(sim.session.definition.initial_experience_scroll_award(98), Some(8));
        assert_eq!(sim.session.definition.initial_experience_scroll_award(99), Some(4));
        let phase = source.phase;
        // The two real scrolls are 512 units apart. Approach from the west
        // edge of slot 98's overlap so slot 99 is outside pickup range.
        let position = crate::Position { x: source.position.x - 600, ..source.position };
        session.backend_mut().campaign.simulation_mut().set_entity_position(player, position).unwrap();
        session.step(guard(&session), GameCommand::default()).unwrap();
        let sim = session.backend().campaign.simulation();
        assert_eq!(sim.shared_spells().spell_experience()[0], before + 8);
        let collected = &sim.entities()[98];
        assert!(collected.active && collected.drawing_disabled());
        assert_eq!(collected.phase, phase.wrapping_add(1));
        assert!(sim.shared_spells().pickup_events().iter().any(|event| matches!(event,
            crate::native_world::SpellEvent::ExperienceScrollCollected { source_slot: 98, player_entity_index }
                if *player_entity_index == player)));
        assert!(!sim.entities()[99].drawing_disabled());
        session.step(guard(&session), GameCommand::default()).unwrap();
        let sim = session.backend().campaign.simulation();
        assert!(!sim.world_objects().map_chains().is_linked(98));
        assert!(!crate::world::items::is_experience_scroll(&sim.entities()[98]));
        std::fs::remove_dir_all(&workspace).unwrap();
    }

    #[test]
    fn campaign_backend_binds_real_experience_scroll_award_before_collection_after_reopen_and_reset()
     {
        const AUTHORED_RECORD: u16 = 248;
        const AUTHORED_AWARD: u32 = 8;

        fn collect_scroll(
            session: &mut GameSession<Mc2CampaignBackend>,
            expected_award: i32,
        ) -> ([i32; 26], [i32; 26]) {
            activate_original_level_two_scroll_group(session);
            let scroll = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class14()
                .iter()
                .find(|source| source.authored_index == AUTHORED_RECORD)
                .copied()
                .unwrap();
            assert_eq!(scroll.experience_award, Some(expected_award));
            let compatibility = session.backend().campaign.simulation();
            let before = *compatibility.shared_spells().spell_experience();
            let local_player = compatibility
                .shared_spells()
                .players()
                .iter()
                .find(|player| player.entity_index == compatibility.state.entity_index)
                .unwrap();
            let enabled = local_player.enabled_spell_holders;
            let owner_before = local_player.clone();
            let player_entity = compatibility.state.entity_index;
            let handle = compatibility
                .source_arena()
                .handle(scroll.source_entity_index)
                .unwrap();
            let journal_start = compatibility.effect_journal().records().len();
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player_entity, scroll.position)
                .unwrap();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let compatibility = session.backend().campaign.simulation();
            assert!(
                compatibility
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                compatibility.dispatch_events()
            );
            let after = *compatibility.shared_spells().spell_experience();
            for family in 0..after.len() {
                if enabled[family] == 0 {
                    assert_eq!(after[family], before[family]);
                } else if family == usize::from(crate::spells::castle::source::CASTLE_SPELL_FAMILY) {
                    assert_eq!(
                        after[family],
                        before[family].wrapping_add(expected_award).min(7)
                    );
                } else {
                    assert_eq!(after[family], before[family].wrapping_add(expected_award));
                }
            }
            let owner_after = compatibility
                .shared_spells()
                .players()
                .iter()
                .find(|player| player.entity_index == player_entity)
                .unwrap();
            let mut improved = Vec::new();
            for family in 0..26 {
                let thresholds = crate::native_world::CampaignSpellState::source_spell_tier_thresholds_for_test(family).unwrap();
                let total =
                    owner_before.persistent_spell_experience[family].wrapping_add(after[family]);
                let tier = thresholds
                    .iter()
                    .rposition(|threshold| total >= *threshold)
                    .unwrap_or(0) as i8;
                assert_eq!(owner_after.spell_unlocked_levels[family], tier);
                assert_eq!(
                    owner_after.family_selected_tiers[family],
                    owner_before.family_selected_tiers[family].min(tier)
                );
                if tier != owner_before.spell_unlocked_levels[family]
                    && (owner_before.spell_enabled_flags[family] != 0 || enabled[family] != 0)
                    && (compatibility.canonical_terrain().map_type()
                        == crate::native_world::MapType::Cave
                        || family != 25)
                {
                    improved.push((family as u8, tier));
                }
            }
            let records = &compatibility.effect_journal().records()[journal_start..];
            let mut announced = Vec::new();
            let mut sound63 = 0;
            let mut sound61 = 0;
            for record in records {
                if let CampaignEffect::SharedSpell(SpellEvent::AbilityImproved {
                    source_family,
                    tier,
                }) = record.effect
                {
                    announced.push((source_family, tier));
                }
                if let CampaignEffect::Flight(FlightEvent::PrepareSound {
                    entity_index,
                    player_index,
                    sound_id: sound @ (61 | 63),
                    ..
                }) = record.effect
                {
                    assert_eq!(owner_before.player_color_index(), 0);
                    assert_eq!((entity_index, player_index), (0, -1));
                    let audio = record
                        .audio
                        .expect("real source preparation must reach positional audio consumer");
                    assert!(audio.command.audible);
                    assert_eq!(
                        (
                            audio.command.relative_x,
                            audio.command.relative_y,
                            audio.command.relative_z
                        ),
                        (0, 0, 0)
                    );
                    assert_eq!(
                        (audio.command.volume_q15, audio.command.pan_q16),
                        (0x7fff, 0x7fff)
                    );
                    assert_eq!(
                        (audio.command.sound_flags, audio.command.rate_delta_percent),
                        (0, 0)
                    );
                    if sound == 63 {
                        sound63 += 1;
                    } else {
                        sound61 += 1;
                    }
                }
            }
            assert_eq!(sound63, 1);
            assert_eq!(announced, improved);
            assert_eq!(sound61, improved.len());
            assert_eq!(
                compatibility
                    .source_arena()
                    .handle(scroll.source_entity_index),
                Some(handle)
            );
            let retained = compatibility
                .world_objects()
                .authored_class14()
                .iter()
                .find(|source| source.source_entity_index == scroll.source_entity_index)
                .unwrap();
            assert!(retained.active);
            assert!(!retained.drawing_enabled);
            assert!(
                compatibility
                    .world_objects()
                    .map_chains()
                    .is_linked(scroll.source_entity_index)
            );
            assert!(
                compatibility
                    .campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .all(|dto| dto.entity_index != scroll.source_entity_index)
            );
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            let compatibility = session.backend().campaign.simulation();
            assert!(compatibility.source_arena().resolve(handle).is_none());
            if compatibility
                .source_arena()
                .handle(scroll.source_entity_index)
                .is_none()
            {
                assert!(
                    !compatibility
                        .world_objects()
                        .map_chains()
                        .is_linked(scroll.source_entity_index)
                );
                assert!(
                    compatibility
                        .world_objects()
                        .free_source_slots()
                        .contains(&scroll.source_entity_index)
                );
            }
            (before, after)
        }

        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let scroll =
            sim_definition::adapter::stable_entity_id("item.experience_scroll.at_129_149").unwrap();
        let config = base
            .level_definition()
            .unwrap()
            .entity(&scroll)
            .unwrap()
            .experience_scroll()
            .unwrap();
        assert_eq!(
            (config.default_experience_award(), config.experience_award()),
            (4, 4)
        );

        let workspace_root = temporary_workspace_path("campaign-experience-scroll-award");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-experience-scroll-award",
            base.clone(),
        )
        .unwrap();
        let published = publish_experience_scroll_award(
            &store,
            &catalog,
            &base,
            scroll.clone(),
            AUTHORED_AWARD,
        );
        assert_eq!(
            published
                .level_definition()
                .unwrap()
                .entity(&scroll)
                .unwrap()
                .experience_scroll()
                .unwrap()
                .experience_award(),
            AUTHORED_AWARD
        );

        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            176,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let (_, package_after) = collect_scroll(&mut session, 4);
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let reopened = session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        assert_eq!(
            (
                reopened.identity.generation,
                reopened.identity.definition_revision
            ),
            (2, 2)
        );
        let authored_frame_zero_hash = session.backend().campaign.state_hash();
        let (_, authored_after) = collect_scroll(&mut session, AUTHORED_AWARD as i32);
        assert_ne!(authored_after, package_after);

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session.backend().campaign.state_hash(),
            authored_frame_zero_hash
        );
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class14()
                .is_empty()
        );
        let (_, reset_after) = collect_scroll(&mut session, AUTHORED_AWARD as i32);
        assert_eq!(reset_after, authored_after);

        // Explicit prior-level progression control, not XP earned here. Keep
        // the actual acquired families/selection and alter ONLY Fireball's
        // typed carry row. The real four-XP scroll must cross396->400 itself.
        let mut carried = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            177,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let mut carry = carried.backend().semantic_spell_carry().unwrap();
        assert!(carry.acquired.contains(&SpellKind::Fireball));
        let acquired = carry.acquired.clone();
        let selected = carry.selected;
        carry
            .progression
            .retain(|row| row.spell != SpellKind::Fireball);
        carry.progression.push(Mc2SemanticSpellProgress {
            spell: SpellKind::Fireball,
            persistent_experience: 396,
            runtime_experience: 0,
            unlocked_tier: 0,
            selected_tier: 0,
        });
        carried
            .backend_mut()
            .apply_semantic_spell_carry(&carry)
            .unwrap();
        assert_eq!(carry.acquired, acquired);
        assert_eq!(carry.selected, selected);
        let (before, after) = collect_scroll(&mut carried, 4);
        assert_eq!((before[0], after[0]), (0, 4));
        let owner = carried
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player();
        assert_eq!(
            (
                owner.persistent_spell_experience[0],
                owner.runtime_spell_experience[0],
                owner.spell_unlocked_levels[0]
            ),
            (396, 4, 1)
        );
        let observation = carried.backend().render_observation();
        let fireball = observation
            .player_spells
            .iter()
            .find(|spell| spell.id.as_str() == "spell.fireball")
            .unwrap();
        assert!(fireball.acquired && fireball.unlocked_tier == 1);

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves per-instance Experience Scroll reward publication,
        // real fixed entry/exit group1->5 production, old-session isolation,
        // constructor binding, ordinary XP/tier/audio observation, hide/reclaim,
        // reopen/reset and one declared396 carry prerequisite. It does not
        // prove396earned, remote rewards, save/replay, native UI or wholeLevel2.
    }

    #[test]
    fn campaign_backend_moves_real_experience_scroll_before_ordinary_collection_and_reclaim() {
        const AUTHORED_RECORD: u16 = 248;
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let scroll =
            sim_definition::adapter::stable_entity_id("item.experience_scroll.at_129_149").unwrap();
        let package_tile = TilePosition { x: 129, y: 149 };
        let authored_tile = TilePosition { x: 100, y: 100 };
        let package_entity = base.level_definition().unwrap().entity(&scroll).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-experience-scroll-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-experience-scroll-placement",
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
            "campaign-experience-scroll-placement",
            &base,
            "move-level-two-experience-scroll",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(scroll.clone(), package_tile, authored_tile)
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
                .entity(&scroll)
                .unwrap()
                .position(),
            authored_tile
        );

        activate_original_level_two_scroll_group(&mut session);
        let package_scroll = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == AUTHORED_RECORD)
            .copied()
            .unwrap();
        assert_eq!(
            (
                package_scroll.position.x >> 8,
                package_scroll.position.y >> 8
            ),
            (package_tile.x, package_tile.y)
        );
        let player = session.backend().campaign.simulation().state.entity_index;
        let authored_position = crate::Position {
            x: authored_tile.x << 8,
            y: authored_tile.y << 8,
            z: package_scroll.position.z,
        };
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_position)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .pickup_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    SpellEvent::ExperienceScrollCollected { source_slot, .. }
                        if *source_slot == package_scroll.source_entity_index
                ))
        );
        assert_eq!(session.identity().definition_hash, base.definition_hash());

        let reopened = session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        let compatibility = session.backend().campaign.simulation();
        let authored_feature = compatibility
            .mission()
            .authored_features()
            .iter()
            .find(|feature| feature.index == AUTHORED_RECORD)
            .unwrap();
        assert_eq!(
            (authored_feature.tile_x, authored_feature.tile_y),
            (authored_tile.x, authored_tile.y)
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        activate_original_level_two_scroll_group(&mut session);
        let authored_scroll = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == AUTHORED_RECORD)
            .copied()
            .unwrap();
        assert_eq!(
            (
                authored_scroll.position.x >> 8,
                authored_scroll.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        let experience_before = *session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .spell_experience();
        let compatibility = session.backend().campaign.simulation();
        let scroll_handle = compatibility
            .source_arena()
            .handle(authored_scroll.source_entity_index)
            .unwrap();
        // Read-only snapshots name the actual later producer after its birth
        // receipt arrives. Neither clone is stepped or used to stage state.
        let arena_before_collection = compatibility.source_arena().clone();
        let journal_start = compatibility.effect_journal().records().len();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, authored_scroll.position)
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let collection_schedule = compatibility.cf10_production_schedule_receipts();
        let collection_journal_end = session.backend().campaign.effect_cursor().next_sequence;
        let arena_before_cleanup = compatibility.source_arena().clone();
        assert!(
            compatibility
                .shared_spells()
                .pickup_events()
                .iter()
                .any(|event| {
                    matches!(
                        event,
                        SpellEvent::ExperienceScrollCollected {
                            source_slot,
                            player_entity_index,
                        } if *source_slot == authored_scroll.source_entity_index
                            && *player_entity_index == player
                    )
                })
        );
        assert_ne!(
            compatibility.shared_spells().spell_experience(),
            &experience_before
        );
        let retained = compatibility
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.source_entity_index == authored_scroll.source_entity_index)
            .unwrap();
        assert!(retained.active);
        assert!(!retained.drawing_enabled);
        assert_eq!(retained.phase, authored_scroll.phase.wrapping_add(1));
        assert_eq!(
            compatibility
                .source_arena()
                .handle(authored_scroll.source_entity_index),
            Some(scroll_handle)
        );
        assert!(
            compatibility
                .world_objects()
                .map_chains()
                .is_linked(authored_scroll.source_entity_index)
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert!(
            !compatibility
                .world_objects()
                .authored_class14()
                .iter()
                .any(|source| source.source_entity_index == authored_scroll.source_entity_index)
        );
        let arena = compatibility.source_arena();
        let current = arena.handle(authored_scroll.source_entity_index);
        let source_events = &compatibility.effect_journal().records()[journal_start..];
        eprintln!(
            "scroll retirement old{scroll_handle:?} current{current:?} current-kind{:?} raw-shadow{:?} events{:?}",
            current.and_then(|handle| arena.resolve(handle)),
            compatibility
                .entities()
                .get(usize::from(authored_scroll.source_entity_index))
                .map(|row| (row.active, row.class, row.model, row.action, row.position)),
            source_events
                .iter()
                .filter_map(|record| match &record.effect {
                    CampaignEffect::Dispatch(Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot,
                        group,
                        authored_indices,
                        ..
                    }) => Some((*source_slot, *group, authored_indices.as_ref())),
                    _ => None,
                })
                .collect::<Vec<_>>()
        );
        assert!(
            arena.resolve(scroll_handle).is_none(),
            "the collected generation must retire"
        );
        let chains = compatibility.world_objects().map_chains();
        assert!(
            !chains
                .entity_chain(
                    (authored_scroll.position.x >> 8) as u8,
                    (authored_scroll.position.y >> 8) as u8
                )
                .contains(&authored_scroll.source_entity_index),
            "the original scroll cell must lose the retired address"
        );
        if let Some(replacement) = current {
            // One increment binds the unique post-cursor birth receipt to
            // THIS replacement, excluding an intervening retired incarnation.
            assert_eq!(
                replacement.generation,
                scroll_handle.generation.checked_add(1).unwrap()
            );
            let row = compatibility
                .world_objects()
                .spheres()
                .iter()
                .find(|row| row.active && row.source_entity_index == replacement.source_slot)
                .expect("a linked replacement requires its actual admitted current carrier");
            let births = source_events
                .iter()
                .filter_map(|record| match &record.effect {
                    CampaignEffect::Dispatch(Mc2DispatchEvent::Economy {
                        source_slot,
                        event:
                            crate::native_world::EconomyEvent::ManaSphereSpawned {
                                sphere_id,
                                source_entity_index,
                                mana,
                            },
                        ..
                    }) if *sphere_id == row.id => {
                        Some((record.sequence, *source_slot, *source_entity_index, *mana))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            eprintln!("replacement {replacement:?} actual sphere{row:?} birth-receipts{births:?}");
            assert_eq!(
                births.len(),
                1,
                "exactly one new constructor receipt must bind this generation"
            );
            let (birth_sequence, callback_slot, parent_slot, birth_mana) = births[0];
            assert_eq!(row.id, u32::from(replacement.source_slot));
            assert_eq!((row.action, row.mana), (41, birth_mana));
            let cleanup_schedule = compatibility.cf10_production_schedule_receipts();
            // A later birth must bind to its own pass, not an earlier visit
            // of the same address in the preceding collection turn.
            let birth_schedule = if birth_sequence < collection_journal_end {
                &collection_schedule
            } else {
                &cleanup_schedule
            };
            let producer = birth_schedule.iter().find(|receipt|
                matches!(receipt,crate::campaign::schedule::ScheduleReceipt::CallbackCompleted {
                    slot,pass:crate::campaign::schedule::SourcePass::UpdateEntities,.. }
                    if *slot==callback_slot)).expect("actual birth must have its real producing callback");
            eprintln!("actual sphere birthseq{birth_sequence} collection-end{collection_journal_end} trigger{parent_slot} producing callback{producer:?}");
            for (label, snapshot) in [
                ("beforecollection", &arena_before_collection),
                ("beforecleanup", &arena_before_cleanup),
                ("after", arena),
            ] {
                let handle = snapshot.handle(parent_slot);
                eprintln!(
                    "sphere parent {label} handle{handle:?} kind{:?} target{:?}",
                    handle.and_then(|handle| snapshot.resolve(handle)),
                    crate::native_world::source_target::read(
                        snapshot,
                        crate::native_world::source_target::Context::default(),
                        parent_slot
                    )
                );
            }
            let position = row.position;
            assert!(chains.is_linked(replacement.source_slot));
            assert!(
                chains
                    .entity_chain((position.x >> 8) as u8, (position.y >> 8) as u8)
                    .contains(&replacement.source_slot)
            );
            assert!(
                !compatibility
                    .world_objects()
                    .free_source_slots()
                    .contains(&replacement.source_slot)
            );
            let target = crate::native_world::source_target::read(
                arena,
                crate::native_world::source_target::Context::default(),
                replacement.source_slot,
            )
            .unwrap()
            .unwrap();
            assert_eq!(
                (
                    target.active,
                    target.class,
                    target.model,
                    target.position,
                    target.life
                ),
                (true, 10, 39, position, row.life)
            );
            assert!(
                compatibility
                    .campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .any(|dto| dto.entity_index == replacement.source_slot
                        && dto.render_parameter_index == row.particle_index
                        && dto.position == position)
            );
        } else {
            assert!(!chains.is_linked(authored_scroll.source_entity_index));
            assert!(
                compatibility
                    .world_objects()
                    .free_source_slots()
                    .contains(&authored_scroll.source_entity_index)
            );
        }

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == AUTHORED_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        assert!(reset.world_objects().authored_class14().is_empty());

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves package-bound Experience Scroll placement
        // authoring through explicit reopen/reset, the shared authored-feature
        // constructor, real fixed-entry/exit group1->5 production, and one XP
        // pickup/hide/reclaim chain with exact admitted reuse if it occurs.
        // It does not prove every scroll's pickup, whole Level2, other items,
        // save/replay or Unity rendering.
    }

    #[test]
    fn campaign_backend_moves_real_exit_portal_and_action12_turns_to_authored_target() {
        const PORTAL_RECORD: u16 = 132;
        const TRIGGER_RECORD: u16 = 137;
        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let portal_id =
            sim_definition::adapter::stable_entity_id("scenery.exit_portal.at_97_221").unwrap();
        let package_tile = TilePosition { x: 97, y: 221 };
        let authored_tile = TilePosition { x: 75, y: 180 };
        let package_entity = base.level_definition().unwrap().entity(&portal_id).unwrap();
        assert_eq!(package_entity.position(), package_tile);
        assert_eq!(
            package_entity.position_access(),
            LevelEntityPositionAccess::SessionReset
        );

        let workspace_root = temporary_workspace_path("campaign-exit-portal-placement");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-exit-portal-placement",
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
            "campaign-exit-portal-placement",
            &base,
            "move-level-one-exit-portal",
            RequestedTiming::SessionReset,
        )
        .move_entity_from(portal_id.clone(), package_tile, authored_tile)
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
                .entity(&portal_id)
                .unwrap()
                .position(),
            authored_tile
        );

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(4)
            .unwrap();
        let package_portal = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == PORTAL_RECORD)
            .copied()
            .unwrap();
        assert_eq!(
            (
                package_portal.position.x >> 8,
                package_portal.position.y >> 8
            ),
            (package_tile.x, package_tile.y),
            "publication must not mutate the already-open package session"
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
                .find(|feature| feature.index == PORTAL_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(4)
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let authored_portal = compatibility
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == PORTAL_RECORD)
            .copied()
            .unwrap();
        let trigger = compatibility
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.authored_index == TRIGGER_RECORD)
            .copied()
            .unwrap();
        assert_eq!(
            (
                authored_portal.position.x >> 8,
                authored_portal.position.y >> 8
            ),
            (authored_tile.x, authored_tile.y)
        );
        assert_eq!((authored_portal.model, authored_portal.action), (3, 8));

        let player = compatibility.state.entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(player, trigger.position)
            .unwrap();
        let turns_until_cadence = usize::from((8_u8.wrapping_sub(trigger.phase & 7)) & 7) + 1;
        for _ in 0..turns_until_cadence {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        let exit = session
            .backend()
            .campaign
            .simulation()
            .level_exit_sequence();
        assert!(exit.active);
        assert!(!exit.complete);
        assert_eq!(
            exit.portal_entity_index,
            authored_portal.source_entity_index
        );

        {
            let state = &mut session
                .backend_mut()
                .campaign
                .simulation_mut()
                .session
                .state
                .live
                .core
                .state;
            state.actual_speed = 0;
        }
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .level_exit_sequence()
                .phase,
            1
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .level_exit_sequence()
                .phase,
            3
        );

        let player_position = session.backend().campaign.simulation().state.position;
        let package_target = crate::Position {
            x: package_tile.x << 8,
            y: package_tile.y << 8,
            z: authored_portal.position.z,
        };
        let package_yaw = i16::try_from(crate::heading_for_positions(
            player_position,
            package_target,
        ))
        .unwrap();
        let authored_yaw = i16::try_from(crate::heading_for_positions(
            player_position,
            authored_portal.position,
        ))
        .unwrap();
        assert_ne!(package_yaw, authored_yaw);
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .session
            .state
            .live
            .core
            .state
            .yaw = package_yaw;
        let expected_yaw =
            package_yaw.wrapping_add(crate::turn_toward(package_yaw, authored_yaw, 11)) & 0x07ff;
        assert_ne!(expected_yaw, package_yaw);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(compatibility.level_exit_sequence().phase, 3);
        assert_eq!(compatibility.state.yaw, expected_yaw);

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset = session.backend().campaign.simulation();
        assert_eq!(
            reset.level_exit_sequence(),
            crate::native_world::LevelExitSequence::default()
        );
        assert_eq!(
            reset
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == PORTAL_RECORD)
                .map(|feature| (feature.tile_x, feature.tile_y)),
            Some((authored_tile.x, authored_tile.y))
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: this proves package-bound placement authoring for all
        // shared Exit Portal carriers through one real Level 1 constructor,
        // capture, and position-sensitive action-12 turn after reopen/reset.
        // It stages group 4 and the player's initial flight pose; it does not
        // prove organic objectives, the full phase-12 transition, L2/L3 exit
        // traversal, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_binds_exit_sequence_overlap_extent_before_real_trigger_after_reopen_and_reset()
     {
        const TRIGGER_RECORD: u16 = 137;

        fn trigger(
            session: &mut GameSession<Mc2CampaignBackend>,
        ) -> crate::native_world::AuthoredSwitchProducer {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.active && source.authored_index == TRIGGER_RECORD)
                .copied()
                .expect("real group 4 constructs the Exit Sequence trigger")
        }

        fn place_player_three_tiles_away(
            session: &mut GameSession<Mc2CampaignBackend>,
            trigger: crate::native_world::AuthoredSwitchProducer,
        ) {
            let player = session.backend().campaign.simulation().state.entity_index;
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(
                    player,
                    crate::Position {
                        x: trigger.position.x.wrapping_add(3 << 8),
                        ..trigger.position
                    },
                )
                .unwrap();
        }

        fn step_to_trigger_cadence(
            session: &mut GameSession<Mc2CampaignBackend>,
            trigger: crate::native_world::AuthoredSwitchProducer,
        ) {
            let turns = usize::from((8_u8.wrapping_sub(trigger.phase & 7)) & 7) + 1;
            for _ in 0..turns {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
        }

        let catalog = default_catalog().unwrap();
        let level_one_root = level_one_descriptor_fixture_path();
        let level_one = load_mc2_campaign(&level_one_root, &catalog).unwrap();
        let level_two = load_mc2_campaign(&descriptor_fixture_path(), &catalog).unwrap();
        let level_three =
            load_mc2_campaign(&level_three_descriptor_fixture_path(), &catalog).unwrap();
        let trigger_ids = [
            "switch.exit_sequence_trigger.at_75_218",
            "switch.exit_sequence_trigger.at_121_155",
            "switch.exit_sequence_trigger.at_213_220",
        ]
        .map(|id| sim_definition::adapter::stable_entity_id(id).unwrap());
        assert_eq!(
            [(&level_one, 0), (&level_two, 1), (&level_three, 2)].map(|(definition, index)| {
                let config = definition
                    .level_definition()
                    .unwrap()
                    .entity(&trigger_ids[index])
                    .unwrap()
                    .switch_overlap()
                    .expect("every package Exit Sequence trigger exposes overlap configuration");
                (
                    config.default_overlap_extent_tiles(),
                    config.overlap_extent_tiles(),
                    config.overlap_extent_tiles_access(),
                )
            }),
            [
                (2, 2, LevelEntityParameterAccess::SessionReset),
                (4, 4, LevelEntityParameterAccess::SessionReset),
                (5, 5, LevelEntityParameterAccess::SessionReset),
            ]
        );

        let workspace_root = temporary_workspace_path("campaign-exit-sequence-overlap");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-exit-sequence-overlap",
            level_one.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(level_one.clone()),
            96,
            Mc2CampaignInputs::new(&level_one_root),
        )
        .unwrap();

        // Area Entry now has its own source-backed overlap consumer. Use a
        // present switch family with no overlap parameter for this refusal.
        let wrong_family =
            sim_definition::adapter::stable_entity_id("switch.objective_gate.at_194_17").unwrap();
        let unsupported = level_one
            .level_definition()
            .unwrap()
            .entity(&wrong_family)
            .unwrap();
        assert_eq!(
            unsupported.kind(),
            LevelEntityKind::Switch(SwitchKind::ObjectiveGate)
        );
        assert!(unsupported.switch_overlap().is_none());
        let fake = ChangeSetBuilder::new(
            "campaign-exit-sequence-overlap",
            &level_one,
            "reject-objective-gate-overlap-authoring",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent(wrong_family, 4)
        .build()
        .unwrap();
        let fake_validation = store.validate(&catalog, fake).unwrap();
        assert!(!fake_validation.accepted);

        let change_set = ChangeSetBuilder::new(
            "campaign-exit-sequence-overlap",
            &level_one,
            "set-level-one-exit-sequence-overlap",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent_from(trigger_ids[0].clone(), 2, 4)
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
                &SemanticId::parse("switch.exit_sequence_trigger.at_75_218.overlap_extent_tiles",)
                    .unwrap(),
            ),
            Some(sim_definition::SemanticValue::Integer(4))
        );

        let package_trigger = trigger(&mut session);
        assert_eq!(package_trigger.word_10, 2);
        place_player_three_tiles_away(&mut session, package_trigger);
        step_to_trigger_cadence(&mut session, package_trigger);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .level_exit_sequence(),
            crate::native_world::LevelExitSequence::default(),
            "already-open package session retains the two-tile strict overlap"
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_reset_hash = session.backend().campaign.state_hash();
        let authored_trigger = trigger(&mut session);
        assert_eq!(authored_trigger.word_10, 4);
        place_player_three_tiles_away(&mut session, authored_trigger);
        step_to_trigger_cadence(&mut session, authored_trigger);
        let compatibility = session.backend().campaign.simulation();
        assert!(compatibility.level_exit_sequence().active);
        assert!(
            compatibility
                .world_objects()
                .authored_switch_producers()
                .iter()
                .filter(|source| source.authored_index == TRIGGER_RECORD)
                .all(|source| source.fired && !source.drawing_enabled),
            "successful strict overlap consumes the Exit Sequence trigger"
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_trigger = trigger(&mut session);
        assert_eq!(reset_trigger.word_10, 4);
        place_player_three_tiles_away(&mut session, reset_trigger);
        step_to_trigger_cadence(&mut session, reset_trigger);
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .level_exit_sequence()
                .active
        );

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: proves all three package-present Exit Sequence triggers expose their source word-10 overlap extent, and one real Level 1 trigger binds 2-to-4 across guarded publication, old-session isolation, grouped construction, strict overlap, same-pass trigger consumption, LevelExitSequence start, and reset. It does not extend authoring to target group, cadence, portal selection or placement, player bounds, Area Entry/Exit triggers, Level 2/3 traversal, save/replay, or Unity UI.
    }

    #[test]
    fn campaign_backend_binds_area_exit_overlap_extent_before_real_group_activation_after_reopen_and_reset()
     {
        const TRIGGER_RECORD: u16 = 231;
        const GROUP_EIGHT_ROWS: &[u16] = &[232];

        fn trigger(
            session: &mut GameSession<Mc2CampaignBackend>,
        ) -> crate::native_world::AuthoredSwitchProducer {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .activate_authored_group_prerequisite_for_test(2)
                .unwrap();
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.active && source.authored_index == TRIGGER_RECORD)
                .copied()
                .expect("real Level 1 group 2 constructs the Area Exit trigger")
        }

        fn place_player_tiles_away(
            session: &mut GameSession<Mc2CampaignBackend>,
            trigger: crate::native_world::AuthoredSwitchProducer,
            tiles: u16,
        ) {
            let player = session.backend().campaign.simulation().state.entity_index;
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(
                    player,
                    crate::Position {
                        x: trigger.position.x.wrapping_add(tiles << 8),
                        ..trigger.position
                    },
                )
                .unwrap();
        }

        fn step_until_group_eight(session: &mut GameSession<Mc2CampaignBackend>) -> bool {
            for _ in 0..8 {
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            group: 8,
                            authored_indices,
                            ..
                        } if authored_indices.as_ref() == GROUP_EIGHT_ROWS
                    )
                }) {
                    return true;
                }
            }
            false
        }

        let catalog = default_catalog().unwrap();
        let level_one_root = level_one_descriptor_fixture_path();
        let level_one = load_mc2_campaign(&level_one_root, &catalog).unwrap();
        let level_two = load_mc2_campaign(&descriptor_fixture_path(), &catalog).unwrap();
        let level_three =
            load_mc2_campaign(&level_three_descriptor_fixture_path(), &catalog).unwrap();
        for (definition, expected_count) in [(&level_one, 2), (&level_two, 4), (&level_three, 0)] {
            let configured = definition
                .level_definition()
                .unwrap()
                .entities()
                .iter()
                .filter(|entity| {
                    entity.kind() == LevelEntityKind::Switch(SwitchKind::AreaExitTrigger)
                })
                .filter_map(|entity| entity.switch_overlap())
                .collect::<Vec<_>>();
            assert_eq!(configured.len(), expected_count);
            assert!(configured.iter().all(|config| {
                config.overlap_extent_tiles_access() == LevelEntityParameterAccess::SessionReset
                    && config.default_overlap_extent_tiles() == config.overlap_extent_tiles()
            }));
        }

        let trigger_id =
            sim_definition::adapter::stable_entity_id("switch.area_exit_trigger.at_189_212")
                .unwrap();
        let package_config = level_one
            .level_definition()
            .unwrap()
            .entity(&trigger_id)
            .unwrap()
            .switch_overlap()
            .unwrap();
        assert_eq!(package_config.default_overlap_extent_tiles(), 52);
        assert_eq!(package_config.overlap_extent_tiles(), 52);

        let workspace_root = temporary_workspace_path("campaign-l1-area-exit-overlap");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-l1-area-exit-overlap",
            level_one.clone(),
        )
        .unwrap();
        let wrong_family =
            sim_definition::adapter::stable_entity_id("switch.level_exit_gate.at_13_69").unwrap();
        let fake = ChangeSetBuilder::new(
            "campaign-l1-area-exit-overlap",
            &level_one,
            "reject-level-exit-gate-overlap",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent(wrong_family, 60)
        .build()
        .unwrap();
        assert!(!store.validate(&catalog, fake).unwrap().accepted);

        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(level_one.clone()),
            98,
            Mc2CampaignInputs::new(&level_one_root),
        )
        .unwrap();
        let change_set = ChangeSetBuilder::new(
            "campaign-l1-area-exit-overlap",
            &level_one,
            "set-level-one-area-exit-overlap",
            RequestedTiming::SessionReset,
        )
        .set_switch_overlap_extent_from(trigger_id, 52, 60)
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
                &SemanticId::parse("switch.area_exit_trigger.at_189_212.overlap_extent_tiles",)
                    .unwrap(),
            ),
            Some(sim_definition::SemanticValue::Integer(60))
        );

        let package_trigger = trigger(&mut session);
        assert_eq!(package_trigger.word_10, 52);
        place_player_tiles_away(&mut session, package_trigger, 56);
        assert!(
            step_until_group_eight(&mut session),
            "already-open package session retains the 52-tile Area Exit extent"
        );

        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        let authored_reset_hash = session.backend().campaign.state_hash();
        let authored_trigger = trigger(&mut session);
        assert_eq!(authored_trigger.word_10, 60);
        place_player_tiles_away(&mut session, authored_trigger, 56);
        assert!(
            !step_until_group_eight(&mut session),
            "56 tiles remains inside the authored 60-tile extent"
        );
        let authored_trigger = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.active && source.authored_index == TRIGGER_RECORD)
            .copied()
            .unwrap();
        place_player_tiles_away(&mut session, authored_trigger, 64);
        assert!(step_until_group_eight(&mut session));
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .filter(|source| source.authored_index == TRIGGER_RECORD)
                .all(|source| source.fired && !source.drawing_enabled)
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .all(|source| source.authored_index != TRIGGER_RECORD || !source.active)
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        let reset_trigger = trigger(&mut session);
        assert_eq!(reset_trigger.word_10, 60);
        place_player_tiles_away(&mut session, reset_trigger, 56);
        assert!(!step_until_group_eight(&mut session));
        let reset_trigger = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.active && source.authored_index == TRIGGER_RECORD)
            .copied()
            .unwrap();
        place_player_tiles_away(&mut session, reset_trigger, 64);
        assert!(step_until_group_eight(&mut session));

        std::fs::remove_dir_all(&workspace_root).unwrap();
        // No-Claim: proves all package-present Area Exit triggers with the
        // ordinary switch-producer consumer expose their source word-10 extent,
        // and one real Level 1 grouped trigger binds 52-to-60 across guarded
        // publication, old-session isolation, strict non-overlap, exact group-8
        // activation, same-pass hide, following-pass reclaim, and reset. It
        // does not author target groups, cadence, placement, player bounds,
        // other switch families, save/replay, or Unity presentation.
    }

    #[test]
    fn campaign_backend_reach_location_override_drives_ordinary_objective_after_reopen_and_reset() {
        const STAGE: usize = 3;
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let objective_id = "objective.reach.payahandra_ruins";
        let original = ObjectiveCondition::ReachLocation(TilePosition { x: 154, y: 229 });
        let authored = ObjectiveCondition::ReachLocation(TilePosition { x: 120, y: 120 });
        let workspace_root = temporary_workspace_path("campaign-objective-authoring");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-objective-authoring",
            base.clone(),
        )
        .unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            71,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation
                .session
                .state
                .live
                .core
                .runtime
                .objectives[0]
                .stage_selectors[STAGE],
            1
        );

        let published = publish_objective(
            &store,
            &catalog,
            &base,
            "campaign-objective-authoring",
            objective_id,
            original,
            authored.clone(),
        );
        let player_slot = session.backend().campaign.simulation().state.entity_index;
        let z = session.backend().campaign.simulation().state.position.z;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(
                player_slot,
                crate::Position {
                    x: 120 << 8,
                    y: 120 << 8,
                    z,
                },
            )
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation
                .session
                .state
                .live
                .core
                .runtime
                .objectives[0]
                .stage_selectors[STAGE],
            1,
            "the already-open base session must not adopt the published waypoint"
        );

        session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        let objective = sim_definition::adapter::stable_objective_id(objective_id).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .definition()
                .level_definition()
                .objective(&objective)
                .unwrap()
                .condition(),
            authored
        );
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .semantic_level_definition()
                .unwrap()
                .objective(&objective)
                .unwrap()
                .condition(),
            authored
        );
        let stage = &session
            .backend()
            .campaign
            .simulation
            .session
            .state
            .live
            .core
            .runtime
            .stages[STAGE];
        assert_eq!((stage.axis_x, stage.axis_y), (-26_112, -6_912));

        for (tile, expected) in [
            (TilePosition { x: 154, y: 229 }, 1),
            (TilePosition { x: 120, y: 120 }, 2),
        ] {
            let player_slot = session.backend().campaign.simulation().state.entity_index;
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(
                    player_slot,
                    crate::Position {
                        x: tile.x << 8,
                        y: tile.y << 8,
                        z,
                    },
                )
                .unwrap();
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation
                    .session
                    .state
                    .live
                    .core
                    .runtime
                    .objectives[0]
                    .stage_selectors[STAGE],
                expected
            );
        }

        session.reset(guard(&session)).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .semantic_level_definition()
                .unwrap()
                .objective(&objective)
                .unwrap()
                .condition(),
            authored
        );
        let player_slot = session.backend().campaign.simulation().state.entity_index;
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .set_entity_position(
                player_slot,
                crate::Position {
                    x: 120 << 8,
                    y: 120 << 8,
                    z,
                },
            )
            .unwrap();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation
                .session
                .state
                .live
                .core
                .runtime
                .objectives[0]
                .stage_selectors[STAGE],
            2
        );
        std::fs::remove_dir_all(workspace_root).unwrap();
    }

    #[test]
    fn campaign_backend_current_castle_mana_goal_reaches_hud_and_clears_on_completion() {
        // Package-bound goals and ordinary objective scans; prior objectives,
        // Castle construction and funding are explicitly staged controls.
        let catalog = default_catalog().unwrap();
        for (case, (root, stage, goal)) in [
            (level_one_descriptor_fixture_path(), 3_usize, 15_i16),
            (level_three_descriptor_fixture_path(), 2_usize, 30_i16),
        ].into_iter().enumerate() {
            let definition = load_mc2_campaign(&root, &catalog).unwrap();
            let mut session = GameSession::open(
                &Mc2CampaignAdapter, Arc::new(definition), 90 + case as u64,
                Mc2CampaignInputs::new(&root),
            ).unwrap();
            assert_eq!(session.backend().snapshot().source_top_status.mana_goal_percent, 0,
                "InitStages clears the package header goal");
            {
                let runtime = &mut session.backend_mut().campaign.simulation_mut().session.state.live.core.runtime;
                let objective = &mut runtime.objectives[0];
                objective.stage_selectors.fill(0);
                objective.stage_selectors[stage] = 1;
                objective.text_selector = stage as u8;
                objective.done = 0;
                objective.is_level_end = 0;
            }
            session.step(guard(&session), GameCommand::default()).unwrap();
            assert_eq!(session.backend().snapshot().source_top_status.mana_goal_percent, goal,
                "the current unsatisfied mana objective publishes its authored goal");
            let (_, owner) = stage_castle_mana_objective_percent(&mut session, stage, 100);
            session.step(guard(&session), GameCommand::default()).unwrap();
            assert_eq!(session.backend().campaign.simulation().runtime().objectives[owner].stage_selectors[stage], 2,
                "the ordinary scan must complete the real objective");
            assert_eq!(session.backend().snapshot().source_top_status.mana_goal_percent, 0,
                "the completed objective clears the HUD goal in the same scan");
            session.reset(guard(&session)).unwrap();
            assert_eq!(session.backend().snapshot().source_top_status.mana_goal_percent, 0);
        }
    }

    #[test]
    fn campaign_backend_castle_mana_thresholds_bind_real_level_one_and_three_after_reopen_and_reset()
     {
        // The Castle, group and objective are staged. Each comparison runs the
        // real mana census, Castle upkeep and objective scan in their usual order.
        const AUTHORED_THRESHOLD: u16 = 50;
        fn retained_percent(session: &GameSession<Mc2CampaignBackend>, owner: usize) -> i32 {
            let sim = session.backend().campaign.simulation();
            let player = sim.session.state.live.core.players.iter()
                .find(|player| usize::from(player.player_color_index()) == owner)
                .expect("participating objective owner");
            let economy = sim.world_objects();
            let castle = economy.castle_for_owner(player.entity_index).unwrap();
            100 * (economy.owner_mana_aggregate(player.entity_index) + castle.mana)
                / economy.owner_mana_global()
        }
        let catalog = default_catalog().unwrap();
        let cases = [
            (
                level_one_descriptor_fixture_path(),
                "objective.charge.first_castle",
                3_usize,
                15_u16,
                6_u16,
                &[108_u16, 134, 135, 154, 189, 193][..],
            ),
            (
                level_three_descriptor_fixture_path(),
                "objective.charge.reveal_entrance",
                2_usize,
                30_u16,
                2_u16,
                &[146_u16][..],
            ),
        ];

        for (case_index, (root, objective_id, stage, default, group, group_rows)) in
            cases.into_iter().enumerate()
        {
            let base = load_mc2_campaign(&root, &catalog).unwrap();
            assert!(base.required_capabilities().iter().any(|requirement| {
                requirement.id.as_str() == "engine.objective.castle_mana_percent"
                    && requirement.exact_version == 1
            }));
            let workspace_root =
                temporary_workspace_path(&format!("campaign-castle-objective-{case_index}"));
            let workspace = format!("campaign-castle-objective-{case_index}");
            let store = WorkspaceStore::create(&workspace_root, &workspace, base.clone()).unwrap();
            let mut session = GameSession::open(
                &Mc2CampaignAdapter,
                Arc::new(base.clone()),
                80 + case_index as u64,
                Mc2CampaignInputs::new(&root),
            )
            .unwrap();
            let published = publish_objective(
                &store,
                &catalog,
                &base,
                &workspace,
                objective_id,
                ObjectiveCondition::CastleManaPercent(default),
                ObjectiveCondition::CastleManaPercent(AUTHORED_THRESHOLD),
            );

            let exercise_control = |session: &mut GameSession<Mc2CampaignBackend>| {
                // sub_60F00 includes the funded Castle root in the next global
                // census. A deposit of two thirds of the previous total leaves
                // about two fifths after the census. Check the actual share.
                let (_, owner) = stage_castle_mana_objective_percent(session, stage, 67);
                session.step(guard(session), GameCommand::default()).unwrap();
                let percent = retained_percent(session, owner);
                assert!((i32::from(default)..i32::from(AUTHORED_THRESHOLD)).contains(&percent),
                    "case {case_index} retained {percent}% between the two thresholds");
                (owner, percent)
            };
            let (objective_index, control_percent) = exercise_control(&mut session);
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[objective_index]
                    .stage_selectors[stage],
                2,
                "the current package completes its default Castle goal at {control_percent}%"
            );

            session
                .reopen(guard(&session), Arc::new(published.clone()))
                .unwrap();
            let objective = sim_definition::adapter::stable_objective_id(objective_id).unwrap();
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .semantic_level_definition()
                    .unwrap()
                    .objective(&objective)
                    .unwrap()
                    .condition(),
                ObjectiveCondition::CastleManaPercent(AUTHORED_THRESHOLD)
            );
            assert_eq!(exercise_control(&mut session), (objective_index, control_percent));
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[objective_index]
                    .stage_selectors[stage],
                1,
                "the published Castle goal remains active with the same retained mana"
            );

            set_staged_castle_mana_percent(&mut session, 150);
            session.step(guard(&session), GameCommand::default()).unwrap();
            let completed_percent = retained_percent(&session, objective_index);
            assert!(completed_percent >= i32::from(AUTHORED_THRESHOLD),
                "case {case_index} retained {completed_percent}% after the second deposit");
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[objective_index]
                    .stage_selectors[stage],
                2,
                "the published Castle goal completes when the retained share reaches its threshold"
            );
            assert!(
                session
                    .backend()
                    .campaign
                    .events()
                    .iter()
                    .all(|event| !matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated { group: emitted, .. }
                            if *emitted == group
                    ))
            );
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            assert!(
                session
                    .backend()
                    .campaign
                    .events()
                    .iter()
                    .any(|event| matches!(
                        event,
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            group: emitted,
                            authored_indices,
                            ..
                        } if *emitted == group && authored_indices.as_ref() == group_rows
                    ))
            );

            session.reset(guard(&session)).unwrap();
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .semantic_level_definition()
                    .unwrap()
                    .objective(&objective)
                    .unwrap()
                    .condition(),
                ObjectiveCondition::CastleManaPercent(AUTHORED_THRESHOLD)
            );
            assert_eq!(exercise_control(&mut session), (objective_index, control_percent));
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[objective_index]
                    .stage_selectors[stage],
                1,
                "reset must retain the authored threshold"
            );

            std::fs::remove_dir_all(workspace_root).unwrap();
        }

        let level_two = load_mc2_campaign(descriptor_fixture_path(), &catalog).unwrap();
        assert!(level_two.required_capabilities().iter().all(|requirement| {
            requirement.id.as_str() != "engine.objective.castle_mana_percent"
        }));
    }

    #[test]
    fn campaign_backend_no_living_creature_retarget_drives_real_level_three_gate_after_reopen_and_reset()
     {
        const OBJECTIVE_ID: &str = "objective.clear.undead_horde";
        const GATE_SLOT: u16 = 127;
        const GROUP_ROWS: [u16; 2] = [141, 142];

        // No-Claim: this focused consumer gate uses the real Level-3 reset
        // census and package objective gate, but it does not prove organic
        // creature deaths, all six absence-objective occurrences, later
        // progression/completion, save/replay, Unity, or cross-family changes.
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        assert!(base.required_capabilities().iter().any(|requirement| {
            requirement.id.as_str() == "engine.objective.no_living_creatures"
                && requirement.exact_version == 1
        }));
        let workspace_root = temporary_workspace_path("campaign-no-living-objective");
        let workspace = "campaign-no-living-objective";
        let store = WorkspaceStore::create(&workspace_root, workspace, base.clone()).unwrap();
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            91,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let published = publish_objective(
            &store,
            &catalog,
            &base,
            workspace,
            OBJECTIVE_ID,
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Skeleton),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon),
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[0],
            1,
            "the already-open package generation must retain its Skeleton objective"
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                ))
        );

        session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        let objective = sim_definition::adapter::stable_objective_id(OBJECTIVE_ID).unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .semantic_level_definition()
                .unwrap()
                .objective(&objective)
                .unwrap()
                .condition(),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon)
        );
        let authored_reset_hash = session.backend().campaign.state_hash();

        for pass in 0..2 {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            if pass == 0 {
                assert_eq!(
                    session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                        [0],
                    2
                );
                assert!(
                    session
                        .backend()
                        .campaign
                        .events()
                        .iter()
                        .all(|event| !matches!(
                            event,
                            Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                        ))
                );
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
                        source_slot: GATE_SLOT,
                        group: 1,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == GROUP_ROWS
                ))
        );
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[1],
            1,
            "the objective-done pause must defer the next semantic predicate"
        );

        session.reset(guard(&session)).unwrap();
        assert_eq!(session.backend().campaign.state_hash(), authored_reset_hash);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .semantic_level_definition()
                .unwrap()
                .objective(&objective)
                .unwrap()
                .condition(),
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon)
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[0],
            2
        );
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 1, .. }
                ))
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: GATE_SLOT,
                        group: 1,
                        authored_indices,
                        ..
                    } if authored_indices.as_ref() == GROUP_ROWS
                ))
        );
        std::fs::remove_dir_all(workspace_root).unwrap();
    }

    #[test]
    fn campaign_backend_countdown_override_is_instance_bound_and_runtime_consumed_after_reopen() {
        const WORM_ID: &str = "mechanic.absence_countdown.worm.at_134_98";
        const ARCHER_ID: &str = "mechanic.absence_countdown.archer.at_144_255";
        const GROUP34_ROWS: [u16; 3] = [309, 310, 311];

        let root = level_one_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let workspace_root = temporary_workspace_path("campaign-countdown-authoring");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-countdown-authoring",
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
        let published = publish_countdown_delay(
            &store,
            &catalog,
            &base,
            "campaign-countdown-authoring",
            WORM_ID,
            16,
            8,
        );

        {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            assert!(
                compatibility
                    .fixture_world_objects_mut()
                    .retire_authored_multipart_prerequisite_for_test(307)
            );
        }
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.authored_index == 308)
                .unwrap()
                .dword_0x10,
            16,
            "publishing must not mutate the already-open base session"
        );

        session
            .reopen(guard(&session), Arc::new(published.clone()))
            .unwrap();
        let semantic_level = session
            .backend()
            .campaign
            .simulation()
            .semantic_level_definition()
            .unwrap();
        for (id, expected) in [(WORM_ID, 8), (ARCHER_ID, 16)] {
            let id = sim_definition::adapter::stable_entity_id(id).unwrap();
            assert_eq!(
                semantic_level
                    .entity(&id)
                    .unwrap()
                    .absence_countdown()
                    .unwrap()
                    .arming_ticks(),
                expected,
                "the operation must be bound to one stable mechanic instance"
            );
        }

        let countdown_slot = {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            compatibility
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.authored_index == 308)
                .unwrap()
                .source_entity_index
        };
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.source_entity_index == countdown_slot)
                .unwrap()
                .dword_0x10,
            0,
            "the live Worm must freeze a zero timer; configuration is not constructor state"
        );
        assert!(
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .fixture_world_objects_mut()
                .retire_authored_multipart_prerequisite_for_test(307)
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.source_entity_index == countdown_slot)
                .unwrap()
                .dword_0x10,
            8
        );
        for expected in (1..8).rev() {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .authored_switch_producers()
                    .iter()
                    .find(|source| source.source_entity_index == countdown_slot)
                    .unwrap()
                    .dword_0x10,
                expected
            );
        }
        let journal_start = session
            .backend()
            .campaign
            .simulation()
            .effect_journal()
            .records()
            .len();
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let records = &compatibility.effect_journal().records()[journal_start..];
        let sound = records
            .iter()
            .position(|record| {
                matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index,
                        sound_id: 41,
                        ..
                    }) if entity_index == countdown_slot
                )
            })
            .unwrap();
        let activation = records
            .iter()
            .position(|record| {
                matches!(
                    &record.effect,
                    crate::campaign::journal::CampaignEffect::Dispatch(
                        Mc2DispatchEvent::AuthoredGroupActivated {
                            source_slot,
                            group: 34,
                            authored_indices,
                            ..
                        }
                    ) if *source_slot == countdown_slot && authored_indices.as_ref() == GROUP34_ROWS
                )
            })
            .unwrap();
        assert!(sound < activation);
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .all(|source| source.source_entity_index != countdown_slot)
        );

        session.reset(guard(&session)).unwrap();
        {
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .activate_authored_group_prerequisite_for_test(4)
                .unwrap();
            assert!(
                compatibility
                    .fixture_world_objects_mut()
                    .retire_authored_multipart_prerequisite_for_test(307)
            );
        }
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.authored_index == 308)
                .unwrap()
                .dword_0x10,
            8,
            "reset must reproduce the authored definition without pre-loading live state"
        );

        let level_two_root = descriptor_fixture_path();
        let level_two = load_mc2_campaign(&level_two_root, &catalog).unwrap();
        let rejected_root = temporary_workspace_path("campaign-countdown-l2-rejection");
        let rejected_store = WorkspaceStore::create(
            &rejected_root,
            "campaign-countdown-l2-rejection",
            level_two.clone(),
        )
        .unwrap();
        let before = rejected_store.state_bytes().unwrap();
        let request = ChangeSetBuilder::new(
            "campaign-countdown-l2-rejection",
            &level_two,
            "reject-absent-countdown",
            RequestedTiming::SessionReset,
        )
        .set_mechanic_countdown(
            sim_definition::adapter::stable_entity_id(WORM_ID).unwrap(),
            8,
        )
        .build()
        .unwrap();
        let validation = rejected_store.validate(&catalog, request).unwrap();
        assert!(!validation.accepted);
        assert_eq!(rejected_store.state_bytes().unwrap(), before);

        std::fs::remove_dir_all(workspace_root).unwrap();
        std::fs::remove_dir_all(rejected_root).unwrap();
        // No-Claim: the test-only prerequisite seam does not prove Worm
        // combat/death. This gate owns typed publication, per-instance binding,
        // ordinary countdown consumption, group output, reclaim and reset.
    }

    #[test]
    fn campaign_backend_countdown_override_reaches_imported_level_three_carrier() {
        const WORM_ID: &str = "mechanic.absence_countdown.worm.at_160_106";
        const COUNTDOWN_SLOT: usize = 247;
        const GROUP11_ROWS: [u16; 10] = [247, 248, 249, 250, 251, 252, 253, 254, 255, 256];

        fn countdown_timer(source: &crate::native_world::EntitySnapshot) -> i32 {
            i32::from_le_bytes(source.record_bytes()[20..24].try_into().unwrap())
        }

        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let workspace_root = temporary_workspace_path("campaign-l3-countdown-authoring");
        let store = WorkspaceStore::create(
            &workspace_root,
            "campaign-l3-countdown-authoring",
            base.clone(),
        )
        .unwrap();
        let published = publish_countdown_delay(
            &store,
            &catalog,
            &base,
            "campaign-l3-countdown-authoring",
            WORM_ID,
            16,
            2,
        );
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base),
            73,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .reopen(guard(&session), Arc::new(published))
            .unwrap();
        assert_eq!(
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .hide_imported_stage_worm_roots_for_test(),
            5
        );

        for expected in [2, 1] {
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            assert_eq!(
                countdown_timer(
                    &session.backend().campaign.simulation().entities()[COUNTDOWN_SLOT],
                ),
                expected
            );
        }
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        let source = &compatibility.entities()[COUNTDOWN_SLOT];
        assert!(source.active && source.drawing_disabled());
        assert!(compatibility.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 247,
                group: 11,
                authored_indices,
                ..
            } if authored_indices.as_ref() == GROUP11_ROWS
        )));
        assert!(
            compatibility
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(!session.backend().campaign.simulation().entities()[COUNTDOWN_SLOT].active);
        session.reset(guard(&session)).unwrap();
        let reset = session.backend().campaign.simulation();
        assert_eq!(countdown_timer(&reset.entities()[COUNTDOWN_SLOT]), 0);
        let entity = sim_definition::adapter::stable_entity_id(WORM_ID).unwrap();
        assert_eq!(
            reset
                .semantic_level_definition()
                .unwrap()
                .entity(&entity)
                .unwrap()
                .absence_countdown()
                .unwrap()
                .arming_ticks(),
            2
        );
        std::fs::remove_dir_all(workspace_root).unwrap();
        // No-Claim: this imports one package-present countdown configuration;
        // it does not establish Worm combat or a general reset-row editor.
    }

    #[test]
    fn campaign_backend_rejects_deviation_substitution_and_stale_guards() {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let base = load_mc2_campaign(&root, &catalog).unwrap();
        let fireball_cost_id = SemanticId::parse("spell.fireball.mana_cost").unwrap();
        let deviated =
            with_replacement(&base, &fireball_cost_id, SemanticValue::Integer(200), 2).unwrap();

        let error = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(deviated.clone()),
            21,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::OpenSessionError::Adapter(
                CampaignBackendError::UnappliedSemanticValue { .. }
            )
        ));

        let mut neutral = GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(base.clone()),
            22,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        let before = neutral.snapshot();

        let error = neutral
            .reopen(guard(&neutral), Arc::new(deviated))
            .unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::GameSessionError::Backend(
                CampaignBackendError::UnappliedSemanticValue { .. }
            )
        ));
        assert_eq!(neutral.snapshot(), before);
        assert_eq!(neutral.identity().generation, 1);
        assert_eq!(neutral.identity().definition_hash, base.definition_hash());

        let synthetic = GameDefinition::from_package(
            GamePackage::load(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../sim-definition/tests/fixtures/custom-synthetic-v1"),
            )
            .unwrap(),
            &engine_capabilities().unwrap(),
            &catalog,
        )
        .unwrap();
        let error = neutral
            .reopen(guard(&neutral), Arc::new(synthetic))
            .unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::GameSessionError::Backend(
                CampaignBackendError::PackageSubstitution
            )
        ));
        assert_eq!(neutral.snapshot(), before);

        let stale = SessionGuard {
            expected_tick: 7,
            ..guard(&neutral)
        };
        let error = neutral.step(stale, GameCommand::default()).unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::GameSessionError::Guard(_)
        ));
        assert_eq!(neutral.snapshot(), before);

        let reissued = reissue_at_revision(&base, 2).unwrap();
        let reopened = neutral
            .reopen(guard(&neutral), Arc::new(reissued.clone()))
            .unwrap();
        assert_eq!(reopened.identity.generation, 2);
        assert_eq!(reopened.identity.definition_revision, 2);
        assert_eq!(
            reopened.identity.definition_hash,
            reissued.definition_hash()
        );
        assert_eq!(reopened.value.state_hash, before.value.state_hash);
        assert_eq!(reopened.value.terrain_hash, before.value.terrain_hash);
    }

    #[test]
    fn campaign_backend_pages_effects_with_bounded_cursors() {
        let root = descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut neutral = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            31,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        neutral
            .step(guard(&neutral), GameCommand::default())
            .unwrap();

        let full = neutral
            .events_after(guard(&neutral), 0, usize::MAX)
            .unwrap()
            .value;
        assert!(!full.events.is_empty());
        assert!(!full.has_more);
        assert_eq!(full.next_cursor, full.event_head);
        assert!(
            full.events
                .windows(2)
                .all(|pair| pair[1].sequence == pair[0].sequence + 1)
        );
        assert_eq!(full.events.first().unwrap().sequence, 1);

        let mut collected = Vec::new();
        let mut cursor = 0;
        loop {
            let page = neutral
                .events_after(guard(&neutral), cursor, 3)
                .unwrap()
                .value;
            assert_eq!(page.requested_cursor, cursor);
            collected.extend(page.events);
            if !page.has_more {
                break;
            }
            cursor = page.next_cursor;
        }
        assert_eq!(collected, full.events);

        let empty = neutral.events_after(guard(&neutral), 0, 0).unwrap().value;
        assert!(empty.events.is_empty());
        assert!(empty.has_more);
        assert_eq!(empty.next_cursor, 0);

        let drained = neutral
            .events_after(guard(&neutral), full.event_head, 1)
            .unwrap()
            .value;
        assert!(drained.events.is_empty());
        assert!(!drained.has_more);

        let error = neutral
            .events_after(guard(&neutral), full.event_head + 1, 1)
            .unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::GameSessionError::Backend(
                CampaignBackendError::CursorBeyondHead { .. }
            )
        ));

        let error = neutral.audio_for_event(guard(&neutral), 1).unwrap_err();
        assert!(matches!(
            error,
            crate::game_session::GameSessionError::Backend(CampaignBackendError::NoAudioSidecar {
                event_sequence: 1
            })
        ));
    }

    #[test]
    fn campaign_command_maps_inside_the_adapter() {
        let mapped = campaign_player_command(&GameCommand {
            longitudinal: LongitudinalControl::Decelerate,
            lateral: LateralControl::Positive,
            roll_axis: -32,
            pitch_axis: 24,
            steering_observation: None,
            cast_left: true,
            cast_right: false,
            cast_left_held: false,
            cast_right_held: false,
            cast_selected: true,
            select_spell: None,
            assign_spell: None,
            mark_spell: None,
            cycle_marked_spell: None,
            recenter: false,
            full_stop: false,
            show_objective: false,
            look_yaw: -17,
            look_pitch: 23,
            recover_player: false,
            surrender_player: false,
            remove_castle_stage: false,
            abandon_action: None,
            elapsed_centiseconds: 0,
        });
        assert_eq!(mapped.opcode, 0);
        assert_eq!(mapped.argument_1, 0);
        assert_eq!(mapped.argument_2, 0);
        assert_eq!(mapped.flags.cast_unsigned(), 0x02 | 0x08 | 0x10 | 0x40);
        assert_eq!(mapped.roll, -32);
        assert_eq!(mapped.pitch, 24);
        assert_eq!(mapped.argument_6.cast_signed(), -17);
        assert_eq!(mapped.argument_8.cast_signed(), 23);
        assert_eq!(
            campaign_player_command(&GameCommand {
                remove_castle_stage: true,
                ..GameCommand::default()
            })
            .opcode,
            42
        );
        assert_eq!(
            campaign_player_command(&GameCommand::default()),
            PlayerCommand::default()
        );
    }
