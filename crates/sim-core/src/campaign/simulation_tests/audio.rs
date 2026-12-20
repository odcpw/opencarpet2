    #[test]
    fn configured_creature28_sound_freezes_reached_state3_before_movement() {
        use crate::native_world::creatures::creature_28::mc2::{
            start_callback_damage_trace, take_callback_damage_trace,
        };

        let mut base = creature28_level14_session();
        let root = admit_level14_creature28(&mut base);
        let player = base.state.entity_index;
        let mut normal_rng = None;
        for (state, fatal, muted) in [(2_u8, false, false), (3, false, false),
            (3, false, true), (3, true, false)]
        {
            let mut session = base.clone();
            let entry = session.entities()[usize::from(root.source_slot)].position;
            session.set_entity_position(player, Position {
                x: entry.x.wrapping_add(128), z: entry.z.wrapping_add(384), ..entry
            }).unwrap();
            session.state.actual_speed = 0;
            session.state.target_speed = 0;
            let prepass_listener = (session.state.position, session.state.yaw);
            let source_id = session.entities()[usize::from(root.source_slot)].source_id;
            {
                // Configured callback controls isolate the sound boundary;
                // the separate original511 encounter supplies ordinary proof.
                let row = &mut session.session.state.live.arena.entities[usize::from(root.source_slot)];
                row.set_source_action(226);
                row.set_source_byte_46(state);
                row.set_life(1000);
                row.set_control_flags((row.control_flags & !0x880) | if muted { 0x80 } else { 0 });
                row.set_source_dword_10(32);
                row.record[154..156].fill(0);
                row.record[98..102].copy_from_slice(&(if fatal { 1600_i32 } else { 0 }).to_le_bytes());
                row.record[102..104].copy_from_slice(&(if fatal { player } else { 0 }).to_le_bytes());
            }
            let cursor = session.effect_journal().cursor(0).next_sequence;
            start_callback_damage_trace(root);
            session.step_level2_source_pass(0);
            let callbacks = take_callback_damage_trace();
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "{:?}", session.dispatch_events());
            assert_eq!(callbacks.len(), 1, "one original-generation callback");
            let callback = &callbacks[0];
            assert_eq!(callback.actor, root);
            assert_eq!(callback.before.position, entry);
            let (listener_slot, listener_position, listener_yaw) = callback.entry_player
                .expect("callback-entry current player pose and yaw");
            assert_eq!(listener_slot, player);
            assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
            let row = &session.entities()[usize::from(root.source_slot)];
            if fatal { assert_eq!((row.life, row.action), (-600, 228)); }
            let sounds = session.effect_journal().records().iter().filter(|record|
                record.sequence >= cursor && matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::Creature28Attack,
                        entity_index, player_index: -1, sound_id: 38,
                    }) if entity_index == root.source_slot)).collect::<Vec<_>>();
            let receipts = session.dispatch_events().iter().filter(|event| matches!(event,
                Mc2DispatchEvent::Economy { source_slot, event: EconomyEvent::PreparedSound {
                    entity_index, sound_id: 38, ..
                }, .. } if *source_slot == root.source_slot && *entity_index == root.source_slot)).count();
            let reached = state == 3 && !fatal;
            assert_eq!((sounds.len(), receipts), if reached { (1, 1) } else { (0, 0) });
            if reached {
                let expected = (!muted).then(|| crate::prepare_event_sound_command(
                    listener_position, listener_yaw, entry, 38, 0, source_id, 226,
                )).flatten();
                assert_eq!(sounds[0].audio, expected,
                    "source-time listener {:?} (prepass {:?}); emitter retains its reached pre-move pose",
                    callback.entry_player, prepass_listener);
                assert_eq!(sounds[0].audio.is_some_and(|audio| audio.command.audible), !muted);
                let rng = (session.world_objects().global_rng, row.entity_rng);
                if muted { assert_eq!(Some(rng), normal_rng, "sound does not spend RNG"); }
                else { normal_rng = Some(rng); }
            }
        }
    }

    #[test]
    fn configured_creature26_audio_freezes_entry_before_fatal_damage() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261024-b/level6");
        let base = CampaignSession::open(package, CampaignSelection::ordinary(6).unwrap())
            .expect("qualified owner Level6")
            .simulation()
            .clone();
        let actor = base.source_arena().handle(73).expect("authored model26 root");
        assert_eq!((base.entities()[73].class, base.entities()[73].model), (5, 26));
        let mut fatal_rng = None;
        // Configured callback states isolate entry timing, cadence and silence.
        // The separate real acquisition/theft encounter owns ordinary proof.
        for (phase, fatal, muted) in [(31_u8, true, false), (32, false, false),
            (32, true, false), (32, true, true)]
        {
            let mut session = base.clone();
            let player = session.state.entity_index;
            let entry = session.entities()[usize::from(actor.source_slot)].position;
            session.set_entity_position(player, Position {
                x: entry.x.wrapping_add(128), ..entry
            }).unwrap();
            session.state.actual_speed = 0;
            session.state.target_speed = 0;
            let listener = (session.state.position, session.state.yaw);
            let source_id = session.entities()[usize::from(actor.source_slot)].source_id;
            {
                let row = &mut session.session.state.live.arena.entities[usize::from(actor.source_slot)];
                row.set_source_action(210);
                row.set_phase(phase);
                row.set_life(1000);
                row.set_control_flags((row.control_flags & !0x80) | if muted { 0x80 } else { 0 });
                row.record[154..156].fill(0);
                row.record[98..102].copy_from_slice(&(if fatal { 1600_i32 } else { 0 }).to_le_bytes());
                row.record[102..104].copy_from_slice(&(if fatal { player } else { 0 }).to_le_bytes());
            }
            let cursor = session.effect_journal().cursor(0).next_sequence;
            session.step_level2_source_pass(0);
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "{:?}", session.dispatch_events());
            assert_eq!(session.source_arena().handle(actor.source_slot), Some(actor));
            let row = &session.entities()[usize::from(actor.source_slot)];
            assert_eq!(row.phase, phase.wrapping_add(1));
            assert_eq!(row.action, if fatal { 212 } else { 209 });
            if fatal {
                assert_eq!(row.life, -600);
                let rng = (session.world_objects().global_rng, row.entity_rng);
                if phase == 32 && !muted { fatal_rng = Some(rng); }
                if muted { assert_eq!(Some(rng), fatal_rng, "audio does not spend either RNG stream"); }
            }
            let sounds = session.effect_journal().records().iter().filter(|record|
                record.sequence >= cursor && matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::Creature26Drain,
                        entity_index, player_index: -1, sound_id: 62,
                    }) if entity_index == actor.source_slot)
            ).collect::<Vec<_>>();
            let receipts = session.dispatch_events().iter().filter(|event| matches!(event,
                Mc2DispatchEvent::Economy { source_slot, event: EconomyEvent::PreparedSound {
                    entity_index, sound_id: 62, ..
                }, .. } if *source_slot == actor.source_slot && *entity_index == actor.source_slot
            )).count();
            assert_eq!((sounds.len(), receipts), if phase == 32 { (1, 1) } else { (0, 0) },
                "one source entry call, including fatal and muted visits, without a duplicate tail receipt");
            if phase == 32 {
                let expected = (!muted).then(|| crate::prepare_event_sound_command(
                    listener.0, listener.1, entry, 62, 0, source_id, 0,
                )).flatten();
                assert_eq!(sounds[0].audio, expected, "prepared audio retains the source entry pose");
                assert_eq!(sounds[0].audio.is_some_and(|audio| audio.command.audible), !muted);
            }
        }
    }

    #[test]
    fn authored_explosion_repair_delivers_root_damage_sound_and_next_search_shape() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        for (level, path, group, record) in [
            (2, "level2-day-block32-campaign-v2", 3, 439),
            (3, "level3-day-block32-campaign-recipe-v2", 10, 230),
        ] {
            let mut campaign = CampaignSession::open(
                generated.join(path),
                CampaignSelection::ordinary(level).unwrap(),
            )
            .unwrap();
            let session = campaign.simulation_mut();
            // Isolated authored producer/callback diagnostic, not an earned route.
            session.consume_authored_group(0, 0, group).unwrap();
            let source = *session
                .world_objects()
                .authored_model53()
                .iter()
                .find(|row| row.authored_index == record)
                .unwrap();
            let player = session.state.entity_index;
            // Exercise this real authored callback at the world origin too:
            // (0,0,0) is a position, not a missing-source sentinel. Capture
            // the source-call inputs before its flag and RNG mutations.
            {
                let mut origin = session.clone();
                origin.set_entity_position(player, Position::default()).unwrap();
                let row = origin.session.state.live.arena.objects.authored_model53.iter_mut()
                    .find(|row| row.source_entity_index == source.source_entity_index).unwrap();
                row.position = Position::default();
                row.control_flags &= !0x80;
                let emitter = *row;
                let expected = crate::prepare_event_sound_command(
                    origin.state.position, origin.state.yaw, emitter.position, 30,
                    origin.world_objects().global_rng, emitter.entity_id, emitter.action,
                ).expect("origin sound is valid source audio");
                let end = origin.world_objects().events().len();
                origin.session.state.scratch.economy_publication.reset(end);
                let journal_start = origin.effect_journal().records().len();
                assert!(origin.step_dynamic_arena(0, emitter.source_entity_index, ArenaObjectKind::AuthoredModel53));
                origin.append_new_economy_events(0, emitter.source_entity_index);
                let records = &origin.effect_journal().records()[journal_start..];
                crate::campaign::journal::assert_unmuted_economy_sound_bridge(records, 30);
                let prepared = records.iter().find(|record| matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index, sound_id: 30, ..
                    }) if entity_index == emitter.source_entity_index)).unwrap();
                assert_eq!(prepared.audio, Some(expected), "the prepared source-call pose must survive callback mutations");
            }
            session
                .set_entity_position(player, source.position)
                .unwrap();
            let before = i32::from_le_bytes(
                session.session.state.live.arena.entities[usize::from(player)].record[98..102]
                    .try_into()
                    .unwrap(),
            );
            assert!(session.step_dynamic_arena(
                0,
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel53
            ));
            let target = &session.session.state.live.arena.entities[usize::from(player)];
            // The first radius is zero. Source searches the rounded map
            // cell, while this centred player is linked to the floor cell.
            // The following radius-384 pulse reaches the real target cell.
            assert_eq!(
                i32::from_le_bytes(target.record[98..102].try_into().unwrap()),
                before
            );
            assert!(session.world_objects().events().iter().any(|event| matches!(event,
                EconomyEvent::PreparedSound { entity_index, sound_id: 30, .. } if *entity_index == source.source_entity_index)));
            let first_children = session.world_objects().model17_spawned_children().len();
            assert!(session.step_dynamic_arena(
                0,
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel53
            ));
            let target = &session.session.state.live.arena.entities[usize::from(player)];
            assert_eq!(
                i32::from_le_bytes(target.record[98..102].try_into().unwrap()),
                before + 500
            );
            assert_eq!(
                session
                    .world_objects()
                    .authored_model53()
                    .iter()
                    .find(|row| row.source_entity_index == source.source_entity_index)
                    .unwrap()
                    .shift_rot_x,
                384
            );
            let next_children = session.world_objects().model17_spawned_children().len() - first_children;
            assert!(
                next_children > 3,
                "SEARCH class2 must not repeat the class0 three-cell shape"
            );
        }
    }

    #[test]
    fn cf14_level3_bee_source_audio_preserves_callback_rng_and_cadence() {
        const BEE_ROW: u16 = 149;

        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let player_entity_index = campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;
        let feature = campaign
            .simulation()
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .find(|feature| feature.index == BEE_ROW)
            .copied()
            .expect("Level 3 package contains Bee row 149");
        let initial = campaign
            .simulation_mut()
            .allocate_authored_bee_feature(feature)
            .expect("package-present Bee allocates through its ordinary constructor");
        let source_slot = initial.source_entity_index;

        let mut target_after_move = initial.position;
        crate::move_entity(&mut target_after_move, initial.yaw, 0, initial.actual_speed);
        campaign
            .simulation_mut()
            .set_entity_position(player_entity_index, target_after_move)
            .expect("place the real player on the Bee's post-move awareness point");
        let mut action17 = initial;
        action17.action = 17;
        action17.source_byte_3e = 0;
        // sub_68C70 runs before action 17. The nearby player arms a fresh
        // perception window on this turn, before the two jitter draws.
        action17.source_byte_39 = 0;
        action17.proximity_delay = 0;
        action17.target_entity_index = None;
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .replace_authored_bee_for_test(action17)
        );

        let action17_cursor = campaign.simulation().effect_journal().records().len();
        let _ = campaign.step(PlayerCommand::default(), 0);
        let first = next_rng16(initial.entity_rng);
        let second = next_rng16(first);
        let third = next_rng16(second);
        let acquired = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .copied()
            .expect("action-17 Bee remains live");
        assert_eq!(acquired.source_byte_39, 16);
        assert_eq!(acquired.target_entity_index, Some(player_entity_index));
        assert_eq!((acquired.action, acquired.entity_rng), (18, third));
        let action17_sounds = campaign.simulation().effect_journal().records()[action17_cursor..]
            .iter()
            .filter_map(|record| match record.effect {
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::BeeAttack,
                    entity_index,
                    player_index: -1,
                    sound_id,
                }) if entity_index == source_slot => Some((record.sequence, sound_id)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(action17_sounds.len(), 1);
        assert_eq!(action17_sounds[0].1, (third & 1) + 12);

        let off_cadence_rng = acquired.entity_rng;
        let off_cadence_cursor = campaign.simulation().effect_journal().records().len();
        let _ = campaign.step(PlayerCommand::default(), 0);
        let off_cadence = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .copied()
            .expect("off-cadence Bee remains live");
        assert_eq!(off_cadence.entity_rng, off_cadence_rng);
        assert!(
            campaign.simulation().effect_journal().records()[off_cadence_cursor..]
                .iter()
                .all(|record| !matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        FlightEvent::PrepareSound {
                            audio_site: crate::MissionAudioSite::BeeAttack,
                            entity_index,
                            ..
                        }
                    ) if entity_index == source_slot
                ))
        );

        let mut contact = off_cadence;
        contact.source_byte_3e = 0;
        contact.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
        contact.target_entity_index = Some(player_entity_index);
        let live_player_position = campaign.simulation().session.state.live.core.state.position;
        contact.position = Position {
            x: live_player_position.x.wrapping_add(
                u16::try_from(LEVEL2_BEE_CONTACT_RADIUS - 1).expect("Bee contact radius fits u16"),
            ),
            y: live_player_position.y,
            z: live_player_position.z,
        };
        assert!(
            campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .replace_authored_bee_for_test(contact)
        );
        let contact_cursor = campaign.simulation().effect_journal().records().len();
        let _ = campaign.step(PlayerCommand::default(), 0);
        let contact_rng = next_rng16(off_cadence_rng);
        let contacted = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .copied()
            .expect("contacting Bee remains live");
        assert_eq!(contacted.entity_rng, contact_rng);
        let contact_sounds = campaign.simulation().effect_journal().records()[contact_cursor..]
            .iter()
            .filter_map(|record| match record.effect {
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::BeeAttack,
                    entity_index,
                    player_index: -1,
                    sound_id,
                }) if entity_index == source_slot => Some((record.sequence, sound_id)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(contact_sounds.len(), 1);
        assert_eq!(contact_sounds[0].1, (contact_rng & 1) + 12);
        assert!(action17_sounds[0].0 < contact_sounds[0].0);

        for (tag, expected_hash) in [
            (
                SourceAudioCallTag::BeeAction17Acquire,
                "2200cca745cfe455d9fbd0dc0624b00c43948b2f8e7ee9236b34fc4a0a86f4f4",
            ),
            (
                SourceAudioCallTag::BeeAction18Contact,
                "61ff6913f34e4284a2b98125cb5ea0915db5e5530e9ab5c567cb216e87cec4d6",
            ),
        ] {
            assert_eq!(
                crate::SOURCE_AUDIO_CALL_BINDINGS
                    .iter()
                    .find(|(candidate, _)| *candidate == tag)
                    .map(|(_, hash)| *hash),
                Some(expected_hash)
            );
        }
    }

    #[test]
    fn cf14_level3_terrain_controller_preserves_rng_audio_and_reset() {
        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let reset_hash = campaign.state_hash();
        let terrain_rng = campaign
            .simulation()
            .session
            .state
            .live
            .terrain
            .terrain_rng();
        let controller_rng =
            campaign.simulation().session.state.live.arena.entities[94].entity_rng;

        // Group 2's real row-146 command is proven in the package-chain test.
        // Start at its resulting controller state here so this focused test
        // owns only the package-present controller callback and replay.
        {
            let controller = &mut campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .entities[94];
            controller.set_life(2);
        }
        let terrain_before = campaign.terrain_hash();
        let _ = campaign.step(PlayerCommand::default(), 0);
        let controller = &campaign.simulation().session.state.live.arena.entities[94];
        assert_eq!((controller.life, controller.subspell_index), (2, 47));
        assert_ne!(campaign.terrain_hash(), terrain_before);
        assert_eq!(controller.entity_rng, controller_rng);
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .terrain
                .terrain_rng(),
            terrain_rng
        );
        assert!(
            campaign
                .effects_after(
                    crate::campaign::journal::EffectCursor {
                        generation: campaign.generation(),
                        next_sequence: 0,
                    },
                    16_384,
                )
                .expect("terrain close journal")
                .records
                .iter()
                .any(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        crate::FlightEvent::PrepareSound {
                            entity_index: 94,
                            sound_id: 47,
                            ..
                        }
                    )
                ))
        );
        let close_hash = campaign.state_hash();
        let close_effects = campaign
            .effects_after(
                crate::campaign::journal::EffectCursor {
                    generation: campaign.generation(),
                    next_sequence: 0,
                },
                16_384,
            )
            .expect("complete terrain close replay journal")
            .records;

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);
        {
            let controller = &mut campaign
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .entities[94];
            controller.set_life(2);
        }
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(campaign.state_hash(), close_hash);
        assert_eq!(
            campaign
                .effects_after(
                    crate::campaign::journal::EffectCursor {
                        generation: campaign.generation(),
                        next_sequence: 0,
                    },
                    16_384,
                )
                .expect("replayed terrain close journal")
                .records,
            close_effects
        );
    }

    #[test]
    fn level_two_nyphur_possession_tiered_negatives_emit_no_sound_or_projectile() {
        let mut invalid = level_two_nyphur_possession_session();
        invalid.select_campaign_entry_stage();
        install_nyphur_possession_profile(&mut invalid, 0);
        // A table life above three suppresses allocation in sub_69640;
        // mismatched holder profile fields alone are not a source gate.
        std::sync::Arc::make_mut(&mut invalid.session.definition)
            .possession_properties
            .tiers[0]
            .source_life = 4;
        invalid.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            invalid
                .shared_spells()
                .activation_events()
                .iter()
                .all(|event| !matches!(event, FlightEvent::PrepareSound { sound_id: 40, .. }))
        );
        assert!(
            invalid
                .world_objects()
                .possession_projectiles()
                .iter()
                .all(|projectile| !projectile.active)
        );

        let mut allocation_failure = level_two_nyphur_possession_session();
        allocation_failure.select_campaign_entry_stage();
        install_nyphur_possession_profile(&mut allocation_failure, 1);
        allocation_failure.arena.slots.free_slots.clear();
        allocation_failure.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            allocation_failure
                .shared_spells()
                .activation_events()
                .iter()
                .all(|event| !matches!(event, FlightEvent::PrepareSound { sound_id: 40, .. }))
        );
        assert!(
            allocation_failure
                .world_objects()
                .possession_projectiles()
                .iter()
                .all(|projectile| !projectile.active)
        );

        let mut tier_two_without_castle = level_two_nyphur_possession_session();
        tier_two_without_castle.select_campaign_entry_stage();
        install_nyphur_possession_profile(&mut tier_two_without_castle, 2);
        if let Some(player) = tier_two_without_castle
            .session
            .state
            .live
            .shared_spells
            .players
            .iter_mut()
            .find(|player| player.entity_index == LEVEL2_NYPHUR_ENTITY_INDEX)
        {
            player.record[42..44].fill(0);
        }
        tier_two_without_castle.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            tier_two_without_castle
                .shared_spells()
                .activation_events()
                .iter()
                .all(|event| !matches!(event, FlightEvent::PrepareSound { sound_id: 40, .. }))
        );
        assert!(
            tier_two_without_castle
                .world_objects()
                .possession_projectiles()
                .iter()
                .all(|projectile| !projectile.active)
        );
    }
