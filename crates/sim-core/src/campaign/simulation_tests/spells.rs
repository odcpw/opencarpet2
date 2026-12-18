    #[test]
    fn payahandra_source_spell_census_tracks_group_zero_pickup_and_revival() {
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::PlayerCommand;

        fn collect(campaign: &mut CampaignSession, slot: u16, family: u8, historical: bool) {
            let pickup = campaign.simulation().shared_spells().pickup(slot)
                .expect("the actual source pickup is present").clone();
            assert_eq!((pickup.class, pickup.model, pickup.action), (15, family, family * 3 + 1));
            let player = campaign.simulation().state.entity_index;
            // Hold the declared arrival pose at the real pickup while its
            // source callback relaxes Z and waits for its phase&3 visit.
            for _ in 0..12 {
                let position = campaign.simulation().shared_spells().pickup(slot)
                    .expect("the uncollected source pickup remains present").position;
                campaign.simulation_mut().set_entity_position(player, position).unwrap();
                campaign.simulation_mut().step_outer_turn(PlayerCommand::default(), 0);
                let sim = campaign.simulation();
                assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "ordinary pickup dispatch failed: {:?}", sim.dispatch_events());
                let collected_legacy_speed = historical && sim.dispatch_events().iter().any(|event| matches!(event,
                    Mc2DispatchEvent::SharedPickup { source_slot, result: Some(step), .. }
                        if *source_slot == slot && step.collected));
                if collected_legacy_speed || sim.shared_spells().local_player().acquired_spell_flags[usize::from(family)] != 0 {
                    return;
                }
            }
            let sim = campaign.simulation();
            let pickup = sim.shared_spells().pickup(slot).unwrap();
            panic!("real family {family} pickup was not acquired; action={} owner={} phase={}",
                pickup.action, pickup.source_spell_parent_entity_index(), pickup.phase);
        }

        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-level2-vault-successor-closure-20261025");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2).unwrap();
        // The retained earned NightSpire result carries these three families.
        // This declares that entry boundary, then leaves both actual jar
        // acquisition callbacks and the source statistics collector live.
        campaign.rebuild_for_spell_carry(&[0, 1, 2], Some(0)).unwrap();
        let speed_slot = campaign.simulation().entities().iter()
            .find(|row| row.active && row.class == 15 && row.model == 3 && row.action == 10
                && row.position.x == 167 * 256 + 128 && row.position.y == 59 * 256 + 128)
            .expect("group-zero authored Speed row 207 is an actual live pickup").index;
        assert_eq!(campaign.simulation().completion_statistics().spells_found_percent, 0);
        assert_eq!(speed_slot, 75, "this imported Speed pickup exercises the formerly special slot");
        let mut old_contact = campaign.clone();
        old_contact.simulation_mut().set_replay_legacy_spell_pickup(true);
        old_contact.simulation_mut().set_replay_legacy_source_results(true);
        collect(&mut old_contact, speed_slot, 3, true);
        assert_eq!(old_contact.simulation().shared_spells().local_player().acquired_spell_flags[3], 0,
            "historical Speed contact retains its original publication behavior");
        let old_hash = old_contact.state_hash();
        old_contact.simulation_mut().set_replay_legacy_source_results(false);
        old_contact.simulation_mut().set_replay_legacy_spell_pickup(false);
        assert_eq!(old_contact.state_hash(), old_hash,
            "crossing the replay boundary does not rewrite the recorded Speed contact");
        collect(&mut campaign, speed_slot, 3, false);
        let sim = campaign.simulation();
        let owner = sim.state.entity_index;
        let holder = &sim.entities()[usize::from(speed_slot)];
        assert_eq!((holder.action, holder.source_spell_parent_entity_index()), (9, owner));
        let owners = sim.session.state.live.core.players.iter()
            .chain(sim.session.state.live.shared_spells.players.iter())
            .filter(|player| player.entity_index == owner)
            .collect::<Vec<_>>();
        assert_eq!(owners.len(), 2, "both authoritative player projections are present");
        for player in owners {
            assert_eq!(player.acquired_spell_flags[3], 1);
            assert_eq!(player.enabled_spell_holders[3], speed_slot);
        }
        assert_eq!(campaign.simulation().completion_statistics().spells_found_percent, 0,
            "group-zero Speed is collectible but was consumed before the source availability census");

        // This is an explicit group prerequisite, not a claimed earned route.
        // The ordinary constructor and pickup callback produce the real Shield.
        campaign.simulation_mut().activate_authored_group_prerequisite_for_test(22).unwrap();
        let shield_slot = *campaign.simulation().shared_spells().authored_pickup_slots().get(&155)
            .expect("group 22 materializes the real authored Shield jar");
        collect(&mut campaign, shield_slot, 6, false);
        assert_eq!(campaign.simulation().completion_statistics().spells_found_percent, 50,
            "the entry census retains Shield and Invisibility until a revival refresh");
        assert!(!campaign.simulation().session.state.live.activation.consumed.contains(&156));

        let mut historical = campaign.clone();
        historical.simulation_mut().set_replay_legacy_source_results(true);
        for candidate in [&mut campaign, &mut historical] {
            candidate.step(PlayerCommand { opcode: 0x0f, ..Default::default() }, 0);
            let sim = candidate.simulation();
            assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "source revival dispatch failed: {:?}", sim.dispatch_events());
            assert_eq!(sim.completion_statistics().spells_found_percent, 0,
                "revival recounts only still-authored Invisibility");
        }
        assert_ne!(campaign.state_hash(), historical.state_hash(),
            "a new revival's distinct census contributes to the current state hash");
        let historical_hash = historical.state_hash();
        historical.simulation_mut().set_replay_legacy_source_results(false);
        assert_eq!(historical.state_hash(), historical_hash,
            "crossing the replay boundary alone must not alter an existing census hash");
    }

    #[test]
    fn spell_menu_help_reads_source_holders_costs_and_progress_without_advancing() {
        let spells_path = std::env::var_os("MC_SPELLS_DAT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/remc2-native-runtime/CD_Files/DATA/SPELLS.DAT"),
            PathBuf::from,
        );
        let source = std::fs::read(spells_path).expect("actual owner source thresholds");
        assert_eq!(source.len(), 26 * 80);
        for (family, thresholds) in SPELL_TIER_THRESHOLDS.iter().enumerate() {
            for (tier, threshold) in thresholds.iter().enumerate() {
                let offset = family * 80 + 2 + tier * 26 + 12;
                assert_eq!(*threshold, i32::from_le_bytes(source[offset..offset + 4].try_into().unwrap()));
            }
        }
        let mut campaign = CampaignSession::open(
            level_one_descriptor_fixture_path(), CampaignSelection::LEVEL1,
        ).expect("real ordinary source owner");
        let simulation = campaign.simulation_mut();
        // Declared retained-carry setup uses the existing actual holder
        // constructors. It is not an earned acquisition or UI input claim.
        simulation.apply_carried_spell_families(&[2, 4, 12, 25], Some(4)).unwrap();
        let before = simulation.campaign_state_hash();
        let tick = simulation.state.tick;
        let morph = simulation.spell_menu_help(4).unwrap();
        assert!(morph.is_standard && morph.definition_enabled);
        assert_eq!(morph.title_records, [199, 200, 201]);
        assert_eq!(morph.castle_blocked, [true, true, true]);
        assert_eq!(morph.tier_mana_costs, [10_000, 20_000, 40_000]);
        assert_eq!(morph.experience_thresholds, [0, 350, 1_050]);
        assert_eq!(morph.selected_tier, 0);
        let cave = simulation.spell_menu_help(25).unwrap();
        assert!(!cave.is_standard && !cave.definition_enabled,
            "retained Cave holder is excluded outside its source environment");
        let castle = simulation.spell_menu_help(2).unwrap();
        assert_eq!(castle.tier_mana_costs, [1_000, 1_250, 5_000]);
        assert_eq!(castle.castle_blocked, [false; 3]);
        for family in 0..26 {
            assert_eq!(simulation.spell_menu_help(family), simulation.spell_menu_help(family));
        }
        assert_eq!(simulation.campaign_state_hash(), before);
        assert_eq!(simulation.state.tick, tick);

        // Exact current scalar boundary controls, separate from acquisition:
        // wrap the two signed source experience words and exercise blink's
        // active counter/color phase without performing a source frame.
        let player = &mut simulation.session.state.live.shared_spells.local_player;
        player.persistent_spell_experience[4] = i32::MAX;
        player.runtime_spell_experience[4] = 1;
        player.family_selected_tiers[4] = 1;
        let slot = player.enabled_spell_holders[4];
        let holder = simulation.session.state.live.shared_spells.pickup_mut(slot).unwrap();
        holder.active_value = 1;
        holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
        // Carried holders also own their current arena row. Keep both
        // authoritative projections coherent for this scalar boundary.
        let current_holder = holder.clone();
        simulation.session.state.live.arena.entities[usize::from(slot)] = current_holder;
        simulation.session.state.scratch.day_hud_color_phase_1 = 1;
        let active = simulation.spell_menu_help(4).unwrap();
        assert_eq!(active.experience, i32::MIN);
        assert_eq!(active.selected_tier, 1, "retained selector is independent of physical tier");
        assert!(active.blink_hidden);
        simulation.session.state.scratch.day_hud_color_phase_1 = 0;
        assert!(!simulation.spell_menu_help(4).unwrap().blink_hidden);
        simulation.session.state.live.shared_spells.local_player.castle_destroyed = 1;
        let owner = simulation.session.state.live.shared_spells.local_player.entity_index;
        simulation.session.state.live.shared_spells.players.iter_mut()
            .find(|player| player.entity_index == owner).unwrap().castle_destroyed = 1;
        assert_eq!(simulation.spell_menu_help(2).unwrap().tier_mana_costs, [4_000, 4_250, 8_000]);
        simulation.session.state.live.shared_spells.local_player.enabled_spell_holders[4] = 0;
        let discovered = simulation.spell_menu_help(4).unwrap();
        assert!(!discovered.is_standard && discovered.discovered,
            "source discovery survives without a current holder");
        simulation.session.state.live.shared_spells.local_player.enabled_spell_holders[4] = u16::MAX;
        assert_eq!(simulation.spell_menu_help(4), None,
            "an invalid source relation is unavailable metadata, not an affordable spell");
    }

    #[test]
    fn cave_all_spell_menu_prices_match_selected_holders_and_hud() {
        let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
        let selection = CampaignSelection::ordinary(4).unwrap();
        let mut campaign = CampaignSession::open_with_owner_cache(
            generated.join("mc-bhq6-ordinary-20261025-zclu5fjj/level4"),
            generated.join("mc-oi62-environment-level4-audio-v3"),
            selection,
        ).expect("the qualified original Spider Cave and its owner cache");
        let base = campaign.simulation_mut();
        assert_eq!(base.canonical_terrain().map_type(), MapType::Cave);
        // A declared final-victory carry exercises every real selection. It
        // is a fixture boundary, not a claim that this session earned it.
        let families = (0_u8..26).collect::<Vec<_>>();
        base.apply_carried_spell_families(&families, Some(0)).unwrap();
        let progression = base.final_victory_spell_progression();
        base.apply_carried_spell_progression(&progression).unwrap();
        for family in 0..26 {
            assert_ne!(base.shared_spells().local_player().enabled_spell_holders[family], 0,
                "the final carry must actually allocate family {family}");
        }

        let owner = base.state.entity_index;
        let castle = base.fixture_world_objects_mut()
            .build_castle(Position::default(), owner).expect("controlled Castle constructor");
        base.fixture_world_objects_mut().castle_at_mut(castle).unwrap().level = 1;
        {
            let live = &mut base.session.state.live;
            live.shared_spells.local_player.record[42..44].copy_from_slice(&castle.to_le_bytes());
            for player in live.shared_spells.players.iter_mut().chain(live.core.players.iter_mut()) {
                if player.entity_index == owner {
                    player.record[42..44].copy_from_slice(&castle.to_le_bytes());
                }
            }
        }

        let spells_path = std::env::var_os("MC_SPELLS_DAT").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/remc2-native-runtime/CD_Files/DATA/SPELLS.DAT"),
            PathBuf::from,
        );
        let source = std::fs::read(spells_path).expect("original retail SPELLS.DAT");
        assert_eq!(source.len(), 26 * 80);
        for family in 0_u8..26 {
            assert_eq!(source[usize::from(family) * 80], 3);
            let ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|entry| *entry == family)
                .expect("each family has an original menu index") as i8;
            for tier in 0_u8..3 {
                for treasury in [0, 200_000] {
                    let mut live = base.clone();
                    assert!(live.fixture_world_objects_mut()
                        .set_castle_mana_prerequisite_for_test(castle, treasury));
                    live.step_outer_turn(PlayerCommand {
                        opcode: 31, argument_1: ui, argument_2: tier as i8,
                        ..PlayerCommand::default()
                    }, 0);
                    assert!(live.dispatch_events().iter().all(|event|
                        !matches!(event, Mc2DispatchEvent::Error { .. })),
                        "family {family} tier {tier} treasury {treasury}: {:?}", live.dispatch_events());
                    let holder_slot = live.shared_spells().local_player()
                        .enabled_spell_holders[usize::from(family)];
                    let holder = live.shared_spells().pickup(holder_slot).unwrap();
                    let menu = live.spell_menu_help(family).unwrap();
                    let hud = live.day_hud_for(selection).unwrap();
                    assert!(menu.is_standard && menu.definition_enabled);
                    assert_eq!((holder.model, holder.level_gate), (family, tier as i8));
                    assert_eq!((hud.left.holder_entity_index, hud.left.model, hud.left.tier),
                        (holder_slot, family, tier as i8));
                    let offset = usize::from(family) * 80 + 2 + usize::from(tier) * 26;
                    let source_cost = i32::from_le_bytes(source[offset + 4..offset + 8].try_into().unwrap());
                    let source_gate = if family == 23 {
                        // SetDefaultSpells adjusts Fool's Mana after the
                        // retail row is loaded (Spells.cpp:136-138).
                        [50_000, 70_000, 90_000][usize::from(tier)]
                    } else {
                        i32::from_le_bytes(source[offset + 8..offset + 12].try_into().unwrap())
                    };
                    let expected_cost = if family == 2 { [10_000, 12_500, 15_000][usize::from(tier)] }
                        else { source_cost };
                    assert_eq!(menu.tier_mana_costs[usize::from(tier)], expected_cost,
                        "source cost: family {family}, tier {tier}");
                    assert_eq!((holder.max_mana, hud.left.max_mana), (expected_cost, expected_cost),
                        "equipped cost: family {family}, tier {tier}");
                    let current_treasury = live.world_objects().castle_at(castle).unwrap().mana;
                    assert_eq!(menu.castle_blocked[usize::from(tier)],
                        source_gate != 0 && current_treasury < source_gate,
                        "Castle prerequisite: family {family}, tier {tier}");
                    assert_eq!(menu.mana_unavailable, hud.left.help_unavailable);
                    assert_eq!(hud.left.caster_mana, live.shared_spells().player_mana());
                }
            }
        }
    }

    #[test]
    fn owner_invisible_gate_reaches_public_cast_and_paid_first_pulse() {
        use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
        use crate::game_session::{GameCommand, GameSession, SessionGuard};
        let package = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2"),
            PathBuf::from,
        );
        let definition = Arc::new(load_mc2_campaign(
            &package, &crate::game_definition::default_catalog().unwrap(),
        ).unwrap());
        for (castle_mana, allowed) in [(19_999, false), (20_000, true)] {
            let mut frames = Vec::new();
            let mut initial_hash = None;
            for cast_selected in [false, true] {
            let mut game = GameSession::open(&Mc2CampaignAdapter, definition.clone(), 912,
                Mc2CampaignInputs::new(&package)).unwrap();
            let simulation = game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut();
            // Declared prior carry and Castle/resource boundary controls;
            // actual constructors, public cast and scheduled paid pulse run.
            simulation.apply_carried_spell_families(&[2, 11], Some(11)).unwrap();
            let owner = simulation.state.entity_index;
            let castle = simulation.fixture_world_objects_mut().build_castle(Position::default(), owner).unwrap();
            assert!(simulation.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, castle_mana));
            let live = &mut simulation.session.state.live;
            live.shared_spells.local_player.record[42..44].copy_from_slice(&castle.to_le_bytes());
            for player in live.shared_spells.players.iter_mut().chain(live.core.players.iter_mut()) {
                if player.entity_index == owner {
                    player.record[42..44].copy_from_slice(&castle.to_le_bytes());
                }
            }
            live.shared_spells.player_mana = 20_000;
            live.shared_spells.caster.mana = 20_000;
            live.shared_spells.player_entity.set_mana(20_000);
            live.shared_spells.player_entity.set_mana_regen(0);
            for row in &mut live.shared_spells.player_entities {
                if row.index == owner { row.set_mana(20_000); row.set_mana_regen(0); }
            }
            live.arena.entities[usize::from(owner)].set_mana(20_000);
            live.arena.entities[usize::from(owner)].set_mana_regen(0);
            if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = 20_000; }
            assert_eq!(simulation.spell_menu_help(11).unwrap().castle_blocked[0], !allowed);
            let hash = simulation.campaign_state_hash();
            assert_eq!(*initial_hash.get_or_insert(hash), hash,
                "cast and no-cast controls begin at the same authoritative state");
            let identity = game.identity();
            game.step(SessionGuard { session_id: identity.session_id, generation: identity.generation,
                expected_tick: identity.tick }, GameCommand {
                select_spell: Some(crate::game_definition::SemanticId::parse("spell.invisibility").unwrap()),
                cast_selected, ..GameCommand::default()
            }).unwrap();
            let simulation = game.backend().compatibility_campaign().simulation();
            let pulse = simulation.shared_spells().invisible_state().expect("actual Invisible owner");
            assert_eq!(pulse.mana_regen_requirement, 20_000);
            assert_eq!(pulse.active_value > 0, cast_selected && allowed,
                "actual Castle mana {castle_mana}, cast {cast_selected}");
            assert_eq!(pulse.mana_cost, 9_000);
            assert_eq!(pulse.experience_awarded, i32::from(cast_selected && allowed));
            assert_eq!(game.identity().tick, identity.tick + 1);
            frames.push(pulse);
            }
            let ordinary = frames[0];
            let cast = frames[1];
            // Ordinary player upkeep can publish positive regeneration in
            // this same outer frame. Source68DE0 replaces a nonnegative
            // flow with the first-pulse debit; an existing debt accumulates.
            let expected_regen = if allowed {
                if ordinary.parent_mana_regen >= 0 { -9_000 }
                else { ordinary.parent_mana_regen.wrapping_sub(9_000) }
            } else { ordinary.parent_mana_regen };
            assert_eq!(cast.parent_mana_regen, expected_regen,
                "only an admitted paid pulse changes the matched ordinary flow");
        }
    }

    #[test]
    fn historical_speed_pickup_handoff_keeps_phase_and_does_not_overwrite_reuse() {
        let mut historical = crate::native_world::tests::level_two_campaign_session();
        historical.set_replay_legacy_spell_pickup(true);
        for _ in 0..4 {
            historical.step_outer_turn(PlayerCommand::default(), 0);
            assert!(historical.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        let typed = historical.shared_spells().pickup(75).unwrap().clone();
        let raw = &historical.entities()[75];
        assert_eq!((typed.class, typed.model, typed.action), (15, 3, 10));
        assert_ne!(typed.phase, raw.phase, "old callback retains its own phase");
        let recorded_hash = historical.campaign_state_hash();
        historical.set_replay_legacy_spell_pickup(false);
        assert_eq!(historical.campaign_state_hash(), recorded_hash,
            "the recorded prefix is unchanged until a new source pass");

        let mut replaced = historical.clone();
        let live = &mut replaced.session.state.live;
        live.arena.finish_source_group();
        crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, 75);
        let replacement = crate::native_world::alliance_spell::construct_impact(
            &mut live.arena, &mut live.terrain,
        ).expect("NewEvent reuses the historical pickup slot");
        assert_eq!(replacement, 75);
        let new_row = live.arena.entities[75].clone();
        replaced.reconcile_legacy_spell_pickup().unwrap();
        assert_eq!(replaced.entities()[75], new_row,
            "the deferred handoff cannot overwrite a reused incarnation");

        historical.step_outer_turn(PlayerCommand::default(), 0);
        assert!(historical.dispatch_events().iter().all(|event|
            !matches!(event, Mc2DispatchEvent::Error { .. })));
        let joined = historical.shared_spells().pickup(75).unwrap();
        assert_eq!(joined.phase, typed.phase.wrapping_add(1));
        assert_eq!(historical.entities()[75].phase, joined.phase,
            "the new generic callback uses and republishes the old source phase");
    }

    #[test]
    fn imported_spell_dispatch_uses_current_row_after_reclaim_and_new_event() {
        let mut campaign = CampaignSession::open(
            level_one_descriptor_fixture_path(), CampaignSelection::LEVEL1,
        ).expect("real source package");
        let base = campaign.simulation_mut();
        base.apply_carried_spell_families(&[7], Some(7)).unwrap();
        let player = base.state.entity_index;
        let slot = base.shared_spells().local_player().enabled_spell_holders[7];
        for action in [21, 22] {
            let mut session = base.clone();
            let live = &mut session.session.state.live;
            // Declared route controls cover the active and dropped roles of
            // one real carried holder; both remain current while hidden.
            let source = &mut live.arena.entities[usize::from(slot)];
            source.set_source_action(action);
            source.set_control_flags(source.control_flags | 0x400);
            live.shared_spells.sync_pickup_from_authority(source);
            let old = live.arena.handle(slot).unwrap();
            assert!(matches!(session.resolve_source_plan(slot, player),
                Some(ResolvedSourcePlan::Callback(visit))
                    if visit.route == SourceRoute::ImportedSpellSource));

            let live = &mut session.session.state.live;
            live.arena.finish_source_group();
            crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, slot);
            assert!(live.arena.resolve(old).is_none());
            assert!(live.shared_spells.pickup(slot).unwrap().active,
                "the stale convenience projection is deliberately retained");
            assert!(session.resolve_source_plan(slot, player).is_none(),
                "a reclaimed source must not dispatch its cached spell callback");

            let live = &mut session.session.state.live;
            let replacement = crate::native_world::alliance_spell::construct_impact(
                &mut live.arena, &mut live.terrain,
            ).expect("ordinary NewEvent reuses the reclaimed address");
            assert_eq!(replacement, slot);
            assert_ne!(live.arena.handle(slot), Some(old));
            assert!(matches!(session.resolve_source_plan(slot, player),
                Some(ResolvedSourcePlan::Callback(visit))
                    if visit.route == SourceRoute::Imported
                        && visit.handler == ExistingHandler::Fields
                        && visit.key.selector == BehaviorSelector::ClassAction {
                            class: 10, action: 81,
                        }));
        }
        let mut speed = crate::native_world::tests::level_two_campaign_session();
        let player = speed.state.entity_index;
        let row = &speed.entities()[75];
        assert_eq!((row.class, row.model, row.action), (15, 3, 10));
        assert!(matches!(speed.resolve_source_plan(75, player),
            Some(ResolvedSourcePlan::Callback(visit)) if visit.route == SourceRoute::ImportedSpellSource),
            "current play routes the imported row by its class and action");
        speed.set_replay_legacy_spell_pickup(true);
        assert!(matches!(speed.resolve_source_plan(75, player),
            Some(ResolvedSourcePlan::Callback(visit)) if visit.route == SourceRoute::SpeedPickup),
            "recorded history retains its original callback");
        speed.set_replay_legacy_spell_pickup(false);
        let live = &mut speed.session.state.live;
        live.arena.finish_source_group();
        crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, 75);
        assert!(live.shared_spells.pickup(75).unwrap().active);
        assert!(speed.resolve_source_plan(75, player).is_none(),
            "the legacy Speed route must also reject its reclaimed source");
    }

    #[test]
    fn level14_public_meteor_retires_original_authored_creature28() {
        use crate::native_world::creatures::creature_28::mc2::{
            start_callback_damage_trace, take_callback_damage_trace,
        };
        use crate::native_world::creatures::creature_28::{
            SOURCE_ATTACK_ACTION, SOURCE_ATTACK_VISUAL, SOURCE_DESCRIPTOR,
        };
        use crate::campaign::source_arena::CreatureRootOrigin;

        let mut session = creature28_level14_session();
        let player = session.state.entity_index;
        // Declared prior-campaign MeteorIII, XP, Castle and player resources.
        // One player-only collision-boundary placement follows the original
        // actor's naturally exposed attack body; the real projectile and
        // damage impact remain required, without relying on homing admission.
        // Prepare the real holder before admitting the source encounter.
        session.apply_carried_spell_families(&[9], Some(9)).unwrap();
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            session.fixture_world_objects_mut().set_castle_stage_footprint(stage, footprint);
        }
        let site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x|
            Position { x: x * 2048, y: y * 2048, z: 0 }))
            .find(|position| !session.world_objects().castle_projectile_site_blocked(
                *position, session.entities(), session.canonical_terrain(),
            )).expect("ordinary source Castle site");
        let castle = session.fixture_world_objects_mut().build_castle(site, player).unwrap();
        assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, 200_000));
        session.fixture_shared_spells_mut().award_spell_experience(player, 9, 5_000);
        {
            let live = &mut session.session.state.live;
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_max_life(200_000);
            parent.set_life(200_000);
            parent.max_mana = 200_000;
            parent.record[144..148].copy_from_slice(&200_000_i32.to_le_bytes());
            parent.set_mana(200_000);
            parent.set_mana_regen(0);
            let parent = parent.clone();
            live.player_life = parent.life;
            live.shared_spells.sync_player_entity_from_authority(&parent);
            live.shared_spells.player_mana = parent.mana;
            live.shared_spells.caster.mana = parent.mana;
            live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
            if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = parent.mana; }
        }
        let ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 9).unwrap() as i8;
        session.step_outer_turn(PlayerCommand {
            opcode: 31, argument_1: ui, argument_2: 2, ..Default::default()
        }, 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        let holder = session.shared_spells().local_player().enabled_spell_holders[9];
        assert_ne!(holder, 0);
        assert_eq!(session.shared_spells().pickup(holder).unwrap().level_gate, 2);
        assert!(!session.shared_spells().free_spell_usage);
        let holder_handle = session.source_arena().handle(holder).unwrap();
        let caster_handle = session.source_arena().handle(player).unwrap();
        let root = admit_level14_creature28(&mut session);
        let survivor = session.creature_runtime_census().roots_of_kind(CreatureKind::Creature28)
            .find(|root| root.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 512 }))
            .expect("the other original authored512 remains in the full group").handle;
        let original = session.entities()[usize::from(root.source_slot)].clone();
        assert_eq!((original.class, original.model, original.life, original.max_life), (5, 28, 8000, 8000));
        assert!(session.campaign_entity_presentations(0).unwrap().iter()
            .any(|view| view.entity_index == root.source_slot));
        // Reuse the ordinary encounter's fixed player-only lure. The original
        // actor must select and complete its real3->4 transformation; no NPC
        // position, phase, health, RNG, animation or lifetime is written.
        let mut lure = original.position;
        crate::move_entity(&mut lure, original.yaw, 0, 768);
        lure.z = lure.z.wrapping_add(384);
        session.set_entity_position(player, lure).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        let mut lure_history = Vec::new();
        let mut exposed = None;
        for turn in 0..320 {
            start_callback_damage_trace(root);
            session.step_outer_turn(PlayerCommand::default(), 0);
            let visits = take_callback_damage_trace();
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })),
                "lure turn{turn}: {:?}", session.dispatch_events());
            assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
            for visit in visits {
                if let Some(after) = &visit.after {
                    if visit.actor == root && visit.before.action == SOURCE_ATTACK_ACTION
                        && visit.before.record[74] == 3 && after.action == SOURCE_ATTACK_ACTION
                        && after.record[74] == 4
                    {
                        exposed = Some((turn, after.clone()));
                    }
                    if lure_history.len() < 64 && (turn < 4 || visit.before.action != after.action
                        || visit.before.record[74] != after.record[74]) {
                        lure_history.push((turn, visit));
                    }
                }
            }
            if exposed.is_some() { break; }
        }
        let (exposed_turn, exposed) = exposed.unwrap_or_else(||
            panic!("original511 must naturally expose its attack body: lure={lure:?} history={lure_history:?}"));
        let current = session.entities()[usize::from(root.source_slot)].clone();
        assert_eq!((current.action, current.record[74], current.position),
            (SOURCE_ATTACK_ACTION, 4, exposed.position), "the observed attack boundary is still current");
        assert_eq!((current.parameter_relation, current.particle_parameter_index,
            u16::from_le_bytes([current.record[48], current.record[49]])),
            (Some(SOURCE_DESCRIPTOR), Some(SOURCE_ATTACK_VISUAL), 24));
        assert_eq!((current.array_pitch(), current.array_roll(), current.array_fov()), (384, 384, 768));
        assert_eq!((current.life, current.max_life), (8000, 8000));
        assert_ne!(current.control_flags & 8, 0, "the real exposed body is collidable");
        assert!(session.campaign_entity_presentations(0).unwrap().iter().any(|view|
            view.entity_index == root.source_slot && view.render_parameter_index == SOURCE_ATTACK_VISUAL));
        // One declared player-only placement over that current body. The
        // enlarged live collision, not a replacement of cleared source heads,
        // must receive the single downward public Meteor activation.
        let origin = Position { z: current.position.z.wrapping_add(1024), ..current.position };
        session.set_entity_position(player, origin).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        assert_eq!(session.source_arena().handle(holder), Some(holder_handle));
        assert_eq!(session.shared_spells().local_player().enabled_spell_holders[9], holder);
        let caster = &session.entities()[usize::from(player)];
        let aim = crate::combat::projectile::projectile_guidance_angles(
            Position { z: caster.position.z.wrapping_add(caster.array_fov()), ..caster.position },
            Position { z: current.position.z.wrapping_add(current.array_yaw()), ..current.position },
        );
        assert_eq!(aim.1, 512, "the sole firing aim points down from the fixed overhead placement");
        let mut no_cast = session.clone();
        let credit_before = session.world_objects().authored_bee_kill_census(player);
        let meteor = crate::level_definition::METEOR_PROPERTIES.tiers[2];
        // One actual impact supplies the source's repeated1600 pulses;
        // six accepted writes are needed to defeat unchanged8000HP.
        let mut aims = Vec::new();
        let mut callbacks = Vec::new();
        let mut launches = Vec::new();
        let mut impacts = Vec::new();
        let mut projectile_history = Vec::new();
        let mut acquisitions = Vec::new();
        let mut mana_spent = 0_i32;
        let mut root_lost = false;
        let mut mana_dto = false;
        let mut burst_dto = false;
        let mut hidden_turn = None;
        let mut reclaimed = false;
        let mut spent_no_impact_turn = None;
        area_damage::start_actor_damage_trace(&[root]);
        area_damage::start_effect_damage_trace(root.source_slot);
        for turn in 0..160 {
            let firing = turn == 0;
            aims.push(firing.then_some(aim));
            if firing { session.set_level2_player_aim_for_test(aim.0, aim.1); }
            let mana_before = session.shared_spells().player_entity().mana;
            let event_start = session.world_objects().events().len();
            session.start_creature17_trace();
            start_callback_damage_trace(root);
            session.step_outer_turn(PlayerCommand {
                flags: if firing { 0x10 } else { 0 }, ..Default::default()
            }, 0);
            let trace = session.take_creature17_trace();
            launches.extend(trace.meteor_launches.into_iter().filter(|launch|
                launch.holder == holder_handle && launch.caster == caster_handle));
            impacts.extend(trace.meteor_impacts);
            acquisitions.extend(trace.meteor_acquisitions);
            // Read-only packets from the actual launched generation expose
            // bit2, word96 and the natural terminal position on a negative.
            for launch in &launches {
                if session.source_arena().handle(launch.projectile.source_slot) == Some(launch.projectile) {
                    projectile_history.push((turn, launch.projectile,
                        session.entities()[usize::from(launch.projectile.source_slot)].clone()));
                }
            }
            mana_spent = mana_spent.saturating_add(mana_before
                .saturating_sub(session.shared_spells().player_entity().mana).max(0));
            let visits = take_callback_damage_trace();
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "turn{turn}: {:?}", session.dispatch_events());
            let views = session.campaign_entity_presentations(0).unwrap();
            if visits.iter().any(|visit| visit.actor == root && visit.before.action == 229
                && visit.after.as_ref().is_some_and(|row| row.drawing_disabled()))
            {
                assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
                assert!(!views.iter().any(|view| view.entity_index == root.source_slot));
                hidden_turn = Some(turn);
                for event in &session.world_objects().events()[event_start..] {
                    if let EconomyEvent::ManaSphereSpawned { sphere_id, source_entity_index, mana } = event
                        && *source_entity_index == root.source_slot && *mana > 0
                    {
                        mana_dto |= session.world_objects().spheres().iter().any(|sphere|
                            sphere.id == *sphere_id && sphere.active && sphere.mana >= *mana
                                && session.source_arena().handle(sphere.source_entity_index).is_some()
                                && views.iter().any(|view| view.entity_index == sphere.source_entity_index));
                    }
                }
            }
            for (&slot, &(generation, parent)) in session.source_arena().effects.death_burst_origins() {
                if parent == root.source_slot && session.source_arena().slot_generation(slot) == generation {
                    let row = &session.entities()[usize::from(slot)];
                    burst_dto |= row.active && !row.drawing_disabled() && (row.class, row.model) == (10, 1)
                        && views.iter().any(|view| view.entity_index == slot && view.source_id == row.source_id);
                }
            }
            if session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life < 0
            {
                root_lost |= !session.source_arena().rebuilt_class5_model_slots()[28].contains(&root.source_slot);
            }
            let root_visited = visits.iter().any(|visit| visit.actor == root);
            callbacks.extend(visits);
            if hidden_turn.is_some_and(|hidden| turn > hidden) {
                assert!(session.source_arena().resolve(root).is_none(), "following source boundary reclaims original28");
                reclaimed = true;
            }
            if reclaimed && mana_dto && burst_dto { break; }
            let spent_no_impact = matches!(launches.as_slice(), [launch]
                if launch.holder == holder_handle && launch.caster == caster_handle
                    && session.source_arena().resolve(launch.projectile).is_none()
                    && projectile_history.iter().any(|(_, handle, packet)|
                        *handle == launch.projectile && packet.drawing_disabled()))
                && impacts.is_empty()
                && session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life >= 0
                && u16::from_le_bytes(session.entities()[usize::from(root.source_slot)].record[102..104]
                    .try_into().unwrap()) == 0;
            if spent_no_impact {
                // Preserve a following actual actor visit for the last
                // possible mailbox consumption before this failure-only exit.
                if let Some(spent) = spent_no_impact_turn {
                    if turn > spent && root_visited {
                        panic!("the only public Meteor was naturally reclaimed without an impact: turn={turn} spent_since={spent} root={root:?} acquisitions={acquisitions:?} projectile_history={projectile_history:?} launches={launches:?} callbacks={callbacks:?}");
                    }
                } else {
                    spent_no_impact_turn = Some(turn);
                }
            } else {
                spent_no_impact_turn = None;
            }
        }
        let receipts = area_damage::take_effect_damage_trace();
        for (turn, recorded_aim) in aims.iter().enumerate() {
            if let Some((yaw, pitch)) = recorded_aim { no_cast.set_level2_player_aim_for_test(*yaw, *pitch); }
            no_cast.step_outer_turn(PlayerCommand::default(), 0);
            assert!(no_cast.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "no-cast turn{turn}: {:?}", no_cast.dispatch_events());
        }
        let fatal = callbacks.iter().any(|visit| {
            let (Some(after), Some(writer)) = (&visit.after, visit.entry_writer) else { return false; };
            let damage = i32::from_le_bytes(visit.before.record[98..102].try_into().unwrap());
            let owner = u16::from_le_bytes([visit.before.record[102], visit.before.record[103]]);
            visit.actor == root && writer.target == root && visit.before.life >= 0 && damage > 0
                && u16::from_le_bytes([visit.before.record[56], visit.before.record[57]]) == 0
                && owner == player && writer.mailbox == (damage, player)
                && after.life == visit.before.life.wrapping_sub(damage) && after.life < 0
                && after.action == 228
                && u16::from_le_bytes([after.record[40], after.record[41]]) == player
                && u16::from_le_bytes([after.record[102], after.record[103]]) == 0
                && receipts.iter().any(|receipt| receipt.target_slot == root.source_slot
                    && receipt.target_generation == root.generation && receipt.source_scoped
                    && receipt.pulse.owner == player && receipt.pulse.payload == 1600
                    && receipt.writer_sequence == Some(writer.sequence)
                    && impacts.iter().any(|impact| receipt.source_slot == Some(impact.impact.source_slot)
                        && writer.source == area_damage::PlayerMailboxSource::Effect(impact.impact)
                        && (impact.state.source_class, impact.state.model, impact.state.subspell_index) == (10, 17, 16_000)
                        && launches.iter().any(|launch| launch.holder == holder_handle && launch.caster == caster_handle
                            && launch.projectile == impact.projectile
                            && (launch.packet.class, launch.packet.model, launch.packet.action,
                                launch.packet.source_id, launch.packet.subspell_index) == (9, 3, 3, player, 16_000)
                            && u16::from_le_bytes([launch.packet.record[42], launch.packet.record[43]]) == holder)))
        });
        let credited = callbacks.iter().any(|visit| visit.actor == root && visit.before.action == 228
            && visit.kill_credit == Some(player) && visit.after.as_ref().is_some_and(|row|
                row.action == 229 && u16::from_le_bytes([row.record[40], row.record[41]]) == player));
        assert!(fatal && credited,
            "public Meteor must own original511 fatal mailbox/credit: root={root:?} fatal={fatal} credited={credited} initial={original:?} lure={lure:?} exposed_turn={exposed_turn} exposed={exposed:?} pose={origin:?} aims={aims:?} callbacks={callbacks:?} launches={launches:?} acquisitions={acquisitions:?} projectile_history={projectile_history:?} impacts={impacts:?} receipts={receipts:?}");
        assert!(launches.len() == 1 && mana_spent >= meteor.mana_cost,
            "the real public launch pays its admitted price: launches={} mana_spent={mana_spent}", launches.len());
        assert!(root_lost && mana_dto && burst_dto && hidden_turn.is_some() && reclaimed
            && session.world_objects().authored_bee_kill_census(player) > credit_before,
            "death consumers: root_loss={root_lost} manaDTO={mana_dto} burstDTO={burst_dto} hidden={hidden_turn:?} reclaimed={reclaimed}");
        assert!(no_cast.creature_identity_for_source_slot(root.source_slot)
            .is_some_and(|identity| identity.handle == root && identity.living),
            "same-elapsed error-free no-cast retains the original authored511");
        assert!(session.creature_identity_for_source_slot(survivor.source_slot)
            .is_some_and(|identity| identity.handle == survivor && identity.living)
            && session.source_arena().rebuilt_class5_model_slots()[28].contains(&survivor.source_slot),
            "the other real authored512 still blocks whole-family absence");
    }

    #[test]
    fn level6_public_meteor_retires_original_authored_creature26() {
        use crate::campaign::source_arena::CreatureRootOrigin;
        use crate::native_world::creatures::creature_26::mc2::{
            start_callback_damage_trace, take_callback_damage_trace,
        };

        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261024-b/level6");
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(6).unwrap())
            .expect("whole qualified owner Level6")
            .simulation()
            .clone();
        let player = session.state.entity_index;

        // Declared prior-campaign MeteorIII carry/XP, player resources and
        // Castle construction. Every authored creature field remains live.
        session.apply_carried_spell_families(&[9], Some(9)).unwrap();
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            session.fixture_world_objects_mut().set_castle_stage_footprint(stage, footprint);
        }
        let site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x|
            Position { x: x * 2048, y: y * 2048, z: 0 }))
            .find(|position| !session.world_objects().castle_projectile_site_blocked(
                *position, session.entities(), session.canonical_terrain(),
            )).expect("ordinary Castle site");
        let castle = session.fixture_world_objects_mut().build_castle(site, player).unwrap();
        assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, 200_000));
        session.fixture_shared_spells_mut().award_spell_experience(player, 9, 5_000);
        {
            let live = &mut session.session.state.live;
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_max_life(200_000);
            parent.set_life(200_000);
            parent.max_mana = 200_000;
            parent.record[144..148].copy_from_slice(&200_000_i32.to_le_bytes());
            parent.set_mana(200_000);
            parent.set_mana_regen(0);
            let parent = parent.clone();
            live.player_life = parent.life;
            live.shared_spells.sync_player_entity_from_authority(&parent);
            live.shared_spells.player_mana = parent.mana;
            live.shared_spells.caster.mana = parent.mana;
            live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
            if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = parent.mana; }
        }
        // Prepare the real holder/tier before admitting the encounter, so
        // UI selection does not spend a post-birth creature movement visit.
        let ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 9).unwrap() as i8;
        session.step_outer_turn(PlayerCommand {
            opcode: 31, argument_1: ui, argument_2: 2, ..Default::default()
        }, 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        let holder = session.shared_spells().local_player().enabled_spell_holders[9];
        assert_ne!(holder, 0);
        assert_eq!(session.shared_spells().pickup(holder).unwrap().level_gate, 2);
        assert!(!session.shared_spells().free_spell_usage);
        let holder_handle = session.source_arena().handle(holder).unwrap();
        let caster_handle = session.source_arena().handle(player).unwrap();
        let authored_roots = [304_u16, 305, 306, 310, 378, 379];
        for authored_record in authored_roots {
            assert!(session.mission().authored_features().iter().any(|feature|
                feature.index == authored_record && (feature.kind, feature.subtype, feature.activation_group) == (5, 26, 13)));
            assert!(!session.creature_runtime_census()
                .roots_of_kind(crate::level_definition::CreatureKind::Creature26)
                .any(|identity| identity.origin == CreatureRootOrigin::AuthoredRecord { authored_record }),
                "group13's authored root must be produced during this run");
        }
        let switch = session.source_arena().handle(63).expect("real reset proximity switch63");
        let trigger = &session.entities()[63];
        assert_eq!((trigger.class, trigger.model, trigger.action, trigger.source_id), (11, 0, 0, 13));
        assert_eq!(switch.generation, 0);
        assert!(session.mission().authored_features().iter().any(|feature|
            feature.index == 318 && (feature.kind, feature.subtype) == (11, 0)));
        let proximity = trigger.position;
        // One declared player-only approach satisfies the real proximity
        // switch. Its cadence and full group13 constructors remain scheduled.
        session.set_entity_position(player, proximity).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        let mut produced = false;
        for turn in 0..16 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })),
                "producer turn{turn}: {:?}", session.dispatch_events());
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 63, group: 13, authored_indices, .. }
                    if authored_roots.iter().all(|record| authored_indices.contains(record))))
            {
                produced = true;
                break;
            }
        }
        assert!(produced, "real switch63 must publish the complete authored model26 group13");
        let published304 = session.creature_runtime_census()
            .roots_of_kind(crate::level_definition::CreatureKind::Creature26)
            .find(|identity| identity.origin == CreatureRootOrigin::AuthoredRecord { authored_record: 304 })
            .expect("original authored304 remains part of the full published wave").handle;
        let row304 = &session.entities()[usize::from(published304.source_slot)];
        eprintln!("full group13 original304={published304:?} life={} action={} phase={} pose={:?} yaw={}",
            row304.life, row304.action, row304.phase, row304.position, row304.yaw);
        // Candidate2 retained authored304's real no-writer movement death.
        // Pin authored378 before any shot: its source tile(198,248) lies in
        // the open, flat part of the same unfiltered ordinary wave.
        let identity = session.creature_runtime_census()
            .roots_of_kind(crate::level_definition::CreatureKind::Creature26)
            .find(|identity| identity.origin == CreatureRootOrigin::AuthoredRecord { authored_record: 378 })
            .expect("predetermined newly published authored378 source generation");
        let root = identity.handle;
        let CreatureRootOrigin::AuthoredRecord { authored_record } = identity.origin else {
            panic!("the original root must come from actual authored production");
        };
        let original = session.entities()[usize::from(root.source_slot)].clone();
        assert_eq!((original.class, original.model, original.max_life, original.life),
            (5, 26, 4400, 4400));
        assert!(identity.living);
        assert!(session.mission().authored_features().iter().any(|feature|
            feature.index == authored_record && (feature.kind, feature.subtype, feature.activation_group,
                feature.tile_x, feature.tile_y) == (5, 26, 13, 198, 248)));
        assert!(session.campaign_entity_presentations(0).unwrap().iter()
            .any(|view| view.entity_index == root.source_slot));
        // One fixed, close player firing pose in that open room. Source
        // motion, holder protection and projectile guidance stay unchanged.
        let mut origin = Position {
            x: original.position.x.wrapping_add(512), ..original.position
        };
        origin.z = session.canonical_terrain().ground_height(origin).wrapping_add(768);
        session.set_entity_position(player, origin).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
        assert!(session.entities()[usize::from(root.source_slot)].life >= 0);
        assert_eq!(session.source_arena().handle(holder), Some(holder_handle));
        assert_eq!(session.shared_spells().local_player().enabled_spell_holders[9], holder);
        let settled = session.entities()[usize::from(player)].clone();
        assert!(i32::from(settled.position.z) + i32::from(settled.array_fov())
            < i32::from(session.canonical_terrain().ceiling_height(settled.position)
                .expect("actual Cave firing room has a source ceiling")));
        let target = &session.entities()[usize::from(root.source_slot)];
        let aim = crate::combat::projectile::projectile_guidance_angles(
            Position { z: settled.position.z.wrapping_add(settled.array_fov()), ..settled.position },
            Position { z: target.position.z.wrapping_add(target.array_yaw()), ..target.position },
        );
        let mut no_cast = session.clone();
        let credit_before = session.world_objects().authored_bee_kill_census(player);
        let meteor = crate::level_definition::METEOR_PROPERTIES.tiers[2];
        let attack_turns = 2 * (usize::from(meteor.cooldown) + 1) + usize::from(meteor.impact_duration);
        let mut aims = Vec::new();
        let mut callbacks = Vec::new();
        let mut launches = Vec::new();
        let mut impacts = Vec::new();
        let mut mana_spent = 0_i32;
        let mut root_lost = false;
        let mut mana_dto = false;
        let mut burst_dto = false;
        let mut hidden_turn = None;
        let mut reclaimed = false;
        area_damage::start_actor_damage_trace(&[root]);
        area_damage::start_effect_damage_trace(root.source_slot);
        for turn in 0..160 {
            let firing = turn < attack_turns
                && session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life >= 0;
            aims.push(firing.then_some(aim));
            if firing { session.set_level2_player_aim_for_test(aim.0, aim.1); }
            let mana_before = session.shared_spells().player_entity().mana;
            let event_start = session.world_objects().events().len();
            session.start_creature17_trace();
            start_callback_damage_trace(root);
            session.step_outer_turn(PlayerCommand {
                flags: if firing { 0x10 } else { 0 }, ..Default::default()
            }, 0);
            let trace = session.take_creature17_trace();
            launches.extend(trace.meteor_launches);
            impacts.extend(trace.meteor_impacts);
            mana_spent = mana_spent.saturating_add(mana_before
                .saturating_sub(session.shared_spells().player_entity().mana).max(0));
            let visits = take_callback_damage_trace();
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "turn{turn}: {:?}", session.dispatch_events());
            let views = session.campaign_entity_presentations(0).unwrap();
            if visits.iter().any(|visit| visit.actor == root && visit.before.action == 213
                && visit.after.as_ref().is_some_and(|row| row.drawing_disabled()))
            {
                assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
                assert!(!views.iter().any(|view| view.entity_index == root.source_slot));
                hidden_turn = Some(turn);
                for event in &session.world_objects().events()[event_start..] {
                    if let EconomyEvent::ManaSphereSpawned { sphere_id, source_entity_index, mana } = event
                        && *source_entity_index == root.source_slot && *mana > 0
                    {
                        mana_dto |= session.world_objects().spheres().iter().any(|sphere|
                            sphere.id == *sphere_id && sphere.active && sphere.mana >= *mana
                                && session.source_arena().handle(sphere.source_entity_index).is_some()
                                && views.iter().any(|view| view.entity_index == sphere.source_entity_index));
                    }
                }
            }
            for (&slot, &(generation, parent)) in session.source_arena().effects.death_burst_origins() {
                if parent == root.source_slot && session.source_arena().slot_generation(slot) == generation {
                    let row = &session.entities()[usize::from(slot)];
                    burst_dto |= row.active && !row.drawing_disabled() && (row.class, row.model) == (10, 1)
                        && views.iter().any(|view| view.entity_index == slot && view.source_id == row.source_id);
                }
            }
            if session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life < 0
            {
                root_lost |= !session.source_arena().rebuilt_class5_model_slots()[26].contains(&root.source_slot);
            }
            callbacks.extend(visits);
            if hidden_turn.is_some_and(|hidden| turn > hidden) {
                assert!(session.source_arena().resolve(root).is_none(), "following source boundary reclaims original26");
                reclaimed = true;
            }
            if reclaimed && mana_dto && burst_dto { break; }
        }
        let receipts = area_damage::take_effect_damage_trace();
        for (turn, recorded_aim) in aims.iter().enumerate() {
            if let Some((yaw, pitch)) = recorded_aim { no_cast.set_level2_player_aim_for_test(*yaw, *pitch); }
            no_cast.step_outer_turn(PlayerCommand::default(), 0);
            assert!(no_cast.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })), "no-cast turn{turn}: {:?}", no_cast.dispatch_events());
        }
        let fatal = callbacks.iter().any(|visit| {
            let (Some(after), Some(writer)) = (&visit.after, visit.entry_writer) else { return false; };
            let damage = i32::from_le_bytes(visit.before.record[98..102].try_into().unwrap());
            let owner = u16::from_le_bytes([visit.before.record[102], visit.before.record[103]]);
            visit.actor == root && writer.target == root && visit.before.life >= 0 && damage > 0
                && u16::from_le_bytes([visit.before.record[56], visit.before.record[57]]) == 0
                && owner == player && writer.mailbox == (damage, player)
                && after.life == visit.before.life.wrapping_sub(damage) && after.life < 0
                && after.action == 212
                && u16::from_le_bytes([after.record[40], after.record[41]]) == player
                && u16::from_le_bytes([after.record[102], after.record[103]]) == 0
                && receipts.iter().any(|receipt| receipt.target_slot == root.source_slot
                    && receipt.target_generation == root.generation && receipt.source_scoped
                    && receipt.pulse.owner == player && receipt.pulse.payload == 1600
                    && receipt.writer_sequence == Some(writer.sequence)
                    && impacts.iter().any(|impact| receipt.source_slot == Some(impact.impact.source_slot)
                        && writer.source == area_damage::PlayerMailboxSource::Effect(impact.impact)
                        && (impact.state.source_class, impact.state.model, impact.state.subspell_index) == (10, 17, 16_000)
                        && launches.iter().any(|launch| launch.holder == holder_handle && launch.caster == caster_handle
                            && launch.projectile == impact.projectile
                            && (launch.packet.class, launch.packet.model, launch.packet.subspell_index) == (9, 3, 16_000))))
        });
        let credited = callbacks.iter().any(|visit| visit.actor == root && visit.before.action == 212
            && visit.kill_credit == Some(player) && visit.after.as_ref().is_some_and(|row|
                row.action == 213 && u16::from_le_bytes([row.record[40], row.record[41]]) == player));
        assert!(fatal && credited,
            "public Meteor must own original26 fatal mailbox/credit: record={authored_record} root={root:?} fatal={fatal} credited={credited} pose={origin:?} aim={aim:?} callbacks={callbacks:?} launches={launches:?} impacts={impacts:?} receipts={receipts:?}");
        assert!(!launches.is_empty() && mana_spent >= i32::try_from(launches.len()).unwrap() * meteor.mana_cost,
            "actual public launch consumes the admitted Meteor price: launches={} mana_spent={mana_spent}", launches.len());
        assert!(root_lost && mana_dto && burst_dto && hidden_turn.is_some() && reclaimed
            && session.world_objects().authored_bee_kill_census(player) > credit_before,
            "death consumers: root_loss={root_lost} manaDTO={mana_dto} burstDTO={burst_dto} hidden={hidden_turn:?} reclaimed={reclaimed}");
        assert!(no_cast.creature_identity_for_source_slot(root.source_slot)
            .is_some_and(|identity| identity.handle == root && identity.living),
            "same-elapsed error-free no-cast retains original authored26");
    }

    #[test]
    fn fireball_auxiliary_clear_preserves_legacy_and_extended_player_contracts() {
        for (package, selection, extended) in [
            (
                level_one_descriptor_fixture_path(),
                CampaignSelection::LEVEL1,
                false,
            ),
            (
                level_three_descriptor_fixture_path(),
                CampaignSelection::LEVEL3,
                true,
            ),
        ] {
            let mut campaign = CampaignSession::open(package, selection).unwrap();
            let baseline = campaign.state_hash();
            let session = campaign.simulation_mut();
            let parent = session.entities()
                [usize::from(session.session.state.live.core.state.entity_index)]
            .clone();
            let EntitySpecialRelation::PlayerState(index) = parent.special_relation else {
                panic!("actual local player has a source A4 player relation");
            };
            {
                let live = &mut session.session.state.live;
                for player in live
                    .shared_spells
                    .players
                    .iter_mut()
                    .chain(live.core.players.iter_mut())
                    .filter(|player| player.slot == index)
                {
                    assert_eq!(player.type_str_164_auxiliary().is_some(), extended);
                    if !extended {
                        assert_eq!(player.record.len(), PLAYER_LEGACY_RECORD_BYTES);
                    }
                    assert_eq!(player.set_source_cast_auxiliary(91), extended);
                }
                live.shared_spells.local_player = live
                    .shared_spells
                    .players
                    .iter()
                    .find(|player| player.slot == index)
                    .unwrap()
                    .clone();
            }
            let before_hash = session.campaign_state_hash();
            let before_encoded =
                crate::campaign::state::encode_reset_v1(&session.session.state.live);
            let before_core = session.session.state.live.core.players.clone();
            let before_shared = session.session.state.live.shared_spells.players.clone();
            session.clear_fireball_auxiliary(&parent);
            let live = &session.session.state.live;
            for (before, after) in before_core
                .iter()
                .zip(&live.core.players)
                .chain(before_shared.iter().zip(&live.shared_spells.players))
            {
                assert_eq!(
                    after.record.len(),
                    before.record.len(),
                    "sealed record extent"
                );
                if after.slot == index && extended {
                    assert_eq!(after.type_str_164_auxiliary().unwrap().byte_0x154_340, 0);
                    let mut expected = before.record.clone();
                    expected[PLAYER_LEGACY_RECORD_BYTES + 16] = 0;
                    assert_eq!(after.record, expected, "only encoded byte0x154 changes");
                } else {
                    assert_eq!(after, before, "legacy or nonmatching player is unchanged");
                }
            }
            assert_eq!(
                live.shared_spells.local_player,
                *live
                    .shared_spells
                    .players
                    .iter()
                    .find(|player| player.slot == index)
                    .unwrap()
            );
            assert_eq!(
                session.fireball_auxiliary(&parent).2,
                0,
                "next producer reads the clear"
            );
            let after_encoded =
                crate::campaign::state::encode_reset_v1(&session.session.state.live);
            assert_eq!(before_hash != session.campaign_state_hash(), extended);
            assert_eq!(before_encoded != after_encoded, extended);
            if extended {
                // A present typed carrier must never silently drop a required
                // encoded write, even when an internal caller corrupts its row.
                let mut malformed = before_core
                    .iter()
                    .find(|player| player.slot == index)
                    .unwrap()
                    .clone();
                malformed.record = malformed.record[..PLAYER_LEGACY_RECORD_BYTES].into();
                assert!(
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        malformed.set_source_cast_auxiliary(0);
                    }))
                    .is_err()
                );
                assert_eq!(
                    malformed.type_str_164_auxiliary().unwrap().byte_0x154_340,
                    91
                );
            }
            campaign.reset();
            assert_eq!(
                campaign.state_hash(),
                baseline,
                "reset restores exact owner state"
            );
        }
    }

    #[test]
    fn level16_public_meteor_retires_original_authored_creature24() {
        use crate::campaign::source_arena::CreatureRootOrigin;
        use crate::native_world::creatures::creature_24::mc2::{
            start_callback_damage_trace, take_callback_damage_trace,
        };

        let package = std::env::var_os("MC_LEVEL16_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                    "../../private/generated/skeleton-20261106-integration/current-owner-package/level16",
                )
            },
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(16).unwrap())
            .expect("whole qualified Cave Level16")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        let switch = session.source_arena().handle(92).unwrap();
        let row = &session.entities()[92];
        assert_eq!(
            (
                row.class,
                row.model,
                row.action,
                row.source_id,
                row.level_gate
            ),
            (11, 32, 32, 23, 3)
        );
        assert_eq!(switch.generation, 0);
        assert!(session.source_arena().rebuilt_class5_model_slots()[24].is_empty());
        // Declared upstream objective progression; switch92 still schedules
        // the original complete group23 and its actual row404 constructor.
        session
            .set_selected_objective_stage_state(2)
            .unwrap();
        let mut produced = false;
        for turn in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "producer turn {turn}: {:?}",
                session.dispatch_events()
            );
            if session.dispatch_events().iter().any(|event| matches!(event,
                    Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 92, group: 23, authored_indices, .. }
                        if authored_indices.contains(&404))) {
                    produced = true;
                    break;
                }
        }
        assert!(produced, "real switch92 must construct authored row404");
        let root = session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Creature24)
            .find(|root| {
                root.origin
                    == (CreatureRootOrigin::AuthoredRecord {
                        authored_record: 404,
                    })
            })
            .map(|root| {
                assert!(root.living);
                root.handle
            })
            .expect("actual authored404 source generation");
        let original = session.entities()[usize::from(root.source_slot)].clone();
        assert_eq!(
            (
                original.class,
                original.model,
                original.max_life,
                original.subspell_index
            ),
            (5, 24, 16_000, 1_500)
        );
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|view| view.entity_index == root.source_slot)
        );

        // Prior-campaign Meteor carry, XP, player resources, a normal Castle
        // and player travel are controls. Every creature field remains live.
        session.apply_carried_spell_families(&[9], Some(9)).unwrap();
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            session
                .fixture_world_objects_mut()
                .set_castle_stage_footprint(stage, footprint);
        }
        let site = (1_u16..32)
            .flat_map(|y| {
                (1_u16..32).map(move |x| Position {
                    x: x * 2048,
                    y: y * 2048,
                    z: 0,
                })
            })
            .find(|position| {
                !session.world_objects().castle_projectile_site_blocked(
                    *position,
                    session.entities(),
                    session.canonical_terrain(),
                )
            })
            .expect("ordinary Castle site");
        let castle = session.fixture_world_objects_mut().build_castle(site, player).unwrap();
        assert!(
            session
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, 200_000)
        );
        session
            .fixture_shared_spells_mut()
            .award_spell_experience(player, 9, 5_000);
        {
            let live = &mut session.session.state.live;
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_max_life(200_000);
            parent.set_life(200_000);
            parent.max_mana = 200_000;
            parent.record[144..148].copy_from_slice(&200_000_i32.to_le_bytes());
            parent.set_mana(200_000);
            parent.set_mana_regen(0);
            let parent = parent.clone();
            live.player_life = parent.life;
            live.shared_spells
                .sync_player_entity_from_authority(&parent);
            live.shared_spells.player_mana = parent.mana;
            live.shared_spells.caster.mana = parent.mana;
            live.shared_spells
                .sync_typed_spell_parent_caches_from_player_entity();
            if let Some(fire) = live.core.context.spell_fire.as_mut() {
                fire.caster.mana = parent.mana;
            }
        }
        session
            .set_entity_position(
                player,
                Position {
                    x: original.position.x.wrapping_add(512),
                    ..original.position
                },
            )
            .unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        let ui = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 9)
            .unwrap() as i8;
        session.step_outer_turn(
            PlayerCommand {
                opcode: 31,
                argument_1: ui,
                argument_2: 2,
                ..Default::default()
            },
            0,
        );
        let holder = session.shared_spells().local_player().enabled_spell_holders[9];
        assert_ne!(holder, 0);
        assert_eq!(
            session.shared_spells().pickup(holder).unwrap().level_gate,
            2
        );
        let holder_handle = session.source_arena().handle(holder).unwrap();
        let caster_handle = session.source_arena().handle(player).unwrap();
        let mut pursuit = false;
        for turn in 0..320 {
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "approach turn {turn}: {:?}",
                session.dispatch_events()
            );
            assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
            let row = &session.entities()[usize::from(root.source_slot)];
            assert!(row.life >= 0);
            if row.action == 194 && row.source_word_96() == player {
                pursuit = true;
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert!(
            pursuit,
            "player interception must reach ordinary action194 pursuit, without presetting it"
        );
        let target = session.entities()[usize::from(root.source_slot)].clone();
        let mut origin = target.position;
        crate::move_entity(&mut origin, 512, 0, 768);
        let floor = session.canonical_terrain().ground_height(origin);
        let ceiling = session.canonical_terrain().ceiling_height(origin).unwrap();
        let parent_fov = session.entities()[usize::from(player)].array_fov();
        let projectile_fov =
            (session.session.definition.presentation.particles[76].rotation_speed / 2) as i16;
        // The former ground-level pose 2048 units south was in a closed
        // Cave corridor. Admit BOTH the player and source6AB00's additional
        // FOV-height projectile before running the ordinary settling visit.
        let minimum_z = floor.wrapping_add(session.profile().ground_clearance);
        let maximum_z = ceiling
            .wrapping_sub(session.profile().ceiling_clearance)
            .min(
                ceiling
                    .wrapping_sub(parent_fov)
                    .wrapping_sub(projectile_fov),
            );
        assert!(minimum_z < maximum_z, "nearby real Cave firing corridor");
        origin.z = floor.wrapping_add(768).clamp(minimum_z, maximum_z);
        session.set_entity_position(player, origin).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "firing-pose settlement: {:?}",
            session.dispatch_events()
        );
        assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
        assert!(session.entities()[usize::from(root.source_slot)].life >= 0);
        let settled = session.entities()[usize::from(player)].clone();
        let firing_floor = session.canonical_terrain().ground_height(settled.position);
        let firing_ceiling = session
            .canonical_terrain()
            .ceiling_height(settled.position)
            .unwrap();
        assert!(settled.position.z >= firing_floor.wrapping_add(session.profile().ground_clearance));
        assert!(settled.position.z <= firing_ceiling.wrapping_sub(session.profile().ceiling_clearance));
        assert!(
            settled.position.z.wrapping_add(settled.array_fov())
                <= firing_ceiling.wrapping_sub(projectile_fov)
        );
        let firing_pose = (
            settled.position,
            firing_floor,
            firing_ceiling,
            settled.array_fov(),
            projectile_fov,
        );
        // One sightline after actual player settlement, at source6AB00's
        // FOV height. The source owns the later hand offset and all targeting;
        // this fixed player aim never follows the moving creature.
        let target = &session.entities()[usize::from(root.source_slot)];
        let firing_aim = crate::combat::projectile::projectile_guidance_angles(
            Position {
                z: settled.position.z.wrapping_add(settled.array_fov()),
                ..settled.position
            },
            Position {
                z: target.position.z.wrapping_add(target.array_yaw()),
                ..target.position
            },
        );
        let mut no_cast = session.clone();
        let credit_before = session.world_objects().authored_bee_kill_census(player);
        let meteor = crate::level_definition::METEOR_PROPERTIES.tiers[2];
        // Source32880 decrements first: ten 1600 pulses cannot make16000
        // strictly negative. Hold the real fire input across two cooldown
        // opportunities and one impact lifetime; the 160-turn cleanup bound
        // remains unchanged. The same fixed player aim is held and replayed.
        let attack_turns = 2 * (usize::from(meteor.cooldown) + 1) + usize::from(meteor.impact_duration);
        let mut aim_inputs = Vec::new();
        let mut firing_history = Vec::new();
        let mut mana_spent = 0_i32;
        area_damage::start_actor_damage_trace(&[root]);
        area_damage::start_effect_damage_trace(root.source_slot);
        let mut callbacks = Vec::new();
        let mut launches = Vec::new();
        let mut impacts = Vec::new();
        let mut root_lost = false;
        let mut mana_dto = false;
        let mut burst_dto = false;
        let mut hidden_turn = None;
        let mut reclaimed = false;
        let mut turns = 0;
        for turn in 0..160 {
            let aim = if turn < attack_turns
                && session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life >= 0
            {
                session.set_level2_player_aim_for_test(firing_aim.0, firing_aim.1);
                Some(firing_aim)
            } else {
                None
            };
            aim_inputs.push(aim);
            let mana_before = session.shared_spells().player_entity().mana;
            let event_start = session.world_objects().events().len();
            session.start_creature17_trace();
            start_callback_damage_trace(root);
            session.step_outer_turn(
                PlayerCommand {
                    flags: if aim.is_some() { 0x10 } else { 0 },
                    ..Default::default()
                },
                0,
            );
            let trace = session.take_creature17_trace();
            for launch in &trace.meteor_launches {
                let packet = &launch.packet;
                let floor = session.canonical_terrain().ground_height(packet.position);
                let ceiling = session
                    .canonical_terrain()
                    .ceiling_height(packet.position)
                    .unwrap();
                assert!(
                    packet.position.z >= floor
                        && packet.position.z <= ceiling.wrapping_sub(packet.array_fov()),
                    "actual source hand/FOV launch must clear Cave surfaces: packet={packet:?} floor={floor} ceiling={ceiling} firing_pose={firing_pose:?}"
                );
            }
            let mana_after = session.shared_spells().player_entity().mana;
            mana_spent = mana_spent.saturating_add(mana_before.saturating_sub(mana_after).max(0));
            if aim.is_some() || !trace.meteor_launches.is_empty() {
                let parent = &session.entities()[usize::from(player)];
                firing_history.push((
                    turn,
                    aim,
                    parent.position,
                    session.canonical_terrain().ground_height(parent.position),
                    session.canonical_terrain().ceiling_height(parent.position),
                    parent.array_fov(),
                    mana_before,
                    mana_after,
                    trace.meteor_launches.len(),
                ));
            }
            launches.extend(trace.meteor_launches);
            impacts.extend(trace.meteor_impacts);
            let visits = take_callback_damage_trace();
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "Meteor turn {turn}: {:?}",
                session.dispatch_events()
            );
            let views = session.campaign_entity_presentations(0).unwrap();
            if let Some(death) = visits.iter().find(|visit| {
                visit.actor == root
                    && visit.before.action == 197
                    && visit
                        .after
                        .as_ref()
                        .is_some_and(|row| row.drawing_disabled())
            }) {
                assert_eq!(death.before.phase & 7, 0, "actual KillEntity cadence");
                assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
                assert!(
                    !views
                        .iter()
                        .any(|view| view.entity_index == root.source_slot)
                );
                hidden_turn = Some(turn);
                for event in &session.world_objects().events()[event_start..] {
                    if let EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana,
                    } = event
                        && *source_entity_index == root.source_slot
                        && *mana > 0
                    {
                        // The current balance may include source36D50 merges;
                        // retain the actual successful birth ID and live DTO.
                        mana_dto |= session.world_objects().spheres().iter().any(|sphere| {
                            sphere.id == *sphere_id
                                && sphere.active
                                && sphere.mana >= *mana
                                && session
                                    .source_arena()
                                    .handle(sphere.source_entity_index)
                                    .is_some()
                                && views
                                    .iter()
                                    .any(|view| view.entity_index == sphere.source_entity_index)
                        });
                    }
                }
            }
            for (&slot, &(generation, parent)) in session.source_arena().effects.death_burst_origins() {
                if parent == root.source_slot
                    && session.source_arena().slot_generation(slot) == generation
                {
                    let row = &session.entities()[usize::from(slot)];
                    burst_dto |= row.active
                        && !row.drawing_disabled()
                        && (row.class, row.model) == (10, 1)
                        && views
                            .iter()
                            .any(|view| view.entity_index == slot && view.source_id == row.source_id);
                }
            }
            if session.source_arena().handle(root.source_slot) == Some(root)
                && session.entities()[usize::from(root.source_slot)].life < 0
            {
                root_lost |= !session.source_arena().rebuilt_class5_model_slots()[24]
                    .contains(&root.source_slot);
            }
            callbacks.extend(visits);
            turns += 1;
            if hidden_turn.is_some_and(|hidden| turn > hidden) {
                assert!(
                    session.source_arena().resolve(root).is_none(),
                    "following source boundary reclaims original generation"
                );
                reclaimed = true;
            }
            if reclaimed && mana_dto && burst_dto {
                break;
            }
        }
        let receipts = area_damage::take_effect_damage_trace();
        for turn in 0..turns {
            if let Some((yaw, pitch)) = aim_inputs[turn] {
                no_cast.set_level2_player_aim_for_test(yaw, pitch);
            }
            no_cast.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                no_cast
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "no-cast turn {turn}: {:?}",
                no_cast.dispatch_events()
            );
        }
        let fatal = callbacks.iter().any(|visit| {
            let (Some(after), Some(writer)) = (&visit.after, visit.entry_writer) else {
                return false;
            };
            let damage = i32::from_le_bytes(visit.before.record[98..102].try_into().unwrap());
            let owner = u16::from_le_bytes([visit.before.record[102], visit.before.record[103]]);
            visit.actor == root
                && writer.target == root
                && visit.before.life >= 0
                && damage > 0
                && u16::from_le_bytes([visit.before.record[56], visit.before.record[57]]) == 0
                && owner == player
                && writer.mailbox == (damage, player)
                && after.life == visit.before.life.wrapping_sub(damage)
                && after.life < 0
                && matches!(after.action, 196 | 198)
                && u16::from_le_bytes([after.record[40], after.record[41]]) == player
                && u16::from_le_bytes([after.record[102], after.record[103]]) == 0
                && receipts.iter().any(|receipt| {
                    receipt.target_slot == root.source_slot
                        && receipt.target_generation == root.generation
                        && receipt.source_scoped
                        && receipt.pulse.owner == player
                        && receipt.pulse.payload == 1600
                        && receipt.writer_sequence == Some(writer.sequence)
                        && impacts.iter().any(|impact| {
                            receipt.source_slot == Some(impact.impact.source_slot)
                                && writer.source
                                    == area_damage::PlayerMailboxSource::Effect(impact.impact)
                                && (
                                    impact.state.source_class,
                                    impact.state.model,
                                    impact.state.subspell_index,
                                ) == (10, 17, 16_000)
                                && launches.iter().any(|launch| {
                                    launch.holder == holder_handle
                                        && launch.caster == caster_handle
                                        && launch.projectile == impact.projectile
                                        && (
                                            launch.packet.class,
                                            launch.packet.model,
                                            launch.packet.subspell_index,
                                        ) == (9, 3, 16_000)
                                })
                        })
                })
        });
        let credited = callbacks.iter().any(|visit| {
            visit.actor == root
                && visit.before.action == 196
                && visit.kill_credit == Some(player)
                && visit.after.as_ref().is_some_and(|row| {
                    row.action == 197 && u16::from_le_bytes([row.record[40], row.record[41]]) == player
                })
        });
        assert!(
            fatal && credited,
            "public Meteor must own the original fatal mailbox and actual prekill credit: fatal={fatal} credit={credited} firing_pose={firing_pose:?} firing={firing_history:?} mana_spent={mana_spent} callbacks={callbacks:?} impacts={impacts:?} launches={launches:?} receipts={receipts:?}"
        );
        assert!(
            launches.len() >= 2,
            "ordinary held input must actually launch multiple Meteors"
        );
        assert!(
            mana_spent >= i32::try_from(launches.len()).unwrap() * meteor.mana_cost,
            "aggregate mana decreases must cover admitted Meteor costs: firing={firing_history:?} launches={} mana_spent={mana_spent}",
            launches.len()
        );
        assert!(
            root_lost
                && mana_dto
                && burst_dto
                && hidden_turn.is_some()
                && reclaimed
                && session.world_objects().authored_bee_kill_census(player) > credit_before,
            "actual death consumers: root_loss={root_lost} manaDTO={mana_dto} burstDTO={burst_dto} hidden={hidden_turn:?} reclaimed={reclaimed}"
        );
        assert!(
            no_cast
                .creature_identity_for_source_slot(root.source_slot)
                .is_some_and(|identity| identity.handle == root && identity.living),
            "same-elapsed error-free no-cast control retains original authored row404"
        );
    }

    #[test]
    fn speed_trail_parent_allocation_alias_charges_and_expires_the_current_record() {
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-1pb-16-level2-full-build-v2");
        let campaign = CampaignSession::open(package, CampaignSelection::LEVEL2).unwrap();
        let mut base = campaign.simulation().clone();
        base.apply_carried_spell_families(&[3], Some(3)).unwrap();
        let owner = base.state.entity_index;
        let holder_slot = base.shared_spells().local_player().enabled_spell_holders[3];
        for tier in 0..=2 {
            for last_pulse in [false, true] {
                let mut simulation = base.clone();
                let live = &mut simulation.session.state.live;
                let cached_player = live.shared_spells.player_entity.clone();
                let experience = live.shared_spells.local_player.runtime_spell_experience[3];
                live.core.state.target_speed = -7;
                live.core.state.speed_changed_flag = 0;
                live.shared_spells.global_special_state.speed = 777;
                live.shared_spells.global_special_state.speed_changed = 0;
                let profile = crate::spell_activation::spell_tier_profile(3, tier).unwrap();
                let mut holder = live.shared_spells.pickup(holder_slot).unwrap().clone();
                holder.apply_nyphur_spell_profile(profile, tier);
                // Controlled first/last counter boundaries and passed Castle
                // prerequisite; preserve the tier's real pulse cost.
                holder.active_value = if last_pulse { 1 } else { 2 };
                holder.activation_value = 2;
                holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
                holder.record[52..54].copy_from_slice(&2_u16.to_le_bytes());
                holder.set_phase(0);
                holder.set_mana_regen(0);
                live.shared_spells.sync_pickup_from_authority(&holder);
                live.arena.entities[usize::from(holder_slot)] = holder;
                live.arena.finish_source_group();
                crate::world::terrain::cave_features::reclaim(
                    &mut live.arena,
                    &mut live.terrain,
                    owner,
                );
                let parent = &mut live.arena.entities[usize::from(owner)];
                parent.set_life(100);
                parent.set_mana(profile.max_mana.max(0) + 1_000);
                parent.set_mana_regen(-17);
                parent.record[136..138].copy_from_slice(&40_i16.to_le_bytes());
                parent.source_id = 999;
                parent.record[30..32].copy_from_slice(&999_u16.to_le_bytes());
                parent.set_position(Position {
                    x: 700,
                    y: 800,
                    z: 900,
                });
                assert!(simulation.step_speed_holder_source_slot(holder_slot));
                let live = &simulation.session.state.live;
                assert_eq!(
                    live.arena.objects.live_arena_kind(owner),
                    Some(ArenaObjectKind::SpeedTrail)
                );
                let trail = live
                    .arena
                    .objects
                    .speed_trails
                    .iter()
                    .find(|row| row.active && row.source_entity_index == owner)
                    .unwrap();
                assert_eq!(
                    (trail.position, trail.source_id, trail.life),
                    (Position::default(), owner, 32)
                );
                let current = &live.arena.entities[usize::from(owner)];
                assert_eq!(
                    current.special_relation,
                    EntitySpecialRelation::GlobalSpecialState
                );
                assert_eq!(
                    current.mana_regen,
                    if last_pulse {
                        0
                    } else {
                        profile.max_mana.wrapping_neg()
                    }
                );
                assert_eq!(current.actual_speed, if last_pulse { 0 } else { 16 });
                assert_eq!(
                    live.shared_spells.global_special_state.speed,
                    if last_pulse { 0 } else { 777 }
                );
                assert_eq!(live.shared_spells.player_entity, cached_player);
                assert_eq!(
                    live.shared_spells.local_player.runtime_spell_experience[3], experience,
                    "source6D8B0 cannot award a reclaimed class-zero parent"
                );
                assert_eq!(
                    live.shared_spells.pickup(holder_slot).unwrap().active_value,
                    if last_pulse { 0 } else { 1 }
                );
            }
        }
    }

    #[test]
    fn speed_holder_reads_retained_player_and_reused_shared_a4_and_clamps_queued_tier() {
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-1pb-16-level2-full-build-v2");
        let campaign = CampaignSession::open(package, CampaignSelection::LEVEL2).unwrap();
        let mut base = campaign.simulation().clone();
        base.apply_carried_spell_families(&[3], Some(3)).unwrap();
        base.apply_speed_multipliers([65_538, 3, 4]);
        let owner = base.state.entity_index;
        let holder_slot = base.shared_spells().local_player().enabled_spell_holders[3];
        for reused in [false, true] {
            let mut simulation = base.clone();
            let live = &mut simulation.session.state.live;
            let old_pose = live.core.state.position;
            let old_cache = live.shared_spells.player_entity.clone();
            live.core.state.target_speed = -91;
            live.core.state.speed_changed_flag = 0;
            if reused {
                live.arena.finish_source_group();
                crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, owner);
                let allocated = crate::native_world::alliance_spell::construct_impact(&mut live.arena, &mut live.terrain)
                    .expect("ordinary NewEvent replaces the reclaimed player address");
                assert_eq!(allocated, owner);
                live.shared_spells.global_special_state.speed = -7;
                live.shared_spells.global_special_state.speed_changed = 0;
            } else {
                live.arena.entities[usize::from(owner)].reclaim_source_row();
            }
            // Controlled positive source record and free-use profile isolate
            // the A4 pointer/low-word arithmetic from earned resources.
            let parent = &mut live.arena.entities[usize::from(owner)];
            parent.set_life(100);
            parent.set_mana(0);
            parent.record[136..138].copy_from_slice(&40_i16.to_le_bytes());
            let mut holder = live.shared_spells.pickup(holder_slot).unwrap().clone();
            holder.active_value = 2;
            holder.activation_value = 2;
            holder.record[50..52].copy_from_slice(&2_i16.to_le_bytes());
            holder.record[52..54].copy_from_slice(&2_u16.to_le_bytes());
            holder.max_mana = 0;
            holder.record[144..148].fill(0);
            holder.set_mana_regen(0);
            holder.set_source_word_2c(129);
            live.shared_spells.sync_pickup_from_authority(&holder);
            live.arena.entities[usize::from(holder_slot)] = holder;
            assert!(simulation.step_speed_holder_source_slot(holder_slot));
            let live = &simulation.session.state.live;
            assert_eq!(live.arena.entities[usize::from(owner)].actual_speed, -120,
                "i32 table multiplier uses source low-word arithmetic");
            assert_eq!(live.shared_spells.pickup(holder_slot).unwrap().active_value, 1);
            assert_eq!(live.core.state.position, old_pose);
            assert_eq!(live.shared_spells.player_entity, old_cache,
                "a retained/replaced address cannot republish the old player cache");
            if reused {
                assert_eq!(live.shared_spells.global_special_state.speed, -120);
                assert_eq!(live.core.state.target_speed, -91);
            } else {
                assert_eq!(live.core.state.target_speed, -120);
            }
            assert!(simulation.step_speed_holder_source_slot(holder_slot));
            let holder = simulation.shared_spells().pickup(holder_slot).unwrap();
            assert_eq!((holder.active_value, holder.level_gate, holder.source_word_2c()), (0, 2, 0));
            assert_eq!(simulation.entities()[usize::from(owner)].actual_speed, -40);
        }
    }

    #[test]
    fn day_morph_bee_constructor_uses_current_new_event_slot_rng_and_phase() {
        let mut campaign = CampaignSession::open(
            level_three_descriptor_fixture_path(),
            CampaignSelection::LEVEL3,
        )
        .unwrap();
        let session = campaign.simulation_mut();
        session.apply_carried_spell_families(&[4], Some(4)).unwrap();
        let holder = session.shared_spells().local_player().enabled_spell_holders[4];
        let parent = session.state.entity_index;
        let position = session.state.position;
        let live = &mut session.session.state.live;
        let slot = *live
            .arena
            .slots.free_slots
            .last()
            .expect("actual constructor has a free address");
        let global_rng = live.arena.global_rng;
        let phase = live.arena.bee_model2_constructor_phase;
        let seed = slot.wrapping_add(global_rng as u16);
        let rng = seed.wrapping_mul(9_377).wrapping_add(9_439);
        let body = creatures::bee::mc2::allocate_morph(
            &mut live.arena,
            &mut live.terrain,
            holder,
            parent,
            parent,
            position,
        )
        .unwrap();
        assert_eq!(body.source_entity_index, slot);
        assert_eq!(body.entity_rng, rng);
        assert_eq!((body.source_byte_3e, body.phase), (phase, 0));
        assert_eq!(
            live.arena.bee_model2_constructor_phase,
            phase.wrapping_add(1)
        );
        assert_eq!(live.arena.global_rng, global_rng);
        let angle = (rng & 0x07ff) as i16 - 1;
        assert_eq!(
            (body.position, body.yaw, body.pitch, body.roll),
            (position, angle, angle, angle)
        );
        assert_eq!(
            (
                body.source_class,
                body.model,
                body.action,
                body.stage_var2,
                body.parent_entity_index,
                body.control_flags
            ),
            (5, 2, 23, 12, parent, 13)
        );
        assert_eq!(
            body.origin,
            BeeCreatureOrigin::MorphSpell {
                holder_slot: holder
            }
        );
    }

    #[test]
    fn tiered_possession_sphere_contact_creates_both_children_and_hides_on_exhaustion()
    {
        for tier in [1, 2] {
            let mut session = level_two_nyphur_possession_session();
            let owner = LEVEL2_NYPHUR_ENTITY_INDEX;
            let position = Position {
                x: 50_000,
                y: 50_000,
                z: 3_000,
            };
            let live = &mut session.session.state.live;
            let target = live
                .arena
                .spawn_mana_sphere_from_death(998, position, 0, 0x4321, 500, 0, &live.terrain)
                .unwrap() as u16;
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                target,
                position,
                true,
                false,
            )
            .unwrap();
            let slot = live
                .arena
                .spawn_possession_projectile_with_source_payload(
                    Position {
                        y: position.y + 384,
                        ..position
                    },
                    owner,
                    LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX,
                    0,
                    0,
                    0,
                    position,
                    tier,
                    14,
                    50,
                    crate::level_definition::POSSESSION_PROPERTIES,
                )
                .unwrap();
            live.arena
                .possession_projectiles
                .iter_mut()
                .find(|row| row.source_entity_index == slot)
                .unwrap()
                .acquisition_attempted = true;
            let mut failure = live.arena.clone();
            failure.objects.exhaust_new_event_capacity_for_test();
            failure.finish_source_group();
            let mut failure_terrain = live.terrain.clone();
            let failed =
                failure.step_possession_projectile_source(&mut failure_terrain, &[], &[], slot);
            assert!(
                !failed.live && failed.accuracy.is_none() && failed.secondary_accuracy.is_none()
            );
            assert!(failure.possession_effects().is_empty());
            assert!(failure.mana_attraction_fields().is_empty());

            let mut partial = live.arena.clone();
            let free = partial
                .objects
                .exhaust_new_event_capacity_for_test()
                .unwrap();
            assert!(partial.objects.restore_new_event_slot_for_test(free));
            partial.finish_source_group();
            let mut partial_terrain = live.terrain.clone();
            let one =
                partial.step_possession_projectile_source(&mut partial_terrain, &[], &[], slot);
            assert!(!one.live);
            assert_eq!(one.accuracy, Some((owner, false)));
            assert_eq!((one.secondary_accuracy, one.direct_hit_owner), (None, None));
            assert_eq!(partial.possession_effects().len(), 1);
            assert!(partial.mana_attraction_fields().is_empty());

            let step =
                live.arena
                    .step_possession_projectile_source(&mut live.terrain, &[], &[], slot);
            assert!(!step.live);
            assert_eq!(step.accuracy, Some((owner, false)));
            assert_eq!(step.secondary_accuracy, Some((owner, false)));
            let flash = live.arena.possession_effects().last().unwrap();
            assert_eq!(
                (flash.source_model, flash.projectile_entity_index),
                (if tier == 1 { 12 } else { 70 }, slot)
            );
            assert!(
                live.arena
                    .spheres()
                    .iter()
                    .any(|row| row.source_entity_index == target)
            );
            let field = *live.arena.mana_attraction_fields().last().unwrap();
            assert_eq!(
                (field.action, field.life, field.radius_squared),
                (59, 128, 12_845_056)
            );
            assert_eq!(live.arena.source_owner(field.source_entity_index), owner);
            let sphere_position = Position {
                x: field.position.x.wrapping_add(800),
                ..field.position
            };
            let sphere = live
                .arena
                .spawn_mana_sphere_from_death(
                    999,
                    sphere_position,
                    0,
                    0x1234,
                    500,
                    0,
                    &live.terrain,
                )
                .unwrap() as u16;
            assert!(
                live.arena
                    .step_mana_attraction_slot(field.source_entity_index)
            );
            let source = live
                .arena
                .spheres()
                .iter()
                .find(|row| row.source_entity_index == sphere)
                .unwrap();
            assert_eq!(
                source.attraction_source_entity_index,
                field.source_entity_index
            );
            assert_eq!(source.attraction_step, 42);
            assert!(live.arena.objects.step_mana_sphere_slot(
                sphere,
                &live.terrain,
                &mut live.arena.entities,
                |_| 0
            ));
            assert!(
                live.arena
                    .spheres()
                    .iter()
                    .find(|row| row.source_entity_index == sphere)
                    .unwrap()
                    .position
                    .x
                    < sphere_position.x
            );
        }
    }

    #[test]
    fn scheduled_possession_flyer_claims_real_death_marker_and_transfers_sphere() {
        let mut session = level_two_nyphur_possession_session();
        session.select_campaign_entry_stage();
        let owner = session.state.entity_index;
        let holder = session.shared_spells().local_player.enabled_spell_holders[1];
        let (marker_slot, sphere_slot, flyer_slot) = {
            let particles = session.session.definition.presentation.particles.clone();
            let live = &mut session.session.state.live;
            let mut position = Position {
                x: 50_000,
                y: 50_000,
                z: 0,
            };
            position.z = live.terrain.ground_height(position);
            let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
                &mut live.arena, &mut live.terrain, owner, position,
            ).unwrap().unwrap();
            area_damage::publish_player_death_marker(
                &mut live.arena,
                marker.source_entity_index,
                &particles,
            )
            .unwrap();
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                marker.source_entity_index,
                position,
                true,
                false,
            )
            .unwrap();
            let sphere_position = Position {
                x: position.x.wrapping_add(4_000),
                ..position
            };
            let sphere = live
                .arena
                .spawn_mana_sphere_from_death(
                    998,
                    sphere_position,
                    0,
                    0x4321,
                    500,
                    marker.source_entity_index,
                    &live.terrain,
                )
                .unwrap() as u16;
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                sphere,
                sphere_position,
                true,
                false,
            )
            .unwrap();
            let slot = live
                .arena
                .allocate_source_slot_with_terrain(&mut live.terrain)
                .unwrap();
            live.arena
                .objects
                .initialize_possession_projectile_with_source_payload(
                    slot,
                    position,
                    owner,
                    holder,
                    0,
                    0,
                    -384,
                    position,
                    0,
                    10,
                    33,
                    crate::level_definition::POSSESSION_PROPERTIES,
                )
                .unwrap();
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                position,
                true,
                false,
            )
            .unwrap();
            (marker.source_entity_index, sphere, slot)
        };
        // Create two real persistent spell carriers through NewEvent and the
        // shared constructor. They remain distant from the flyer/player; the
        // divergent word94 values below exercise current-owner selection.
        let pickup_position = Position { x: 10_000, y: 10_000, z: 0 };
        let matching = session
            .allocate_spell_replacement(1, owner, pickup_position)
            .expect("first persistent Possession replacement");
        let nonmatching = session
            .allocate_spell_replacement(1, owner, pickup_position)
            .expect("second persistent Possession replacement");
        let other = if marker_slot != 997 && owner != 997 { 997 } else { 996 };
        {
            let spells = &mut session.session.state.live.shared_spells;
            spells.pickup_mut(matching.source_entity_index).unwrap()
                .set_source_player_entity_index(marker_slot);
            spells.pickup_mut(nonmatching.source_entity_index).unwrap()
                .set_source_player_entity_index(other);
        }
        let mut saw_flash = false;
        let mut hidden = false;
        for pass in 0..16 {
            // Deliberately stale raw mirrors must not determine whether a
            // current shared spell belongs to the marker being claimed.
            let live = &mut session.session.state.live;
            live.arena.entities[usize::from(matching.source_entity_index)]
                .set_source_player_entity_index(other);
            live.arena.entities[usize::from(nonmatching.source_entity_index)]
                .set_source_player_entity_index(marker_slot);
            session.step_level2_source_pass(pass);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            saw_flash |= session
                .world_objects()
                .possession_effects()
                .iter()
                .any(|row| row.projectile_entity_index == flyer_slot && row.source_model == 12);
            hidden = session.world_objects().player_death_markers().iter().any(|row| {
                row.source_entity_index == marker_slot && row.control_flags & 0x400 != 0
            });
            if hidden {
                break;
            }
        }
        assert!(
            saw_flash && hidden,
            "the scheduled flyer, effect and marker callback all ran"
        );
        let sphere = session
            .world_objects()
            .spheres()
            .iter()
            .find(|row| row.source_entity_index == sphere_slot)
            .unwrap();
        assert_eq!(
            sphere.player_entity_index, owner,
            "marker transfers the current sphere word94"
        );
        assert_eq!(
            session.session.state.live.arena.entities[usize::from(sphere_slot)]
                .source_player_entity_index(),
            owner
        );
        let live = &session.session.state.live;
        for (slot, expected) in [
            (matching.source_entity_index, owner),
            (nonmatching.source_entity_index, other),
        ] {
            let spell = live.shared_spells.pickup(slot).expect("current replacement remains live");
            assert!(spell.active && spell.class == 15 && spell.model == 1);
            assert_eq!(spell.source_player_entity_index(), expected);
            assert_eq!(live.arena.entities[usize::from(slot)].source_player_entity_index(), expected);
        }
        session.step_level2_source_pass(17);
        assert!(
            !session
                .world_objects()
                .player_death_markers()
                .iter()
                .any(|row| row.active && row.source_entity_index == marker_slot),
            "hidden marker reclaims at the following boundary"
        );
    }

    #[test]
    fn marker_transfer_synchronizes_imported_spell_word94() {
        let mut session = level_two_nyphur_possession_session();
        let slot = session.shared_spells().local_player.enabled_spell_holders[1];
        let other = session.shared_spells().local_player.enabled_spell_holders[0];
        let live = &mut session.session.state.live;
        assert_ne!(slot, 0);
        assert_ne!(other, 0);
        assert_ne!(slot, other);
        assert!(live.arena.live_arena_kind(slot).is_none());
        let raw = &mut live.arena.entities[usize::from(slot)];
        assert!(raw.active && raw.class == 15 && raw.model == 1);
        raw.set_source_player_entity_index(999);
        let spell = live.shared_spells.pickup_mut(slot).unwrap();
        assert!(spell.active && spell.class == 15 && spell.model == 1);
        spell.set_source_player_entity_index(999);
        assert!(live.arena.live_arena_kind(other).is_none());
        let raw = &mut live.arena.entities[usize::from(other)];
        assert!(raw.active && raw.class == 15 && raw.model == 0);
        raw.set_source_player_entity_index(123);
        let spell = live.shared_spells.pickup_mut(other).unwrap();
        assert!(spell.active && spell.class == 15 && spell.model == 0);
        spell.set_source_player_entity_index(999);

        source_target::transfer_possession_player_relations(
            &mut live.arena,
            &mut live.ordinary.houses,
            &mut live.ordinary.villagers,
            &mut live.shared_spells,
            999,
            998,
        ).unwrap();
        assert_eq!(live.arena.entities[usize::from(slot)].source_player_entity_index(), 998);
        assert_eq!(live.shared_spells.pickup(slot).unwrap().source_player_entity_index(), 998);
        assert_eq!(live.arena.entities[usize::from(other)].source_player_entity_index(), 123);
        assert_eq!(live.shared_spells.pickup(other).unwrap().source_player_entity_index(), 123);

        // A different-model stale shared record at the same numeric address
        // is not the imported raw spell's current carrier.
        let stale = live.shared_spells.pickup_mut(other).unwrap();
        stale.model = 21;
        stale.set_source_player_entity_index(999);
        source_target::transfer_possession_player_relations(
            &mut live.arena,
            &mut live.ordinary.houses,
            &mut live.ordinary.villagers,
            &mut live.shared_spells,
            999,
            998,
        ).unwrap();
        assert_eq!(live.arena.entities[usize::from(other)].source_player_entity_index(), 123);
        assert_eq!(live.shared_spells.pickup(other).unwrap().source_player_entity_index(), 999);
    }

    #[test]
    fn scheduled_possession_flyer_reaches_model22_owner_consumer() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level2");
        let mut campaign = CampaignSession::open(package, CampaignSelection::LEVEL2).unwrap();
        let session = campaign.simulation_mut();
        let owner = session.state.entity_index;
        let holder = session.shared_spells().local_player.enabled_spell_holders[1];
        let (target, flyer) = {
            let particles = session.session.definition.presentation.particles.clone();
            let live = &mut session.session.state.live;
            let position = Position {
                x: 0x4000,
                y: 0x4000,
                z: 0,
            };
            let class3 = live
                .arena
                .entities
                .iter()
                .filter(|row| row.active && row.class == 3)
                .map(|row| row.index)
                .collect::<Vec<_>>();
            let families = std::array::from_fn(|_| Vec::new());
            let mut context = creatures::creature_22::mc2::Context {
                arena: &mut live.arena,
                runtime: &mut live.core.runtime,
                terrain: &mut live.terrain,
                particles: &particles,
                players: &live.core.players,
                families: &families,
                class3: &class3,
                outcome: creatures::creature_22::mc2::Outcome::default(),
                error: None,
            };
            let target = creatures::creature_22::mc2::allocate_authored(
                &mut context,
                position,
                2_000,
                5,
                None,
                218,
            )
            .unwrap()
            .unwrap();
            context.finish().unwrap();
            let position = live.arena.entities[usize::from(target)].position;
            let slot = live
                .arena
                .allocate_source_slot_with_terrain(&mut live.terrain)
                .unwrap();
            live.arena
                .objects
                .initialize_possession_projectile_with_source_payload(
                    slot,
                    position,
                    owner,
                    holder,
                    0,
                    0,
                    -384,
                    position,
                    0,
                    10,
                    33,
                    crate::level_definition::POSSESSION_PROPERTIES,
                )
                .unwrap();
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                position,
                true,
                false,
            )
            .unwrap();
            (target, slot)
        };
        let mut saw_flash = false;
        let mut claimed = false;
        for pass in 0..24 {
            session.step_level2_source_pass(pass);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            saw_flash |= session
                .world_objects()
                .possession_effects()
                .iter()
                .any(|row| row.projectile_entity_index == flyer && row.source_model == 12);
            let row = &session.session.state.live.arena.entities[usize::from(target)];
            claimed |= row.source_player_entity_index() == owner && matches!(row.action, 177 | 178);
            if saw_flash && claimed {
                break;
            }
        }
        assert!(
            saw_flash && claimed,
            "the ordinary flyer/effect reaches model22's ownership callback"
        );
    }

    #[test]
    fn level_four_public_army_cast_schedules_rings_and_real_summoned_creatures() {
        use crate::campaign::source_arena::CreatureRootOrigin;

        for (tier, model, expected_count, level, package_name, check_expiry) in [
            (
                0_u8,
                19_u8,
                8_usize,
                6,
                "mc-bhq6-ordinary-20261025-zclu5fjj/level6",
                false,
            ),
            (
                0,
                2,
                8,
                2,
                "mc-bhq8-level2-collision-v2-day",
                true,
            ),
            (
                0,
                19,
                8,
                4,
                "mc-bhq8-level4-collision-v2-cave",
                true,
            ),
            (1, 25, 4, 4, "mc-bhq8-level4-collision-v2-cave", true),
            (2, 16, 2, 4, "mc-bhq8-level4-collision-v2-cave", true),
            (1, 25, 4, 7, "settlement-20261105-integration/owner-collision-closure-v4/level7", false),
            (0, 19, 8, 1, "settlement-20261105-integration/owner-closed-v6/level1", false),
            (0, 19, 8, 7, "settlement-20261105-integration/owner-collision-closure-v4/level7", false),
            (2, 16, 2, 7, "settlement-20261105-integration/owner-collision-closure-v4/level7", false),
        ] {
            let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated")
                .join(package_name);
            let mut campaign =
                CampaignSession::open(&package, CampaignSelection::ordinary(level).unwrap())
                    .unwrap();
            eprintln!("Army case: level {level}, tier {tier}, model {model}, package {package_name}");
            if level == 6 {
                // This ordinary package starts with its real Army pickup;
                // use the source overlap and acquisition cadence to obtain it.
                let session = campaign.simulation_mut();
                let player = session.state.entity_index;
                assert_eq!(
                    session.shared_spells().local_player.enabled_spell_holders[19],
                    0
                );
                let pickup = &session.entities()[7];
                assert!(pickup.active);
                assert_eq!((pickup.class, pickup.model, pickup.action), (15, 19, 58));
                let position = pickup.position;
                session.set_entity_position(player, position).unwrap();
                let mut acquired = None;
                for _ in 0..8 {
                    campaign.step(PlayerCommand::default(), 0);
                    if let Some(outcome) = campaign
                        .simulation()
                        .dispatch_events()
                        .iter()
                        .find_map(|event| match event {
                            Mc2DispatchEvent::SpellAcquisition {
                                source_slot: 7,
                                family: 19,
                                result: Some(outcome),
                                ..
                            } => Some(*outcome),
                            _ => None,
                        })
                    {
                        acquired = Some(outcome);
                        break;
                    }
                }
                let acquired = acquired
                    .expect("ordinary Level 6 Army pickup is acquired by its source callback");
                assert_eq!(
                    (
                        acquired.source_slot,
                        acquired.family,
                        acquired.holder_action,
                        acquired.parent_entity_index,
                    ),
                    (7, 19, 57, player)
                );
            }
            let session = campaign.simulation_mut();
            let player = session.state.entity_index;
            if level != 6 {
                let mut carried = session
                    .shared_spells()
                    .local_player
                    .enabled_spell_holders
                    .iter()
                    .enumerate()
                    .filter_map(|(family, slot)| (*slot != 0).then_some(family as u8))
                    .collect::<BTreeSet<_>>();
                carried.insert(19);
                session
                    .apply_carried_spell_families(
                        &carried.into_iter().collect::<Vec<_>>(),
                        Some(19),
                    )
                    .unwrap();
                session
                    .apply_carried_spell_progression(&[CarriedSpellProgress {
                        family: 19,
                        persistent_experience: SPELL_TIER_THRESHOLDS[19][usize::from(tier)],
                        runtime_experience: 0,
                        unlocked_tier: tier as i8,
                        selected_tier: tier as i8,
                    }])
                    .unwrap();
            }
            let holder = session.shared_spells().local_player.enabled_spell_holders[19];
            assert_ne!(
                holder, 0,
                "ordinary acquisition or SetSpell carry installs Army"
            );
            assert_eq!(session.shared_spells().pickup(holder).unwrap().level_gate, tier as i8);
            let army_tier =
                crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES.tiers[usize::from(tier)];
            let player_handle = session.session.state.live.arena.handle(player).unwrap();
            let position = if level == 6 { available_castle_upgrade_site(session, player, 5) } else { session.state.position };
            let castle = session
                .fixture_world_objects_mut()
                .build_castle(position, player)
                .unwrap();
            if level == 6 {
                // This is a controlled prerequisite for the downstream Army
                // exercise, not earned Level 6 mana or a public Castle
                // upgrade. Enter the real construction callback at stage 5
                // so the stage-6 Castle can actually contain the required
                // 150,000 mana without inflating a stage-1 capacity.
                let mut economy = session.fixture_world_objects_mut();
                for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
                    economy.set_castle_stage_footprint(stage, footprint);
                }
                let root = economy.castle_at_mut(castle).unwrap();
                root.level = 5;
                root.action = 5;
                root.build_state = 0; // sub_5FA70 upgrade entry
                assert!(economy.step_castle_action(castle));
                let root = economy.castle_at(castle).unwrap();
                assert_eq!((root.level, root.mana_capacity), (6, 317_400));
            }
            assert!(
                session
                    .fixture_world_objects_mut()
                    .set_castle_mana_prerequisite_for_test(castle, army_tier.castle_mana_required)
            );
            // The Level 6 holder precedes the player in source-slot order.
            // Leave room for ordinary upkeep before its first visit; merely
            // setting the exact price leaves 9,986 at activation. Both this
            // balance and the Castle prerequisite are deliberately staged.
            let staged_player_mana = army_tier.mana_cost + if level == 6 { 1_000 } else { 0 };
            {
                // Supply resources, without staging an active holder, flyer or ring.
                let live = &mut session.session.state.live;
                live.arena.refresh_owner_mana_rows();
                for row in &mut live.shared_spells.player_entities {
                    if row.index == player {
                        row.set_mana(staged_player_mana);
                        row.set_mana_regen(0);
                    }
                }
                live.shared_spells
                    .player_entity
                    .set_mana(staged_player_mana);
                live.shared_spells.player_entity.set_mana_regen(0);
                live.shared_spells.caster.mana = staged_player_mana;
                live.shared_spells.player_mana = staged_player_mana;
                live.arena.entities[usize::from(player)].set_mana(staged_player_mana);
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = staged_player_mana;
                }
            }
            // The same acquired/carried holder must reject either missing
            // source prerequisite at its actual scheduled callback.
            for low_castle in [false, true] {
                let mut denied = campaign.clone();
                if low_castle {
                    assert!(denied.simulation_mut().fixture_world_objects_mut()
                        .set_castle_mana_prerequisite_for_test(castle, army_tier.castle_mana_required - 1));
                } else {
                    let live = &mut denied.simulation_mut().session.state.live;
                    let mana = army_tier.mana_cost - 1;
                    for row in &mut live.shared_spells.player_entities {
                        if row.index == player { row.set_mana(mana); row.set_mana_regen(0); }
                    }
                    live.shared_spells.player_entity.set_mana(mana);
                    live.shared_spells.player_entity.set_mana_regen(0);
                    live.shared_spells.caster.mana = mana;
                    live.shared_spells.player_mana = mana;
                    live.arena.entities[usize::from(player)].set_mana(mana);
                    if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = mana; }
                }
                for turn in 0..3 {
                    denied.step(if turn == 0 { PlayerCommand {
                        opcode: 6, argument_1: 19, flags: 0x40, ..PlayerCommand::default()
                    }} else { PlayerCommand::default() }, 0);
                    let current = denied.simulation();
                    assert!(!current.dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                        "Army admission control dispatch: {:?}", current.dispatch_events());
                    assert!(!current.session.state.live.arena.entities.iter().any(|row| {
                        row.active && (row.class, row.model, row.action) == (9, 24, 25)
                            && u16::from_le_bytes([row.record[42], row.record[43]]) == holder
                    }), "the insufficient {} cannot launch an Army flyer", if low_castle { "Castle" } else { "caster" });
                }
                assert_eq!(denied.simulation().shared_spells().pickup(holder).unwrap().active_value, 0,
                    "an unadmitted Army pulse clears the holder cooldown");
            }
            if level == 2 {
                // Isolate actual contact evidence from the lifetime case:
                // move the real player near the real owner-data rival, not a
                // fabricated target, and use the ordinary public Army cast.
                let mut attack = campaign.clone();
                let rival = &attack.simulation().entities()[112];
                assert!(rival.active && (rival.class, rival.model) == (3, 1));
                assert!(rival.life > 0);
                let rival_life = rival.life;
                let position = Position {
                    x: rival.position.x.wrapping_add(1024),
                    y: rival.position.y,
                    z: rival.position.z.saturating_add(512),
                };
                let owner_id = attack.simulation().entities()[usize::from(player)].source_id;
                assert_ne!(rival.source_id, owner_id);
                attack
                    .simulation_mut()
                    .set_entity_position(player, position)
                    .unwrap();
                let mut targeted = false;
                let mut damaged = false;
                for turn in 0..360 {
                    attack.step(
                        if turn == 0 {
                            PlayerCommand {
                                opcode: 6,
                                argument_1: 19,
                                flags: 0x40,
                                ..PlayerCommand::default()
                            }
                        } else {
                            PlayerCommand::default()
                        },
                        0,
                    );
                    let current = attack.simulation();
                    assert!(
                        !current
                            .dispatch_events()
                            .iter()
                            .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                        "Army versus real Nyphur turn {turn}: {:?}",
                        current.dispatch_events()
                    );
                    let arena = &current.session.state.live.arena;
                    targeted |= arena.objects.bee_creatures().iter().any(|bee| {
                        bee.active
                            && bee.parent_entity_index == player
                            && bee.target_entity_index == Some(112)
                            && arena.handle(bee.source_entity_index).is_some_and(|handle| {
                                arena.creature_parent_binding(handle) == Some(player_handle)
                            })
                    });
                    let rival = &arena.entities[112];
                    damaged |= targeted && rival.life < rival_life && rival.word_26() == owner_id;
                    if damaged {
                        break;
                    }
                }
                assert!(
                    targeted,
                    "a real summoned Bee selects the owner-data rival"
                );
                assert!(
                    damaged,
                    "Bee contact reaches the rival's real attributed damage consumer"
                );
            }
            if level == 7 && model == 19 {
                // Use the same ordinary cast against a real owner-data rival,
                // keeping contact evidence separate from the expiry case.
                let mut attack = campaign.clone();
                let rival = attack.simulation().entities().iter().find(|row| {
                    row.active && row.class == 3 && row.model == 1 && row.life > 0
                        && row.source_id != attack.simulation().entities()[usize::from(player)].source_id
                }).expect("Night owner data contains a living opposing rival");
                let rival_slot = rival.index;
                let rival_life = rival.life;
                let position = Position { x: rival.position.x.wrapping_add(1024),
                    y: rival.position.y, z: rival.position.z.saturating_add(512) };
                let owner_id = attack.simulation().entities()[usize::from(player)].source_id;
                attack.simulation_mut().set_entity_position(player, position).unwrap();
                assert!(attack.simulation().firefly_attack_target(rival_slot).unwrap().is_some());
                let mut hidden = attack.clone();
                hidden.simulation_mut().session.state.live.arena.entities[usize::from(rival_slot)].disable_drawing();
                assert!(hidden.simulation().firefly_attack_target(rival_slot).unwrap().is_none(),
                    "the same current rival is rejected when hidden");
                let mut targeted = false;
                let mut damaged = false;
                for turn in 0..480 {
                    attack.step(if turn == 0 { PlayerCommand { opcode: 6, argument_1: 19,
                        flags: 0x40, ..PlayerCommand::default() } } else { PlayerCommand::default() }, 0);
                    let current = attack.simulation();
                    assert!(!current.dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                        "Firefly versus real rival turn {turn}: {:?}", current.dispatch_events());
                    let arena = &current.session.state.live.arena;
                    targeted |= arena.objects.authored_class5().iter().any(|row| {
                        row.active && row.model == 19 && row.word_0x96_150 == rival_slot
                            && arena.objects.authored_fireflies().iter().any(|state| {
                                state.source_entity_index == row.source_entity_index && state.parent_entity_index == player
                            })
                    });
                    let rival = &arena.entities[usize::from(rival_slot)];
                    damaged |= targeted && rival.life < rival_life && rival.word_26() == owner_id;
                    if damaged { break; }
                }
                assert!(targeted, "a real Army Firefly selects the owner-data rival");
                assert!(damaged, "Firefly contact or projectile reaches the rival's attributed damage consumer");
            }
            if level == 7 && matches!(model, 16 | 25) {
                // Night7 supplies actual opposing rivals for both ranged
                // Army products. Preserve the existing Cave4 Wyvern lifetime
                // case; it has no opposing class3 actor to acquire naturally.
                // Resources/progression were staged above. Only the real
                // player's position is controlled here, with ordinary cast,
                // creature actions, projectiles and damage left to scheduling.
                let mut attack = campaign.clone();
                let owner_id = attack.simulation().entities()[usize::from(player)].source_id;
                let rival = attack.simulation().entities().iter().find(|row| {
                    row.active && row.class == 3 && row.model == 1 && row.life > 0
                        && row.source_id != owner_id
                }).expect("Night7 contains a living opposing rival");
                let rival_slot = rival.index;
                let rival_life = rival.life;
                let rival_handle = attack.simulation().source_arena().handle(rival_slot).unwrap();
                let nearby = Position { x: rival.position.x.wrapping_add(1024),
                    y: rival.position.y, z: rival.position.z.saturating_add(512) };
                attack.simulation_mut().set_entity_position(player, nearby).unwrap();
                let (kind, origin, attack_action) = if model == 25 {
                    (CreatureKind::Cymmerian, FireballProjectileOrigin::Cymmerian, 202)
                } else {
                    (CreatureKind::Wyvern, FireballProjectileOrigin::Wyvern, 130)
                };
                assert!(!attack.simulation().world_objects().fireball_projectiles().iter().any(|shot|
                    shot.active && shot.origin == origin && shot.owner_entity_index == owner_id),
                    "the encounter starts without a competing same-owner product projectile");
                let mut combat_roots = BTreeMap::new();
                let mut targeted = false;
                let mut shots = Vec::new();
                let mut consumed = None;
                for turn in 0..480 {
                    attack.step(if turn == 0 { PlayerCommand { opcode: 6, argument_1: 19,
                        flags: 0x40, ..PlayerCommand::default() } } else { PlayerCommand::default() }, 0);
                    let current = attack.simulation();
                    assert!(!current.dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                        "Army model{model} combat turn{turn}: {:?}", current.dispatch_events());
                    let arena = current.source_arena();
                    let census = current.creature_runtime_census();
                    for identity in census.roots_of_kind(kind) {
                        let actor = &arena.entities[usize::from(identity.handle.source_slot)];
                        if actor.source_id != owner_id { continue; }
                        assert_eq!(identity.origin, CreatureRootOrigin::SummonedSpell { holder_slot: holder },
                            "every competing same-owner product root must belong to this actual Army cast");
                        combat_roots.insert(identity.handle.source_slot, identity.handle);
                        targeted |= actor.active && actor.action == attack_action
                            && actor.source_word_96() == rival_slot;
                    }
                    for shot in arena.objects.fireball_projectiles().iter().filter(|shot|
                        shot.active && shot.origin == origin && shot.owner_entity_index == owner_id
                            && shot.target_source_entity_index == rival_slot)
                    {
                        if let Some(handle) = arena.handle(shot.source_entity_index)
                            && !shots.contains(&handle)
                        { shots.push(handle); }
                    }
                    let rival = &arena.entities[usize::from(rival_slot)];
                    assert_eq!(arena.handle(rival_slot), Some(rival_handle),
                        "combat must affect the original real rival generation");
                    if targeted && !shots.is_empty() && rival.life < rival_life
                        && rival.word_26() == owner_id
                    { consumed = Some((turn, rival.life)); break; }
                }
                assert!(targeted && !shots.is_empty() && consumed.is_some(),
                    "actual Army model{model} must select, fire and damage the real rival: roots={combat_roots:?} targeted={targeted} shots={shots:?} consumed={consumed:?} rival={:?}",
                    attack.simulation().entities()[usize::from(rival_slot)]);
                eprintln!("Army model{model} roots={combat_roots:?} rival={rival_slot} life={rival_life}->{consumed:?} shots={shots:?}");
            }
            if level == 7 && model == 25 {
                crate::native_world::creatures::creature_25::tests::assert_night_army_cymmerian_lifetime(
                    &campaign, player, holder,
                );
            }
            if level == 1 && model == 19 {
                summon_army::tests::assert_clear_terrain_survivors(&campaign, player, holder);
            }
            let mut saw_flyer = false;
            let mut saw_army_audio = false;
            let mut activation_observations = Vec::new();
            let mut saw_paid_cast = false;
            let mut saw_cooldown = false;
            let mut saw_recast_rejected = false;
            let mut rings = BTreeMap::new();
            let mut summoned = BTreeSet::new();
            let mut saw_summoned_upkeep = false;
            let mut saw_summoned_presentation = false;
            let mut summoned_handles = Vec::new();
            let mut observed_army_children = Vec::new();
            let mut terminal_ring_observations = Vec::new();
            let mut child_damage_observations = Vec::new();
            let mut firefly_blockage_observations = Vec::new();
            let mut terrain_death_children = BTreeSet::new();
            let mut last_firefly_visits = BTreeMap::new();
            let mut expired_creatures = BTreeSet::new();
            let mut saw_creature_reclaim = false;
            // The player arms an earlier holder after its cursor visit, so
            // that holder's first pulse occurs on the next source pass.
            let first_pulse_turn = if holder < player { 1 } else { 0 };
            let recast_turn = first_pulse_turn + 1;
            for turn in 0..if check_expiry { 360 } else { 80 } {
                if turn == recast_turn {
                    // Restore an affordable mana balance so the second cast
                    // is rejected by the active holder, not by low mana.
                    let live = &mut campaign.simulation_mut().session.state.live;
                    for row in &mut live.shared_spells.player_entities {
                        if row.index == player {
                            row.set_mana(staged_player_mana);
                            row.set_mana_regen(0);
                        }
                    }
                    live.shared_spells
                        .player_entity
                        .set_mana(staged_player_mana);
                    live.shared_spells.player_entity.set_mana_regen(0);
                    live.shared_spells.caster.mana = staged_player_mana;
                    live.shared_spells.player_mana = staged_player_mana;
                    live.arena.entities[usize::from(player)].set_mana(staged_player_mana);
                    if let Some(fire) = live.core.context.spell_fire.as_mut() {
                        fire.caster.mana = staged_player_mana;
                    }
                }
                let player_mana_before_turn = campaign.simulation().entities()[usize::from(player)].mana;
                let population_before_turn = campaign.simulation().world_objects().source_creature_population;
                let terrain_deaths_before_turn = terrain_death_children.len();
                let first_audio_sequence = campaign.simulation().effect_journal().cursor(0).next_sequence;
                campaign.step(
                    if turn == 0 || turn == recast_turn {
                        PlayerCommand {
                            opcode: 6,
                            argument_1: 19,
                            flags: 0x40,
                            ..PlayerCommand::default()
                        }
                    } else {
                        PlayerCommand::default()
                    },
                    0,
                );
                let session = campaign.simulation();
                assert!(
                    !session
                        .dispatch_events()
                        .iter()
                        .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "Army turn {turn} dispatch failed: {:?}",
                    session.dispatch_events()
                );
                let arena = &session.session.state.live.arena;
                if turn <= recast_turn {
                    let parent = &arena.entities[usize::from(player)];
                    let holder_row = session.shared_spells().pickup(holder).unwrap();
                    let local = &session.shared_spells().local_player;
                    let sounds = session.dispatch_events().iter().filter_map(|event| match event {
                        Mc2DispatchEvent::Economy { source_slot, event: EconomyEvent::PreparedSound {
                            source_entity_index, entity_index, sound_id: 9, ..
                        }, .. } => Some((*source_slot, *source_entity_index, *entity_index)),
                        _ => None,
                    }).collect::<Vec<_>>();
                    let callbacks = session.cf10_production_schedule_receipts().iter().filter_map(|receipt| match receipt {
                        crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, selector, .. }
                            if matches!(selector.registry_key().selector,
                                crate::campaign::spec::BehaviorSelector::ClassAction { class: 9, action: 25 }) => Some(*slot),
                        _ => None,
                    }).collect::<Vec<_>>();
                    let products = arena.entities.iter().filter(|row| row.active
                        && matches!((row.class, row.model), (9, 24) | (10, 72)))
                        .map(|row| (row.index, row.class, row.model, row.life, row.phase,
                            row.drawing_disabled(), u16::from_le_bytes([row.record[42], row.record[43]])))
                        .collect::<Vec<_>>();
                    activation_observations.push((turn, player_mana_before_turn,
                        (parent.action, parent.life, parent.mana, parent.max_mana, parent.mana_regen, parent.position,
                            parent.yaw, parent.pitch, parent.control_flags),
                        (holder_row.action, holder_row.level_gate, holder_row.active_value,
                            holder_row.activation_value, holder_row.max_mana, holder_row.mana_regen,
                            holder_row.source_spell_parent_entity_index()),
                        (local.left_spell_slot_raw, local.right_spell_slot_raw, local.selected_spell_ui_index),
                        arena.objects.free_slot_count(), sounds, callbacks, products,
                        (session.shared_spells().player_entity.mana,
                            session.shared_spells().player_entity.mana_regen)));
                }
                if level == 6 && turn == first_pulse_turn {
                    // The authored model26 at slot73 subtracts regen+14
                    // between holder7 and player77. A negative spell charge
                    // therefore increases mana before upkeep consumes it;
                    // the final net balance alone cannot prove payment.
                    let visits = session.cf10_production_schedule_receipts().into_iter()
                        .filter_map(|receipt| match receipt {
                            ScheduleReceipt::EpilogueCompleted {
                                pass, scan, slot, original, current: CurrentOccupant::Known { selector, .. },
                            } => Some((slot, pass, scan, original,
                                selector.observed_player_resources()?)),
                            _ => None,
                        }).collect::<Vec<_>>();
                    let (holder_order, (_, holder_pass, holder_scan, holder_before, holder_after)) = visits.iter()
                        .enumerate().find(|(_, (slot, _, _, _, _))| *slot == holder)
                        .expect("the real Army holder receives its source callback");
                    let before = holder_before.observed_player_resources().unwrap();
                    assert_eq!(before.0, player_handle);
                    assert!(before.1 >= army_tier.mana_cost);
                    assert_eq!(*holder_after,
                        (player_handle, before.1, -army_tier.mana_cost, before.3),
                        "the real first pulse queues the full source price");

                    let (thief_order, (_, thief_pass, thief_scan, thief_before, thief_after)) = visits.iter()
                        .enumerate().find(|(_, (slot, _, _, _, _))| *slot == 73)
                        .expect("the authored model26 receives its source callback");
                    assert!(matches!(thief_before,
                        ResolvedSourcePlan::Callback(visit)
                            if visit.handler == ExistingHandler::Creature26));
                    assert_eq!((arena.entities[73].class, arena.entities[73].model), (5, 26));
                    assert_eq!(thief_before.observed_player_resources(), Some(*holder_after));
                    assert_eq!(*thief_after, (player_handle,
                        holder_after.1.wrapping_sub(holder_after.2.wrapping_add(14)).max(0),
                        holder_after.2, holder_after.3),
                        "source model26 subtracts the signed current regen plus14");

                    let (player_order, (_, player_pass, player_scan, player_before, player_after)) = visits.iter()
                        .enumerate().find(|(_, (slot, _, _, _, _))| *slot == player)
                        .expect("the real player receives its later source callback");
                    assert!(holder_order < thief_order && thief_order < player_order);
                    assert_eq!(*holder_pass, SourcePass::UpdateEntities);
                    assert_eq!(holder_pass, thief_pass);
                    assert_eq!(holder_pass, player_pass);
                    assert_eq!(holder_scan, thief_scan);
                    assert_eq!(holder_scan, player_scan);
                    assert_eq!(player_before.observed_player_resources(), Some(*thief_after));
                    assert_eq!(player_after.0, player_handle);
                    assert_eq!(player_after.1,
                        thief_after.1.wrapping_add(thief_after.2).clamp(0, thief_after.3),
                        "the player consumes the full queued charge after the real transfer");
                    // The permitted stage-six site is away from the pickup. The
                    // unboosted player receives AddPlayer03_00's field rate.
                    assert!(!arena.objects.player_castle_shift_aabb_overlap(
                        &arena.entities[usize::from(player)]));
                    assert_eq!(player_after.2, (player_after.3 / 2_000).max(100));
                    saw_paid_cast = true;
                }
                for row in &arena.entities {
                    if row.active
                        && (row.class, row.model, row.action) == (9, 24, 25)
                        && u16::from_le_bytes([row.record[42], row.record[43]]) == holder
                    {
                        saw_flyer = true;
                        let records = session.effect_journal().records();
                        let records = &records[records.partition_point(|r| r.sequence < first_audio_sequence)..];
                        let calls = records.iter().filter(|record| matches!(record.effect,
                            crate::campaign::journal::CampaignEffect::Dispatch(Mc2DispatchEvent::Economy {
                                event: EconomyEvent::PreparedSound { source_entity_index, entity_index, player_index: -1, sound_id: 9 }, ..
                            }) if source_entity_index == row.index && entity_index == row.index)).count();
                        if calls != 0 {
                            let sounds = records.iter().filter(|record| matches!(record.effect,
                                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                                    entity_index, player_index: -1, sound_id: 9, ..
                                }) if entity_index == row.index)).collect::<Vec<_>>();
                            assert_eq!(sounds.len(), calls, "each Army launch publishes one Flight sound");
                            assert!(sounds.iter().all(|record| record.audio.is_some()), "unmuted Army flyer has prepared audio");
                            saw_army_audio = true;
                        }
                        assert_eq!(
                            arena.creature_parent_binding(arena.handle(row.index).unwrap()),
                            Some(player_handle),
                            "the real Army flyer carries the acquiring player's generation"
                        );
                        let holder_row = session.shared_spells().pickup(holder).unwrap();
                        if turn == first_pulse_turn {
                            assert_eq!(holder_row.activation_value, army_tier.cooldown);
                            saw_cooldown = holder_row.active_value
                                == (army_tier.cooldown as i16).wrapping_sub(1);
                        }
                        if turn == recast_turn {
                            saw_recast_rejected = holder_row.active_value
                                == (army_tier.cooldown as i16).wrapping_sub(2);
                        }
                        let caster = &session.shared_spells().player_entity;
                        saw_paid_cast |= caster.mana == 0
                            || caster.mana_regen == -army_tier.mana_cost
                            || (level == 6
                                && player_mana_before_turn >= army_tier.mana_cost
                                && player_mana_before_turn.saturating_sub(caster.mana)
                                    >= army_tier.mana_cost);
                    }
                    if row.active
                        && (row.class, row.model, row.action) == (10, 72, 79)
                        && u16::from_le_bytes([row.record[42], row.record[43]]) == holder
                    {
                        rings
                            .entry(row.index)
                            .or_insert_with(|| arena.handle(row.index).unwrap());
                        if row.life <= 1 {
                            terminal_ring_observations.push((turn, row.index, row.life,
                                row.drawing_disabled(), arena.objects.free_slot_count()));
                        }
                    }
                }
                if level == 6 && turn == first_pulse_turn {
                    assert!(saw_flyer,
                        "the acquired Army holder must launch at its first admitted source visit: {activation_observations:?}");
                }
                let census = arena.creature_runtime_census(&BTreeMap::new(), &BTreeMap::new());
                for identity in census.entries().iter().filter(|identity| {
                    identity.raw_model == Some(model)
                        && identity.role == crate::campaign::source_arena::CreatureRuntimeRole::Root
                        && identity.origin == (crate::campaign::source_arena::CreatureRootOrigin::SummonedSpell {
                            holder_slot: holder,
                        })
                }) {
                    if !observed_army_children.iter().any(|(_, seen, _, _)| *seen == identity.handle) {
                        // A newborn may already have taken fatal terrain damage on
                        // its birth pass. Its hidden tail and reclaim still belong
                        // to the original generation, even without a living visit.
                        summoned_handles.push(identity.handle);
                        let row = arena.objects.authored_class5().iter()
                            .find(|row| row.source_entity_index == identity.handle.source_slot);
                        let sidecar = arena.objects.authored_fireflies().iter()
                            .find(|row| row.source_entity_index == identity.handle.source_slot);
                        if model == 19 && !identity.living
                            && let (Some(row), Some(state)) = (row, sidecar)
                            && state.movement_blocked
                        {
                            summon_army::tests::assert_terrain_death_reclaims(session, identity.handle);
                            terrain_death_children.insert(identity.handle.source_slot);
                            // A fatal sub_1B8C0 retry retains position and
                            // stores its opposite heading. Capture the real
                            // terrain at the first observation for comparison.
                            let terrain = &session.session.state.live.terrain;
                            let initial_yaw = crate::ground_creature_motion::opposite_heading(row.yaw);
                            let motion = crate::ground_creature_motion::step_ground_creature_motion(
                                row.position, initial_yaw, row.roll, row.actual_speed, terrain,
                                crate::ground_creature_motion::GroundCreatureMotionConfig {
                                    half_width: row.shift_rot_x, half_height: row.shift_rot_y,
                                    ground_clearance: 51, descent: -8, turn_limit: 113,
                                    terrain_mask: u32::MAX, maximum_tile_slope: 20,
                                },
                            );
                            let tile_x = row.position.x & 0xff00;
                            let tile_y = row.position.y & 0xff00;
                            let slopes = (-1_i16..=1).flat_map(|dy| (-1_i16..=1).map(move |dx| {
                                let position = Position { x: tile_x.wrapping_add_signed(dx * 256),
                                    y: tile_y.wrapping_add_signed(dy * 256), z: 0 };
                                (dx, dy, crate::ground_creature_motion::tile_slope_metric(terrain, position))
                            })).collect::<Vec<_>>();
                            firefly_blockage_observations.push((turn, identity.handle, row.yaw,
                                row.roll, row.actual_speed, motion, slopes));
                        }
                        observed_army_children.push((turn, identity.handle, identity.living,
                            (row.map(|row| (row.action, row.life, row.drawing_enabled, row.source_byte_3e,
                                row.word_0x26, row.position)),
                             sidecar.map(|row| (row.stage_var2, row.word_0x2e, row.parent_entity_index,
                                row.movement_blocked)))));
                    }
                }
                let new_terrain_deaths = terrain_death_children.len() - terrain_deaths_before_turn;
                if new_terrain_deaths != 0 {
                    // Army construction does not increment source364D2;
                    // each fatal sub_1B8C0 visit decrements it exactly once.
                    assert_eq!(arena.objects.source_creature_population,
                        population_before_turn.saturating_sub(u32::try_from(new_terrain_deaths).unwrap()),
                        "fatal newborns reach the authoritative population sink");
                }
                for event in session.dispatch_events() {
                    if let Mc2DispatchEvent::Economy {
                        event: EconomyEvent::DamageApplied {
                            target_entity_index, attacker_entity_index, damage, lethal,
                        }, ..
                    } = event
                        && observed_army_children.iter().any(|(_, handle, _, _)|
                            handle.source_slot == *target_entity_index)
                    {
                        child_damage_observations.push((turn, *target_entity_index,
                            *attacker_entity_index, *damage, *lethal));
                    }
                }
                for identity in census.entries().iter().filter(|identity| {
                    identity.raw_model == Some(model)
                        && identity.living
                        && identity.role == crate::campaign::source_arena::CreatureRuntimeRole::Root
                }) {
                    if identity.origin
                        == (crate::campaign::source_arena::CreatureRootOrigin::SummonedSpell {
                            holder_slot: holder,
                        })
                    {
                        let source_slot = identity.handle.source_slot;
                        assert_eq!(
                            arena.creature_parent_binding(identity.handle),
                            Some(player_handle),
                            "the scheduled Army child retains its caster generation"
                        );
                        summoned.insert(source_slot);
                        if model == 19 {
                            let state = arena
                                .objects
                                .authored_fireflies()
                                .iter()
                                .find(|row| row.source_entity_index == source_slot)
                                .unwrap();
                            assert_eq!(state.parent_entity_index, player);
                            saw_summoned_upkeep |= state.word_0x2e < 250;
                            if level == 6 && !saw_summoned_presentation {
                                let source = arena
                                    .objects
                                    .authored_class5()
                                    .iter()
                                    .find(|source| {
                                        source.active && source.source_entity_index == source_slot
                                    })
                                    .expect("the real summoned Firefly has its source carrier");
                                let presentation = session
                                    .campaign_entity_presentations(0)
                                    .expect("the acquired Army reaches the campaign sprite projection")
                                    .into_iter()
                                    .find(|row| row.entity_index == source_slot);
                                if let Some(presentation) = presentation {
                                    assert_eq!(
                                        state.entity_id,
                                        arena.entities[usize::from(player)].source_id
                                    );
                                    assert_eq!(
                                        presentation.source_id, state.entity_id,
                                        "the summoned sprite retains its real source owner"
                                    );
                                    assert_eq!(presentation.position, source.position);
                                    assert_eq!(
                                        presentation.render_parameter_index,
                                        crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.particle
                                    );
                                    let particle = &session.session.definition.presentation.particles
                                        [usize::from(presentation.render_parameter_index)];
                                    assert_eq!(presentation.base_tmap, particle.base_tmap);
                                    saw_summoned_presentation = true;
                                }
                            }
                        } else if model == 2 {
                            let bee = arena
                                .objects
                                .bee_creatures()
                                .iter()
                                .find(|bee| bee.source_entity_index == source_slot)
                                .unwrap();
                            assert_eq!(bee.parent_entity_index, player);
                            saw_summoned_upkeep |= bee.stage_remaining < 250;
                        } else {
                            let source = &arena.entities[usize::from(source_slot)];
                            assert_eq!(source.source_spell_parent_entity_index(), player);
                            saw_summoned_upkeep |=
                                u16::from_le_bytes([source.record[50], source.record[51]]) < 250;
                        }
                    }
                }
                if check_expiry {
                    for &handle in &summoned_handles {
                        let slot = handle.source_slot;
                        let original_is_live = arena.resolve(handle).is_some();
                        if model == 19 && original_is_live
                            && let Some(source) = arena.objects.authored_class5().iter()
                                .find(|source| source.active && source.source_entity_index == slot)
                            && let Some(state) = arena.objects.authored_fireflies().iter()
                                .find(|state| state.source_entity_index == slot)
                        {
                            let visits = last_firefly_visits.entry(slot).or_insert_with(Vec::new);
                            visits.push((turn, source.action, source.life, source.drawing_enabled,
                                state.stage_var2, state.word_0x2e as i16, source.source_byte_3e,
                                source.word_0x96_150));
                            if visits.len() > 8 { visits.remove(0); }
                        }
                        let expired = match model {
                            2 => arena.objects.deferred_bee_reclaims.contains(&slot)
                                && arena.objects.bee_creatures.iter().any(|bee| {
                                    bee.source_entity_index == slot
                                        && !bee.drawing_enabled
                                        && bee.stage_var2 == 13
                                        && bee.stage_remaining <= 0
                                }),
                            19 => arena.objects.authored_class5().iter().any(|source| {
                                source.active
                                    && source.source_entity_index == slot
                                    && !source.drawing_enabled
                            }) && arena.objects.authored_fireflies().iter().any(|state| {
                                state.source_entity_index == slot
                                    && state.stage_var2 == 13
                                    && (state.word_0x2e as i16) <= 0
                            }),
                            16 | 25 => {
                                let row = &arena.entities[usize::from(slot)];
                                row.active
                                    && row.drawing_disabled()
                                    && row.record[77] == 13
                                    && i16::from_le_bytes([row.record[50], row.record[51]]) <= 0
                            }
                            _ => false,
                        };
                        if original_is_live
                            && arena.resolve(player_handle).is_some()
                            && arena.entities[usize::from(player)].life >= 0
                            && !arena.entities[usize::from(player)].drawing_disabled()
                            && expired
                        {
                            expired_creatures.insert((slot, handle.generation));
                        }
                        if expired_creatures.contains(&(slot, handle.generation)) && !original_is_live {
                            saw_creature_reclaim = true;
                        }
                    }
                }
                if summoned.len() + terrain_death_children.len() == expected_count
                    && saw_summoned_upkeep
                    && rings
                        .values()
                        .all(|handle| arena.resolve(*handle).is_none())
                    && (!check_expiry
                        || (expired_creatures.len() == expected_count
                            && summoned_handles
                                .iter()
                                .all(|handle| arena.resolve(*handle).is_none())))
                {
                    break;
                }
            }
            assert!(saw_flyer,
                "public cast produces ordinary 9/24/25: level {level}, tier {tier}, model {model}, holder {holder}, player {player}; activation={activation_observations:?}; rings={rings:?}; births={observed_army_children:?}");
            assert!(
                saw_cooldown,
                "public cast starts the selected tier cooldown"
            );
            assert!(
                saw_recast_rejected,
                "an affordable recast does not reset the active cooldown"
            );
            assert!(saw_army_audio, "a real Army flyer reaches the positional sound consumer");
            assert!(
                saw_paid_cast,
                "public cast debits mana or retains its source mana charge: {activation_observations:?}"
            );
            assert_eq!(
                rings.len(),
                expected_count,
                "scheduled impact publishes ring count for level {level}, tier {tier}, model {model}"
            );
            assert_eq!(observed_army_children.len(), expected_count,
                "all requested Army constructors return real generation-bound births");
            if terrain_death_children.is_empty() {
                assert_eq!(summoned.len(), expected_count,
                    "scheduled rings allocate the real living family for level {level}, tier {tier}, model {model}");
            } else {
                assert_eq!(summoned.len() + terrain_death_children.len(), expected_count,
                    "every missing survivor has the exact source terrain-death and reclaim proof; observed={observed_army_children:?}; terminal_rings={terminal_ring_observations:?}; child_damage={child_damage_observations:?}; blockage={firefly_blockage_observations:?}");
            }
            assert!(
                saw_summoned_upkeep,
                "summoned creatures reach their actual scheduled lifetime consumer"
            );
            if level == 6 {
                assert!(saw_summoned_presentation,
                    "an acquired Army Firefly must reach the real campaign sprite projection");
            }
            if check_expiry {
                let arena = &campaign.simulation().session.state.live.arena;
                let parent = &arena.entities[usize::from(player)];
                let child_state = summoned_handles
                    .iter()
                    .map(|&handle| {
                        let slot = handle.source_slot;
                        let source = arena
                            .objects
                            .authored_class5()
                            .iter()
                            .find(|row| row.active && row.source_entity_index == slot);
                        let firefly = arena
                            .objects
                            .authored_fireflies()
                            .iter()
                            .find(|row| row.source_entity_index == slot);
                        (
                            slot,
                            handle.generation,
                            arena.slot_generation(slot),
                            arena.resolve(handle).is_some(),
                            expired_creatures.contains(&(slot, handle.generation)),
                            source.map(|row| (
                                row.model,
                                row.action,
                                row.life,
                                row.drawing_enabled,
                                row.source_byte_3e,
                            )),
                            firefly.map(|row| (
                                row.stage_var2,
                                row.word_0x2e as i16,
                                row.parent_entity_index,
                                row.parent_generation,
                            )),
                        )
                    })
                    .collect::<Vec<_>>();
                assert!(
                    expired_creatures.len() == expected_count,
                    "every real summoned model {model} reaches its hidden expiry tail: expired={expired_creatures:?}, parent=(live={}, life={}, hidden={}), children={child_state:?}, last_firefly_visits={last_firefly_visits:?}",
                    arena.resolve(player_handle).is_some(),
                    parent.life,
                    parent.drawing_disabled(),
                );
                assert!(
                    saw_creature_reclaim,
                    "the following source boundary reclaims a summoned model {model} generation"
                );
                assert!(
                    summoned_handles.iter().all(|handle| campaign
                        .simulation()
                        .session
                        .state
                        .live
                        .arena
                        .resolve(*handle)
                        .is_none()),
                    "the following source boundary reclaims every summoned model {model} generation"
                );
            }
            let arena = &campaign.simulation().session.state.live.arena;
            assert!(
                rings
                    .values()
                    .all(|handle| arena.resolve(*handle).is_none()),
                "normal boundary reclaims every original ring generation"
            );

            // The source rejects family 19 while word_0x2e is nonzero and
            // admits it again after the ordinary holder visits count to zero.
            for _ in 0..=army_tier.cooldown {
                if campaign
                    .simulation()
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .active_value
                    == 0
                {
                    break;
                }
                campaign.step(PlayerCommand::default(), 0);
                assert!(
                    !campaign
                        .events()
                        .iter()
                        .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "waiting for Army cooldown on level {level}, tier {tier}, model {model}: {:?}",
                    campaign.events()
                );
            }
            assert_eq!(
                campaign
                    .simulation()
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .active_value,
                0
            );
            {
                let live = &mut campaign.simulation_mut().session.state.live;
                for row in &mut live.shared_spells.player_entities {
                    if row.index == player {
                        row.set_mana(staged_player_mana);
                        row.set_mana_regen(0);
                    }
                }
                live.shared_spells
                    .player_entity
                    .set_mana(staged_player_mana);
                live.shared_spells.player_entity.set_mana_regen(0);
                live.shared_spells.caster.mana = staged_player_mana;
                live.shared_spells.player_mana = staged_player_mana;
                live.arena.entities[usize::from(player)].set_mana(staged_player_mana);
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = staged_player_mana;
                }
            }
            let prior_flyers = {
                let arena = &campaign.simulation().session.state.live.arena;
                arena.entities.iter().filter(|row| row.active
                    && (row.class, row.model, row.action) == (9, 24, 25))
                    .filter_map(|row| arena.handle(row.index)).collect::<Vec<_>>()
            };
            campaign.step(
                PlayerCommand {
                    opcode: 6,
                    argument_1: 19,
                    flags: 0x40,
                    ..PlayerCommand::default()
                },
                0,
            );
            assert_eq!(
                campaign
                    .simulation()
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .active_value,
                (army_tier.cooldown as i16).wrapping_sub(i16::from(holder > player)),
                "an affordable cast is admitted again after the cooldown"
            );
            if holder < player {
                let arena = &campaign.simulation().session.state.live.arena;
                assert!(arena.entities.iter().filter(|row| row.active
                    && (row.class, row.model, row.action) == (9, 24, 25))
                    .filter_map(|row| arena.handle(row.index))
                    .all(|handle| prior_flyers.contains(&handle)),
                    "the earlier holder cannot emit after its numeric visit has passed");
                campaign.step(PlayerCommand::default(), 0);
                assert_eq!(campaign.simulation().shared_spells().pickup(holder).unwrap().active_value,
                    (army_tier.cooldown as i16).wrapping_sub(1),
                    "the following source pass owns the first admitted pulse");
                let arena = &campaign.simulation().session.state.live.arena;
                assert!(arena.entities.iter().any(|row| row.active
                    && (row.class, row.model, row.action) == (9, 24, 25)
                    && u16::from_le_bytes([row.record[42], row.record[43]]) == holder
                    && arena.handle(row.index).is_some_and(|handle| !prior_flyers.contains(&handle))),
                    "the following holder visit constructs a real new Army flyer generation");
            }
        }
    }

    #[test]
    fn morph_constructor_rereads_replaced_parent_and_holder_addresses() {
        use crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG;
        for replace_holder in [false, true] {
            let mut campaign = CampaignSession::open(
                level_one_descriptor_fixture_path(),
                CampaignSelection::LEVEL1,
            )
            .unwrap();
            let session = campaign.simulation_mut();
            session
                .apply_carried_spell_families(&[0, 1, 4], Some(4))
                .unwrap();
            let player = session.state.entity_index;
            let slot = session.shared_spells().local_player.enabled_spell_holders[4];
            let victim = if replace_holder { slot } else { player };
            let old_handle = session.session.state.live.arena.handle(victim).unwrap();
            {
                let live = &mut session.session.state.live;
                live.arena.objects.exhaust_new_event_capacity_for_test();
                for row in &mut live.arena.entities {
                    row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
                }
                let parent = &mut live.arena.entities[usize::from(player)];
                parent.set_position(Position {
                    x: 40_000,
                    y: 41_000,
                    z: 2_000,
                });
                parent.set_life(1_000);
                parent.set_mana(20_000);
                parent.set_mana_regen(17);
                parent.source_id = 777;
                parent.record[30..32].copy_from_slice(&777_u16.to_le_bytes());
                let holder = live.shared_spells.pickup_mut(slot).unwrap();
                holder.active_value = holder.activation_value as i16;
                holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
                holder.set_mana_regen(0);
                holder.record[58..60].copy_from_slice(&5_u16.to_le_bytes());
                if replace_holder {
                    holder.set_control_flags(holder.control_flags | SOURCE_REPLACEABLE_FLAG);
                }
                live.arena.entities[usize::from(slot)] = holder.clone();
                let row = &mut live.arena.entities[usize::from(victim)];
                row.set_control_flags(row.control_flags | SOURCE_REPLACEABLE_FLAG);
                live.arena.rebuild_source_free_arena();
                live.arena.objects.slots.free_slots.clear();
            }
            session.step_morph_holder_source_slot(slot).unwrap();
            let current = &session.entities()[usize::from(victim)];
            assert_ne!(
                session.session.state.live.arena.handle(victim),
                Some(old_handle)
            );
            assert_eq!(
                (
                    current.class,
                    current.model,
                    current.action,
                    current.record[77]
                ),
                (5, 19, 159, 12)
            );
            if replace_holder {
                assert_eq!(
                    current.active_value, -1,
                    "source tail decrements current NewEvent timer"
                );
                assert_eq!(current.source_spell_parent_entity_index(), 0);
                assert_eq!(
                    u16::from_le_bytes(current.record[58..60].try_into().unwrap()),
                    0,
                    "word36 is read from the replacement NewEvent after the source tail"
                );
                assert_eq!(current.source_word_96(), slot);
                assert_eq!(
                    session.entities()[usize::from(player)].mana_regen,
                    0,
                    "source payment reads the replacement holder's zero cost"
                );
            } else {
                assert_eq!(
                    current.position,
                    Position::default(),
                    "constructor consumes reset current parent position"
                );
                assert_eq!(
                    current.source_id, player,
                    "source ID is the current NewEvent ID"
                );
                assert_eq!(current.mana_regen, -10_000);
                assert!(
                    session.morph_parent_is_local(current).unwrap(),
                    "global A4 colour0 matches this local source colour"
                );
                assert_eq!(
                    current.control_flags & 1,
                    1,
                    "the local controlled body is not remotely flickered"
                );
                assert_ne!(
                    session.shared_spells().caster.control_flags & 0x20,
                    0x20,
                    "a reused creature parent cannot change the predecessor player cache"
                );
                assert_eq!(
                    session.shared_spells().pickup(slot).unwrap().active_value,
                    200
                );
            }
        }
    }

    #[test]
    fn morph_remote_flicker_parent_loss_failure_charge_and_queued_expiry_are_isolated() {
        let mut simulation = crate::native_world::tests::level_two_campaign_session();
        let session = &mut simulation;
        let carried = [0_u8, 1, 4];
        session
            .apply_carried_spell_families(&carried, Some(4))
            .unwrap();
        let slot = session.shared_spells().local_player.enabled_spell_holders[4];
        let owner = LEVEL2_NYPHUR_ENTITY_INDEX;
        let local_flags = session.shared_spells().caster.control_flags;
        let profile = spell_tier_profile(4, 0).unwrap();
        {
            let live = &mut session.session.state.live;
            let parent = &mut live.arena.entities[usize::from(owner)];
            assert_eq!((parent.class, parent.model), (3, 1));
            parent.set_life(1_000);
            parent.set_mana(20_000);
            parent.set_mana_regen(100);
            parent.set_position(Position {
                x: 15_000,
                y: 16_000,
                z: 2_000,
            });
            let mut holder = live.shared_spells.pickup(slot).unwrap().clone();
            holder.apply_nyphur_spell_profile(profile, 0);
            holder.record[44..46].copy_from_slice(&owner.to_le_bytes());
            holder.set_mana_regen(0); // Declared Castle prerequisite for this isolated remote control check.
            holder.active_value = profile.word_0x30 as i16;
            holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
            holder.record[58..60].copy_from_slice(&5_u16.to_le_bytes());
            live.arena.entities[usize::from(slot)] = holder;
            live.shared_spells.local_player.enabled_spell_holders[4] = 0;
        }
        let mut same_color = session.clone();
        {
            let live = &mut same_color.session.state.live;
            let index = match live.arena.entities[usize::from(owner)].special_relation {
                EntitySpecialRelation::PlayerState(index) => index,
                _ => panic!("real rival has a player A4"),
            };
            assert_ne!(index, live.shared_spells.local_player.slot);
            live.shared_spells
                .players
                .iter_mut()
                .find(|row| row.slot == index)
                .unwrap()
                .record[40] = live.shared_spells.local_player.slot;
        }
        same_color.step_morph_holder_source_slot(slot).unwrap();
        let same_body = same_color.entities()[usize::from(slot)].source_word_96();
        assert_eq!(
            same_color
                .current_morph_parent(same_body)
                .unwrap()
                .unwrap()
                .control_flags
                & 1,
            1,
            "source local control compares the dereferenced A4 colour, not its relation index"
        );
        let mut exhausted = session.clone();
        exhausted
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test();
        for row in &mut exhausted.session.state.live.arena.entities {
            row.set_control_flags(
                row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
            );
        }
        exhausted.step_morph_holder_source_slot(slot).unwrap();
        assert_eq!(exhausted.entities()[usize::from(slot)].source_word_96(), 0);
        assert_eq!(exhausted.entities()[usize::from(slot)].active_value, 200);
        assert_eq!(
            exhausted.entities()[usize::from(owner)].mana_regen,
            -10_000,
            "allocation failure still executes the source payment tail"
        );
        assert_eq!(exhausted.shared_spells().caster.control_flags, local_flags);

        session.step_morph_holder_source_slot(slot).unwrap();
        let body = session.entities()[usize::from(slot)].source_word_96();
        assert_ne!(body, 0);
        let body_handle = session.session.state.live.arena.handle(body).unwrap();
        // The real remote Morph callback wrote word96 to the raw holder;
        // its shared local-holder projection is deliberately still cold.
        assert_ne!(session.shared_spells().pickup(slot).unwrap().source_word_96(), body);
        assert_eq!(session.creature_kind_for_source_slot(body), Some(CreatureKind::Bee));
        let mut severed_remote = session.clone();
        severed_remote.session.state.live.arena.entities[usize::from(slot)].clear_source_word_96();
        assert_eq!(severed_remote.creature_kind_for_source_slot(body), None,
            "a genuinely severed current raw relation remains invalid");
        let mut scattered = session.clone();
        {
            let live = &mut scattered.session.state.live;
            let player_index = live.core.players.iter().position(|player| player.entity_index == owner).unwrap();
            assert!(live.core.players[player_index].set_enabled_spell_holder_index(4, slot));
            let player = live.core.players[player_index].clone();
            let owner_handle = live.arena.handle(owner).unwrap();
            assert!(live.rival_wizards.bind_acquired_holder(owner_handle, &player, &live.arena, 4));
        }
        let owner_position = scattered.entities()[usize::from(owner)].position;
        {
            use creatures::rival_wizards::lifecycle;
            let live = &mut scattered.session.state.live;
            lifecycle::release_holders(&mut lifecycle::GroundedDomains {
                arena: &mut live.arena,
                terrain: &mut live.terrain,
                shared: &mut live.shared_spells,
                players: &mut live.core.players,
                roster: &mut live.rival_wizards,
                houses: &mut live.ordinary.houses,
                notices: &mut live.player_lifecycle_notifications,
            }, owner, owner_position).unwrap();
        }
        assert_eq!(scattered.entities()[usize::from(slot)].action, 13);
        assert_eq!(scattered.entities()[usize::from(slot)].source_word_96(), body);
        assert_eq!(scattered.creature_kind_for_source_slot(body), Some(CreatureKind::Bee),
            "source5E310 scatters the holder without severing its already-born follower");
        let mut severed_scatter = scattered.clone();
        severed_scatter.session.state.live.arena.entities[usize::from(slot)].clear_source_word_96();
        assert_eq!(severed_scatter.creature_kind_for_source_slot(body), None);
        // Configured death boundary: the already-created follower still gets
        // its real 1E4D0 callback, hides on the current negative-life parent,
        // and is reclaimed only at the following source boundary.
        let particles = scattered.session.definition.presentation.particles.clone();
        {
            let live = &mut scattered.session.state.live;
            live.arena.entities[usize::from(owner)].set_life(-1);
            let models: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
            crate::native_world::creatures::bee::mc2::step_in_arena(
                &mut live.arena, &live.core.runtime, &mut live.terrain, &particles,
                body, &models, &[owner], None, None,
            ).unwrap();
            assert!(live.arena.bee_creatures().iter().any(|bee|
                bee.source_entity_index == body && bee.active && !bee.drawing_enabled));
            assert_eq!(live.arena.handle(body), Some(body_handle));
        }
        scattered.step_level2_source_pass(0);
        assert!(scattered.session.state.live.arena.resolve(body_handle).is_none());
        assert_eq!(
            (
                session.current_morph_parent(body).unwrap().unwrap().model,
                session
                    .current_morph_parent(body)
                    .unwrap()
                    .unwrap()
                    .control_flags
                    & 1
            ),
            (2, 0)
        );
        assert_eq!(
            session.entities()[usize::from(owner)].control_flags & 0x21,
            0x21
        );
        assert_eq!(session.shared_spells().caster.control_flags, local_flags);
        let particle = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|row| row.source_entity_index == body)
            .unwrap()
            .particle_index;
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == body && row.render_parameter_index == particle),
            "the source-visible remote body reaches the actual client presentation projection"
        );
        session.step_morph_holder_source_slot(slot).unwrap();
        assert_eq!(
            session
                .current_morph_parent(body)
                .unwrap()
                .unwrap()
                .control_flags
                & 1,
            1
        );
        assert!(
            !session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == body),
            "the alternate remote flicker phase is hidden in the same client projection"
        );
        assert_eq!(session.entities()[usize::from(owner)].control_flags & 1, 0);
        assert_eq!(session.shared_spells().caster.control_flags, local_flags);
        let active = session.entities()[usize::from(slot)].active_value;
        session.session.state.live.arena.entities[usize::from(slot)].record[44..46].fill(0);
        session.step_morph_holder_source_slot(slot).unwrap();
        assert_eq!(
            session.entities()[usize::from(slot)].active_value,
            active,
            "source6A030 freezes the active countdown when parent pointer is null"
        );
        assert_eq!(
            u16::from_le_bytes(
                session.entities()[usize::from(slot)].record[58..60]
                    .try_into()
                    .unwrap()
            ),
            2
        );
        {
            let row = &mut session.session.state.live.arena.entities[usize::from(slot)];
            row.record[44..46].copy_from_slice(&owner.to_le_bytes());
            row.active_value = 1;
            row.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
            row.set_source_word_2c(2);
        }
        session.step_morph_holder_source_slot(slot).unwrap();
        assert_eq!(session.entities()[usize::from(slot)].source_word_96(), 0);
        assert_eq!(session.entities()[usize::from(slot)].active_value, 0);
        assert_eq!(session.entities()[usize::from(slot)].activation_value, 301);
        assert_eq!(session.entities()[usize::from(slot)].level_gate, 1);
        assert_eq!(session.entities()[usize::from(slot)].source_word_2c(), 0);
        assert!(
            session
                .current_morph_parent(body)
                .unwrap()
                .unwrap()
                .drawing_disabled()
        );
        assert_eq!(
            session.entities()[usize::from(owner)].control_flags & 0x21,
            0
        );
        assert_eq!(session.shared_spells().caster.control_flags, local_flags);
        session.step_level2_source_pass(0);
        assert!(
            session
                .session
                .state
                .live
                .arena
                .resolve(body_handle)
                .is_none()
        );
    }

    #[test]
    fn level_four_public_morph_cast_runs_all_constructor_tiers_follow_expire_and_reclaim() {
        for (level, suffix, tier, model, life, particle, custom) in [
            (
                2,
                "mc-bhq8-level2-collision-v2-day",
                0_u8,
                2,
                3_000,
                Some(3),
                false,
            ),
            (
                1,
                "mc-bhq8-level1-collision-v5-night",
                0,
                19,
                600,
                Some(287),
                false,
            ),
            (
                4,
                "mc-bhq8-level4-collision-v2-cave",
                0,
                19,
                600,
                Some(287),
                false,
            ),
            (
                4,
                "mc-bhq8-level4-collision-v2-cave",
                1,
                25,
                7_500,
                Some(290),
                false,
            ),
            (
                4,
                "mc-bhq8-level4-collision-v2-cave",
                2,
                16,
                60_000,
                Some(207),
                false,
            ),
            (
                4,
                "mc-bhq8-level4-collision-v2-cave",
                0,
                16,
                60_000,
                Some(207),
                true,
            ),
        ] {
            let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated")
                .join(suffix);
            let mut campaign =
                CampaignSession::open(&package, CampaignSelection::ordinary(level).unwrap())
                    .unwrap();
            let session = campaign.simulation_mut();
            if custom {
                let mut properties = crate::level_definition::MORPH_PROPERTIES;
                properties.tiers[0].night_cave_product =
                    crate::level_definition::CreatureKind::Wyvern;
                let original = session.clone();
                let identity = original.session.definition.identity_receipt;
                session.apply_morph_properties(properties).unwrap();
                assert_ne!(session.session.definition.identity_receipt, identity);
                assert_eq!(
                    original.session.definition.morph_properties,
                    crate::level_definition::MORPH_PROPERTIES
                );
                assert_eq!(original.session.definition.identity_receipt, identity);
            }
            let player = session.state.entity_index;
            // Standalone Level4 has no carried abilities. Exercise the real
            // SetSpell carry constructor used after Level3 acquisition; the
            // Level3 package acquisition chain is covered independently.
            let mut carried = session
                .shared_spells()
                .local_player
                .enabled_spell_holders
                .iter()
                .enumerate()
                .filter_map(|(family, slot)| (*slot != 0).then_some(family as u8))
                .collect::<BTreeSet<_>>();
            carried.insert(4);
            session
                .apply_carried_spell_families(&carried.into_iter().collect::<Vec<_>>(), Some(4))
                .unwrap();
            session
                .apply_carried_spell_progression(&[CarriedSpellProgress {
                    family: 4,
                    persistent_experience: SPELL_TIER_THRESHOLDS[4][usize::from(tier)],
                    runtime_experience: 0,
                    unlocked_tier: tier as i8,
                    selected_tier: tier as i8,
                }])
                .unwrap();
            let reset_hash = session.campaign_state_hash();
            let holder_slot = session.shared_spells().local_player.enabled_spell_holders[4];
            assert_ne!(
                holder_slot, 0,
                "the source carry constructor installs Morph"
            );
            let profile = crate::spell_activation::spell_tier_profile(4, tier).unwrap();
            assert_eq!(profile.mana_regen, [40_000, 120_000, 360_000][usize::from(tier)]);
            let player_mana = profile.max_mana.saturating_add(1_000).max(20_000);
            let position = available_castle_upgrade_site(session, player, 6);
            let castle = session.fixture_world_objects_mut().build_castle(position, player).unwrap();
            {
                // Controlled late-entry prerequisite: use the actual Castle
                // upgrade callback so its capacity can hold the tier gate.
                // This does not claim the campaign earned that balance.
                let mut economy = session.fixture_world_objects_mut();
                for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
                    economy.set_castle_stage_footprint(stage, footprint);
                }
                let root = economy.castle_at_mut(castle).unwrap();
                root.level = 6;
                root.action = 5;
                root.build_state = 0;
                assert!(economy.step_castle_action(castle));
                let root = economy.castle_at(castle).unwrap();
                assert_eq!(root.level, 7);
                assert!(root.mana_capacity >= profile.mana_regen);
                assert!(economy.set_castle_mana_prerequisite_for_test(castle, profile.mana_regen));
            }
            session.session.state.live.sync_castle_player_relations();
            {
                let live = &mut session.session.state.live;
                // The source max-mana prepass reads the owner's Castle row.
                // Stage the same resource value there before the first input
                // pass; otherwise player upkeep clamps the injected mana to
                // the reset capacity before a higher-slot holder can pulse.
                live.arena.refresh_owner_mana_rows();
                for row in live
                    .shared_spells
                    .players
                    .iter_mut()
                    .chain(live.core.players.iter_mut())
                    .filter(|row| row.entity_index == player)
                {
                    row.record[42..44].copy_from_slice(&castle.to_le_bytes());
                }
                live.shared_spells.local_player.record[42..44]
                    .copy_from_slice(&castle.to_le_bytes());
                for row in &mut live.shared_spells.player_entities {
                    if row.index == player {
                        row.set_mana(player_mana);
                        row.set_mana_regen(0);
                    }
                }
                live.shared_spells.player_entity.set_mana(player_mana);
                live.shared_spells.player_entity.set_mana_regen(0);
                live.shared_spells.caster.mana = player_mana;
                live.shared_spells.player_mana = player_mana;
                live.arena.entities[usize::from(player)].set_mana(player_mana);
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = player_mana;
                }
            }
            // Only resources/tier are staged. Activation, allocation, numeric
            // dispatch and follow/expiry use the real Level4 source schedule.
            let _ = campaign.step(
                PlayerCommand {
                    opcode: 6,
                    argument_1: 4,
                    flags: 0x40,
                    ..PlayerCommand::default()
                },
                0,
            );
            assert!(
                !campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "initial Morph cast rolled back: {:?}",
                campaign.simulation().dispatch_events()
            );
            for _ in 0..3 {
                let _ = campaign.step(PlayerCommand::default(), 0);
                assert!(
                    !campaign
                        .simulation()
                        .dispatch_events()
                        .iter()
                        .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "{:?}",
                    campaign.simulation().dispatch_events()
                );
                if campaign
                    .simulation()
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .source_word_96()
                    != 0
                {
                    break;
                }
            }
            let session = campaign.simulation_mut();
            let body_slot = session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .source_word_96();
            assert_ne!(
                body_slot,
                0,
                "tier{tier} public cast allocates its body: holder={:?}, player={:?}, castle={:?}, fire={:?}, events={:?}",
                session.shared_spells().pickup(holder_slot),
                session.shared_spells().player_entity(),
                session.world_objects().castle(),
                session.session.state.live.core.context.spell_fire,
                session.dispatch_events()
            );
            let body = session.current_morph_parent(body_slot).unwrap().unwrap();
            assert_eq!(
                (body.class, body.model, body.action, body.record[77]),
                (5, model, model * 8 + 7, 12)
            );
            assert_eq!(
                (
                    if model == 2 {
                        session
                            .world_objects()
                            .bee_creatures()
                            .iter()
                            .find(|row| row.source_entity_index == body_slot)
                            .unwrap()
                            .max_life
                    } else {
                        body.max_life
                    },
                    body.life,
                    if model == 2 {
                        Some(
                            session
                                .world_objects()
                                .bee_creatures()
                                .iter()
                                .find(|row| row.source_entity_index == body_slot)
                                .unwrap()
                                .particle_index,
                        )
                    } else {
                        body.particle_parameter_index
                    }
                ),
                (life, life, particle)
            );
            assert_eq!(body.source_spell_parent_entity_index(), player);
            assert!(
                !session
                    .campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .any(|row| row.entity_index == body_slot),
                "source local Morph body hide bit reaches the actual presentation projection"
            );
            assert_ne!(
                session.session.state.live.arena.entities[usize::from(player)].control_flags
                    & 0x20,
                0
            );
            let followed = Position {
                x: position.x.wrapping_add(333),
                y: position.y.wrapping_add(555),
                z: 900,
            };
            session.session.state.live.core.state.position = followed;
            session.session.state.live.arena.entities[usize::from(player)].set_position(followed);
            session.step_level2_source_pass(0);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            let mut expected = if body_slot > player {
                session.session.state.live.arena.entities[usize::from(player)].position
            } else {
                followed
            };
            expected.z = (i32::from(expected.z)
                - match model {
                    16 => 896,
                    25 => 512,
                    _ => 0,
                })
            .max(0) as i16;
            assert_eq!(
                session
                    .current_morph_parent(body_slot)
                    .unwrap()
                    .unwrap()
                    .position,
                expected,
                "the actual current body follows the source parent's numeric-visit position"
            );
            // The real acquired holder must not expire a new occupant of its
            // former body's numeric slot, even if that occupant looks alike.
            let mut replacement_snapshot =
                session.current_morph_parent(body_slot).unwrap().unwrap();
            replacement_snapshot.active = true;
            replacement_snapshot.record[2] = 1;
            replacement_snapshot.record[67] = replacement_snapshot.class;
            replacement_snapshot.record[68] = replacement_snapshot.model;
            let mut reused = session.clone();
            {
                let live = &mut reused.session.state.live;
                let old_body = live.arena.handle(body_slot).unwrap();
                let holder_generation = live.arena.slot_generation(holder_slot);
                assert_eq!(
                    live.arena.objects.morph.bodies.get(&holder_slot),
                    Some(&(holder_generation, old_body))
                );
                let replacement = replacement_snapshot;
                live.arena.entities[usize::from(body_slot)].reclaim_source_row();
                live.arena.objects.release_slot(body_slot, None);
                assert_eq!(
                    live.arena
                        .allocate_source_slot_with_terrain(&mut live.terrain),
                    Some(body_slot)
                );
                live.arena.entities[usize::from(body_slot)] = replacement;
                assert_ne!(live.arena.handle(body_slot), Some(old_body));
                let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
                holder.active_value = 1;
                holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
            }
            reused.step_morph_holder_source_slot(holder_slot).unwrap();
            assert!(
                !reused.session.state.live.arena.entities[usize::from(body_slot)]
                    .drawing_disabled(),
                "holder expiry cannot hide a replacement Morph body generation"
            );
            assert_eq!(
                reused
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .source_word_96(),
                0
            );
            let body_handle = session
                .session
                .state
                .live
                .arena
                .handle(body_slot)
                .unwrap();
            let remaining = session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value;
            assert!(
                remaining > 190,
                "the natural lifetime retains its source duration"
            );
            for expected in (0..remaining).rev() {
                session.step_level2_source_pass(0);
                assert!(
                    !session
                        .dispatch_events()
                        .iter()
                        .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "level{level} tier{tier} Morph lifecycle error: {:?}",
                    session.dispatch_events()
                );
                assert_eq!(
                    session
                        .shared_spells()
                        .pickup(holder_slot)
                        .unwrap()
                        .active_value,
                    expected,
                    "source Morph lifetime at level{level} tier{tier}, model{model}"
                );
            }
            assert!(
                session
                    .current_morph_parent(body_slot)
                    .unwrap()
                    .unwrap()
                    .drawing_disabled()
            );
            assert_eq!(
                session
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .source_word_96(),
                0
            );
            assert_eq!(
                session.session.state.live.arena.entities[usize::from(player)].control_flags
                    & 0x20,
                0
            );
            session.step_level2_source_pass(1);
            assert!(
                session
                    .session
                    .state
                    .live
                    .arena
                    .resolve(body_handle)
                    .is_none(),
                "following boundary reclaims the actual Morph body generation"
            );
            assert!(
                session.shared_spells().pickup(holder_slot).unwrap().active,
                "the inventory holder survives expiry"
            );
            campaign.reset();
            assert_eq!(campaign.state_hash(), reset_hash);
        }
    }

    #[test]
    fn local_possession_holder_obeys_tiers_repeat_gate_expiry_and_word36() {
        for tier in 0..=2 {
            let mut campaign = CampaignSession::open(
                level_one_descriptor_fixture_path(),
                CampaignSelection::LEVEL1,
            )
            .unwrap();
            let session = campaign.simulation_mut();
            let player = session.state.entity_index;
            let slot = session.shared_spells().local_player.enabled_spell_holders[1];
            let profile = spell_tier_profile(1, tier).unwrap();
            let castle = if profile.mana_regen > 0 {
                let position = session.state.position;
                let castle = session
                    .fixture_world_objects_mut()
                    .build_castle(position, player)
                    .expect("tier2 handler fixture allocates the real Castle carrier");
                assert!(
                    session
                        .fixture_world_objects_mut()
                        .set_castle_mana_prerequisite_for_test(castle, profile.mana_regen)
                );
                Some(castle)
            } else {
                None
            };
            {
                let live = &mut session.session.state.live;
                live.shared_spells.player_entity.mana = 10_000;
                live.shared_spells.player_entity.life = 1_000;
                live.arena.entities[usize::from(player)].set_mana(10_000);
                live.arena.entities[usize::from(player)].set_life(1_000);
                if let Some(castle) = castle {
                    let player_state = live
                        .shared_spells
                        .players
                        .iter_mut()
                        .find(|row| row.entity_index == player)
                        .unwrap();
                    player_state.record[42..44].copy_from_slice(&castle.to_le_bytes());
                }
                let holder = live.shared_spells.pickup_mut(slot).unwrap();
                holder.level_gate = tier as i8;
                holder.activation_value = profile.word_0x30;
                holder.active_value = profile.word_0x30 as i16;
                holder.max_mana = profile.max_mana;
                holder.mana_regen = profile.mana_regen;
                holder.life = 77; // entity life does not select the spell's life_0x1A branch
                holder.record[58..60].copy_from_slice(&2_u16.to_le_bytes());
            }
            let born = session
                .step_possession_holder_source_slot(slot)
                .unwrap();
            let projectile = session
                .world_objects()
                .possession_projectiles()
                .iter()
                .find(|row| row.source_entity_index == born)
                .unwrap();
            assert_eq!(
                (projectile.source_model, projectile.output_model),
                if tier == 0 {
                    (1, 12)
                } else if tier == 1 {
                    (17, 54)
                } else {
                    (17, 69)
                }
            );
            let holder = session.shared_spells().pickup(slot).unwrap();
            assert_eq!(holder.active_value, profile.word_0x30 as i16 - 1);
            assert_eq!(&holder.record[58..60], &1_u16.to_le_bytes());
            assert_eq!(
                session.shared_spells().player_entity.mana_regen,
                -profile.max_mana
            );
            if tier != 0 {
                session
                    .session
                    .state
                    .live
                    .shared_spells
                    .pickup_mut(slot)
                    .unwrap()
                    .action_marker = 1;
                let repeat = session
                    .step_possession_holder_source_slot(slot)
                    .unwrap();
                assert_eq!(
                    session
                        .world_objects()
                        .possession_projectiles()
                        .iter()
                        .find(|row| row.source_entity_index == repeat)
                        .unwrap()
                        .source_model,
                    1
                );
                assert_eq!(
                    session.shared_spells().pickup(slot).unwrap().action_marker,
                    2
                );
                assert!(
                    session
                        .step_possession_holder_source_slot(slot)
                        .is_none()
                );
                assert_eq!(
                    session.shared_spells().pickup(slot).unwrap().action_marker,
                    3
                );
                assert!(
                    session
                        .step_possession_holder_source_slot(slot)
                        .is_none()
                );
                assert_eq!(
                    session.shared_spells().pickup(slot).unwrap().action_marker,
                    0
                );
            }
            // A rejected fresh cast still decrements word36 and reaches the
            // same queued SetSpell cleanup as ordinary countdown expiry.
            {
                let live = &mut session.session.state.live;
                live.shared_spells.player_entity.mana = -1;
                live.arena.entities[usize::from(player)].set_mana(-1);
                let holder = live.shared_spells.pickup_mut(slot).unwrap();
                holder.active_value = holder.activation_value as i16;
                holder.record[48..50].copy_from_slice(&1_u16.to_le_bytes());
                holder.record[58..60].copy_from_slice(&2_u16.to_le_bytes());
            }
            let count = session.world_objects().possession_projectiles().len();
            assert!(
                session
                    .step_possession_holder_source_slot(slot)
                    .is_none()
            );
            let holder = session.shared_spells().pickup(slot).unwrap();
            assert_eq!(
                (
                    holder.active_value,
                    holder.level_gate,
                    holder.activation_value
                ),
                (0, 0, 3)
            );
            assert_eq!(&holder.record[48..50], &[0, 0]);
            assert_eq!(&holder.record[58..60], &1_u16.to_le_bytes());
            assert_eq!(session.world_objects().possession_projectiles().len(), count);
            assert!(
                session
                    .step_possession_holder_source_slot(slot)
                    .is_none()
            );
            assert_eq!(
                &session.shared_spells().pickup(slot).unwrap().record[58..60],
                &[0, 0]
            );
        }
    }

    #[test]
    fn possession_launch_reused_parent_reads_new_projectile_not_old_player() {
        let mut campaign = CampaignSession::open(
            level_one_descriptor_fixture_path(),
            CampaignSelection::LEVEL1,
        )
        .unwrap();
        let session = campaign.simulation_mut();
        let owner = session.state.entity_index;
        let holder_slot = session.shared_spells().local_player.enabled_spell_holders[1];
        let old_position = Position {
            x: 40_000,
            y: 41_000,
            z: 2_000,
        };
        let cost = {
            let live = &mut session.session.state.live;
            live.arena.objects.exhaust_new_event_capacity_for_test();
            for row in &mut live.arena.entities {
                row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
            }
            let parent = &mut live.arena.entities[usize::from(owner)];
            parent.set_control_flags(parent.control_flags | SOURCE_REPLACEABLE_FLAG);
            parent.set_position(old_position);
            parent.set_mana(10_000);
            parent.set_life(1_000);
            parent.set_mana_regen(17);
            let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
            holder.active_value = holder.activation_value.cast_signed();
            let cost = holder.max_mana;
            live.arena.rebuild_source_free_arena();
            live.arena.objects.slots.free_slots.clear();
            cost
        };
        let born = session
            .step_possession_holder_source_slot(holder_slot)
            .unwrap();
        assert_eq!(born, owner, "NewEvent replaces the current parent address");
        let flyer = session
            .world_objects()
            .possession_projectiles()
            .iter()
            .find(|row| row.source_entity_index == born)
            .unwrap();
        assert_eq!(flyer.source_id_entity_index, owner);
        assert_eq!(
            flyer.position,
            Position {
                z: POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT,
                ..Position::default()
            }
        );
        assert_eq!(flyer.actual_speed, 2 * POSSESSION_PROJECTILE_SPEED);
        assert_ne!(flyer.position, old_position);
        assert_eq!(
            session.session.state.live.arena.entities[usize::from(owner)].mana_regen,
            -cost,
            "charge reads the new constructor's zero accumulator, not the replaced player's +17"
        );
    }

    #[test]
    fn qualified_wind_squared_distance_bands_clear_airborne_latch_and_stop_damage() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("qualified Level 2 campaign opens");
        // 1792^2 = 3211264 selects far movement; 2304^2 = 5308416
        // clears the source airborne latch. Keep the nearest inner cases.
        for (distance, near_movement, clears_latch) in [
            (1_791_u16, true, false),
            (1_792, false, false),
            (2_303, false, false),
            (2_304, false, true),
        ] {
            campaign.reset();
            let session = campaign.simulation_mut();
            let axis = Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            };
            let wind = session
                .fixture_world_objects_mut()
                .allocate_authored_model22(110, axis, axis)
                .expect("the actual Wind constructor creates its parent and chain");
            assert_eq!(
                (
                    wind.source_class,
                    wind.model,
                    wind.action,
                    wind.subspell_index
                ),
                (10, 22, 22, 1_000)
            );
            assert_eq!(session.world_objects().model22_spawned_children().len(), 11);
            let player_slot = session.state.entity_index;
            let mut position = Position {
                x: axis.x.wrapping_add(distance),
                y: axis.y,
                z: 0,
            };
            position.z = session
                .canonical_terrain()
                .ground_height(position)
                .wrapping_add(2_048);
            session
                .set_entity_position(player_slot, position)
                .unwrap();
            let settle_descent = {
                let target = &session.entities()[usize::from(player_slot)];
                let parameter = &session.session.definition.presentation.entity_parameters
                    [usize::from(
                        target
                            .parameter_relation
                            .expect("qualified player parameter"),
                    )];
                i16::from_le_bytes([parameter[14], parameter[15]])
            };
            {
                let target =
                    &mut session.session.state.live.arena.entities[usize::from(player_slot)];
                target.set_control_flags(target.control_flags | 0x1000_0000);
                target.set_yaw(0);
                target.set_source_word_30(0);
            }
            let life_before = session.canonical_player_life_for_test();
            session
                .step_authored_model22_sub33340_eligible_targets(wind.source_entity_index)
                .unwrap();
            let target = &session.entities()[usize::from(player_slot)];
            assert_eq!(
                target.position.z,
                position
                    .z
                    .wrapping_add(if near_movement { 114 } else { settle_descent }),
                "source movement selects the squared 1792 band at distance {distance}"
            );
            assert_eq!(
                target.control_flags & 0x1000_0000 == 0,
                clears_latch,
                "source latch selects the squared 2304 band at distance {distance}"
            );
            assert_eq!(target.source_wind_spell_payload(), 1_000);
            assert_eq!(target.source_wind_spell_owner(), wind.entity_id);
            assert_eq!(
                session.consume_player_damage(),
                Some((1_000, wind.entity_id, false))
            );
            assert_eq!(
                session.canonical_player_life_for_test(),
                life_before - 1_000
            );
            assert_eq!(
                session.entities()[usize::from(player_slot)].source_wind_spell_owner(),
                0
            );
            assert_eq!(
                session.entities()[usize::from(player_slot)].source_wind_spell_payload(),
                1_000
            );
            assert_eq!(
                session.consume_player_damage(),
                None,
                "a retained ownerless payload does not reapply without a new producer"
            );
            if clears_latch {
                // The ordinary next Wind callback admits this same map row,
                // but the cleared latch must prevent another hit/mailbox add.
                session
                    .step_authored_model22_sub33340_eligible_targets(
                        wind.source_entity_index,
                    )
                    .unwrap();
                assert_eq!(session.consume_player_damage(), None);
                assert_eq!(
                    session.canonical_player_life_for_test(),
                    life_before - 1_000
                );
                assert_eq!(
                    session.entities()[usize::from(player_slot)].source_wind_spell_payload(),
                    1_000
                );
            }
        }
        // The same squared carrier selects the grounded inner/orbit branch
        // at 512 units. Its nearest negative must retain the inner turn.
        for distance in [511_u16, 512] {
            campaign.reset();
            let session = campaign.simulation_mut();
            let axis = Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            };
            let wind = session
                .fixture_world_objects_mut()
                .allocate_authored_model22(110, axis, axis)
                .unwrap();
            let player_slot = session.state.entity_index;
            let mut position = Position {
                x: axis.x.wrapping_add(distance),
                y: axis.y,
                z: 0,
            };
            position.z = session
                .canonical_terrain()
                .ground_height(position)
                .wrapping_add(2_048);
            session
                .set_entity_position(player_slot, position)
                .unwrap();
            {
                let target =
                    &mut session.session.state.live.arena.entities[usize::from(player_slot)];
                target.set_control_flags(target.control_flags & !0x1000_0000);
                target.set_yaw(0);
                target.set_source_word_30(0);
            }
            session
                .step_authored_model22_sub33340_eligible_targets(wind.source_entity_index)
                .unwrap();
            let target = &session.entities()[usize::from(player_slot)];
            let orbit_yaw = wrap_source_angle(
                i16::try_from(heading_for_positions(axis, position))
                    .unwrap()
                    .wrapping_add(591),
            );
            assert_eq!(target.yaw, if distance < 512 { 56 } else { orbit_yaw });
            assert_eq!(
                target.source_word_30(),
                if distance < 512 {
                    56
                } else {
                    orbit_yaw.cast_unsigned()
                }
            );
            assert_eq!(target.control_flags & 0x1000_0000 != 0, distance < 512);
            assert_eq!(session.consume_player_damage(), None);
        }
    }

    #[test]
    fn selected_cast_survives_player_movement_authority_sync() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("qualified campaign opens");
        for (flags, expected_hand) in [(0, 0), (0x40, 0x100)] {
            campaign.reset();
            campaign.step(
                PlayerCommand {
                    opcode: 6,
                    argument_1: 1,
                    flags,
                    ..PlayerCommand::default()
                },
                0,
            );
            let live = &campaign.simulation().session.state.live;
            let player = &live.arena.entities[usize::from(live.core.state.entity_index)];
            let caster = live.core.context.spell_fire.as_ref().unwrap().caster;
            assert_eq!(caster.control_flags & 0x300, expected_hand);
            assert_eq!(player.control_flags & 0x300, expected_hand);
            assert_eq!(
                live.shared_spells.player_entity.control_flags & 0x300,
                expected_hand
            );
            assert_eq!(player.mana, live.shared_spells.player_entity.mana);
            assert_eq!(player.mana, caster.mana);
            assert_eq!(
                player.mana_regen,
                live.shared_spells.player_entity.mana_regen
            );
            if flags != 0 {
                let holder = live
                    .shared_spells
                    .pickup(live.shared_spells.players()[0].enabled_spell_holders[1])
                    .unwrap();
                assert_eq!(player.mana_regen, -holder.mana_cost);
            }
            assert_eq!(
                live.arena.objects.possession_projectiles().is_empty(),
                flags == 0
            );
        }
    }

    #[test]
    fn spell_carry_repair_level_four_persistent_beyond_sight_uses_live_scheduler() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level4");
        let mut campaign =
            CampaignSession::open(root, CampaignSelection::ordinary(4).unwrap()).unwrap();
        let session = campaign.simulation_mut();
        // Isolated source group boundary, not an earned mission/playthrough.
        session.consume_authored_group(0, 0, 1).unwrap();
        session.consume_authored_group(0, 0, 3).unwrap();
        let pickup = *session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|row| row.authored_index == 102)
            .expect("authored group3 row102");
        assert_eq!((pickup.family, pickup.action), (12, 38));
        session
            .set_entity_position(session.state.entity_index, pickup.position)
            .unwrap();
        for _ in 0..5 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
        }
        let held = session.shared_spells().local_player().enabled_spell_holders[12];
        assert_eq!(held, pickup.source_entity_index);
        let holder = session.shared_spells().pickup(held).unwrap();
        assert_eq!((holder.model, holder.action), (12, 36));
        assert_eq!(
            session
                .shared_spells()
                .beyond_sight_state()
                .unwrap()
                .holder_entity_index,
            held
        );
        assert!(
            session
                .world_objects()
                .spell_replacements()
                .iter()
                .any(|row| row.family == 12 && row.active),
            "persistent acquisition must allocate the source replacement"
        );
    }

    #[test]
    fn spell_carry_repair_all_destination_holders_have_acquisition_and_active_state() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level3-day-block32-campaign-recipe-v2");
        let mut campaign = CampaignSession::open(root, CampaignSelection::LEVEL3).unwrap();
        let session = campaign.simulation_mut();
        session
            .apply_carried_spell_families(&[4, 6, 9, 11, 12], Some(12))
            .unwrap();
        for family in [4, 6, 9, 11, 12] {
            let slot =
                session.shared_spells().local_player().enabled_spell_holders[usize::from(family)];
            let holder = session.shared_spells().pickup(slot).unwrap();
            assert_eq!(
                (holder.class, holder.model, holder.action),
                (15, family, family * 3)
            );
            assert!(
                session
                    .shared_spells()
                    .acquisition_states()
                    .iter()
                    .any(|state| state.family == family)
            );
        }
        assert!(session.shared_spells().shield_state().is_some());
        assert!(session.shared_spells().invisible_state().is_some());
        assert!(session.shared_spells().beyond_sight_state().is_some());
        for _ in 0..4 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
        }
    }

    #[test]
    fn mission_four_meteor_reward_reaches_acquisition_and_live_holder_dispatch() {
        use crate::campaign::backend::{
            Mc2CampaignAdapter, Mc2CampaignBackend, Mc2CampaignInputs, load_mc2_campaign,
        };
        use crate::game_session::{GameCommand, GameSession, SessionGuard, SpellAvailability};
        let guard = |game: &GameSession<Mc2CampaignBackend>| {
            let identity = game.identity();
            SessionGuard { session_id: identity.session_id, generation: identity.generation,
                expected_tick: identity.tick }
        };
        let root = std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj")
            },
            std::path::PathBuf::from,
        );
        let package = root.join("level4");
        let catalog = crate::game_definition::default_catalog().unwrap();
        let definition = load_mc2_campaign(&package, &catalog).unwrap();
        let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition),
            91, Mc2CampaignInputs::new(&package)).expect("actual Arachnium semantic session opens");
        let campaign = game.backend_mut().compatibility_campaign_mut_for_test();
        let creature_bindings = campaign.definition().authored_creature_entity_bindings();
        let spider = campaign
            .definition()
            .level_definition()
            .entity(&creature_bindings[&137])
            .expect("authored Spider has an immutable semantic join");
        assert_eq!(
            spider.position_access(),
            crate::level_definition::LevelEntityPositionAccess::ReadOnly
        );
        assert_eq!(spider.creature_health().unwrap().max_life(), 5500);
        let session = campaign.simulation_mut();
        // Diagnostic at the authored group boundary, not earned mission progress.
        session
            .consume_authored_group(0, 0, 6)
            .expect("source group6 admits its Meteor reward");
        let ring = session
            .entities()
            .iter()
            .find(|row| row.active && (row.class, row.model, row.action) == (10, 11, 11))
            .expect("the same authored group produces its lowering-ring controller");
        let (ring_slot, ring_life) = (ring.index, ring.life);
        let pickup = session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|row| row.authored_index == 255)
            .copied()
            .expect("actual row255 is materialized");
        assert_eq!((pickup.family, pickup.action), (9, 28));
        assert_eq!(
            session.spell_kind_for_source_slot(pickup.source_entity_index),
            Some(SpellKind::Meteor)
        );
        let player = session.state.entity_index;
        session
            .set_entity_position(player, pickup.position)
            .unwrap();
        let visits = usize::from((4_u8.wrapping_sub(pickup.phase & 3)) & 3) + 1;
        for _ in 0..visits {
            game.step(guard(&game), GameCommand::default()).unwrap();
            let session = game.backend().compatibility_campaign().simulation();
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "real pickup source visits must remain dispatchable: {:?}",
                session.dispatch_events()
            );
        }
        let session = game.backend().compatibility_campaign().simulation();
        assert!(
            session.entities()[usize::from(ring_slot)].life < ring_life,
            "authored lowering ring reaches the existing terrain callback"
        );
        let holder = session
            .shared_spells()
            .pickup(pickup.source_entity_index)
            .unwrap();
        assert_eq!(
            (
                holder.model,
                holder.action,
                holder.source_spell_parent_entity_index()
            ),
            (9, 27, player)
        );
        assert_eq!(
            (holder.max_mana, holder.mana_regen, holder.activation_value),
            // Actual loaded SPELLS.DAT family9/tier0, after SetDefaultSpells.
            (6000, 40000, 3)
        );
        let phase = holder.phase;
        game.step(guard(&game), GameCommand::default()).unwrap();
        let session = game.backend().compatibility_campaign().simulation();
        let holder = session
            .shared_spells()
            .pickup(pickup.source_entity_index)
            .unwrap();
        assert_eq!((holder.action, holder.phase), (27, phase.wrapping_add(1)));
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "acquired Meteor dispatches its active owner without changing objectives"
        );
        assert_eq!(
            session.players()[0].enabled_spell_holders[9],
            pickup.source_entity_index
        );

        // Stage only the upstream Castle/resource boundary. Acquisition and
        // both casts still cross the one GameSession command authority;
        // this is controlled consumer evidence, not earned mission progress.
        let baseline_life = session.entities()[usize::from(player)].life;
        let castle = {
            let session = game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut();
            let position = session.state.position;
            session.fixture_world_objects_mut().build_castle(position, player)
                .expect("the real owner can construct the Castle prerequisite")
        };
        let stage_resources = |game: &mut GameSession<Mc2CampaignBackend>, castle_mana, mana, life| {
            let session = game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut();
            assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, castle_mana));
            let live = &mut session.session.state.live;
            for row in &mut live.shared_spells.player_entities {
                if row.index == player { row.set_mana(mana); row.set_mana_regen(0); row.set_life(life); }
            }
            live.shared_spells.player_entity.set_mana(mana);
            live.shared_spells.player_entity.set_mana_regen(0);
            live.shared_spells.player_entity.set_life(life);
            live.shared_spells.caster.mana = mana;
            live.shared_spells.player_mana = mana;
            live.arena.entities[usize::from(player)].set_mana(mana);
            live.arena.entities[usize::from(player)].set_mana_regen(0);
            live.arena.entities[usize::from(player)].set_life(life);
            live.player_life = life;
            if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = mana; }
        };
        let meteor_id = crate::game_definition::SemanticId::parse("spell.meteor").unwrap();
        let observe = |game: &GameSession<Mc2CampaignBackend>| {
            let before = game.snapshot();
            assert_eq!(before, game.snapshot(), "spell observations must not tick, mutate or draw RNG");
            before.value.player_spells.iter().find(|spell| spell.id == meteor_id).unwrap().clone()
        };
        stage_resources(&mut game, 39_999, 6_000, baseline_life);
        assert_eq!(observe(&game).availability, SpellAvailability::InsufficientMana);
        game.step(guard(&game), GameCommand { select_spell: Some(meteor_id.clone()),
            cast_selected: true, ..GameCommand::default() }).unwrap();
        let session = game.backend().compatibility_campaign().simulation();
        assert!(!session.entities().iter().any(|row| row.active
            && (row.class, row.model, row.action) == (9, 3, 3)
            && u16::from_le_bytes([row.record[42], row.record[43]]) == pickup.source_entity_index),
            "one-below Castle mana must reject the actual semantic cast");
        assert_eq!(session.shared_spells().pickup(pickup.source_entity_index).unwrap().active_value, 0);
        stage_resources(&mut game, 40_000, 5_999, baseline_life);
        assert_eq!(observe(&game).availability, SpellAvailability::InsufficientMana);
        stage_resources(&mut game, 40_000, 6_000, -1);
        let dead_owner = observe(&game);
        assert!(dead_owner.acquired);
        assert_eq!(dead_owner.availability, SpellAvailability::InvalidCaster);
        stage_resources(&mut game, 40_000, 6_000, baseline_life);
        let ready = observe(&game);
        assert!(ready.acquired);
        assert_eq!(ready.availability, SpellAvailability::Ready);
        let result = game.step(guard(&game), GameCommand { select_spell: Some(meteor_id.clone()),
            cast_selected: true, ..GameCommand::default() }).unwrap();
        assert!(result.value.player_spells.iter().any(|spell| spell.id == meteor_id && spell.selected));
        let session = game.backend().compatibility_campaign().simulation();
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "semantic Meteor emission must dispatch: {:?}", session.dispatch_events());
        assert!(session.entities().iter().any(|row| row.active
            && (row.class, row.model, row.action) == (9, 3, 3)
            && u16::from_le_bytes([row.record[42], row.record[43]]) == pickup.source_entity_index),
            "an admitted public semantic cast must emit its actual Meteor projectile");
    }

    #[test]
    fn semantic_speed_pickup_becomes_the_same_held_spell_and_rejects_family_divergence() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();

        // Group 11's natural Archer-absence countdown is a separate proven
        // producer. Stage only that package activation boundary here; the
        // ordinary source scheduler owns pickup cadence and acquisition.
        session
            .consume_authored_group(0, 0, 11)
            .expect("real package group 11 materializes its Speed pickup");
        let pickup = session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|source| source.authored_index == 100)
            .copied()
            .expect("package row 100 is a live spell pickup");
        assert_ne!(pickup.source_entity_index, 75, "the authored source uses an independent slot");
        assert_eq!(
            session.spell_kind_for_source_slot(pickup.source_entity_index),
            Some(SpellKind::Speed)
        );
        assert_eq!((pickup.family, pickup.action), (3, 10));

        let player_entity_index = session.state.entity_index;
        session
            .set_entity_position(player_entity_index, pickup.position)
            .expect("stage the real player at the real package pickup position");
        let turns_until_cadence = usize::from((4_u8.wrapping_sub(pickup.phase & 3)) & 3) + 1;
        for _ in 1..turns_until_cadence {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::SpellAcquisition {
                    source_slot,
                    family: 3,
                    result: None,
                    ..
                } if *source_slot == pickup.source_entity_index
            )));
            let live = session
                .shared_spells()
                .pickup(pickup.source_entity_index)
                .expect("off-cadence pickup remains live");
            assert_eq!((live.model, live.action), (3, 10));
            assert_eq!(session.players()[0].enabled_spell_holders[3], 0);
            assert!(
                session
                    .campaign_entity_presentations(0)
                    .unwrap()
                    .iter()
                    .any(|row| row.entity_index == pickup.source_entity_index),
                "the published, available Speed pickup has a world sprite"
            );
        }

        session.step_outer_turn(PlayerCommand::default(), 0);
        let acquired = session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    source_slot,
                    family: 3,
                    result: Some(outcome),
                    ..
                } if *source_slot == pickup.source_entity_index => Some(*outcome),
                _ => None,
            })
            .expect("the qualifying source visit acquires the package Speed pickup");
        assert_eq!(
            (
                acquired.source_slot,
                acquired.family,
                acquired.holder_action,
                acquired.parent_entity_index,
            ),
            (pickup.source_entity_index, 3, 9, player_entity_index)
        );
        let holder = session
            .shared_spells()
            .pickup(pickup.source_entity_index)
            .expect("the acquired spell preserves the pickup entity");
        assert_eq!(
            (holder.index, holder.model, holder.action),
            (pickup.source_entity_index, 3, 9)
        );
        assert_eq!(
            session.players()[0].enabled_spell_holders[3],
            pickup.source_entity_index
        );
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );

        let acquired_phase = holder.phase;
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != pickup.source_entity_index),
            "acquisition hides the pickup without deleting the held spell"
        );
        session.step_outer_turn(PlayerCommand::default(), 0);
        let holder = session
            .shared_spells()
            .pickup(pickup.source_entity_index)
            .expect("the following action-9 visit retains the same holder");
        assert_eq!((holder.model, holder.action), (3, 9));
        assert_eq!(holder.phase, acquired_phase.wrapping_add(1));
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );

        // Continue from the same owner-authored acquired holder. Carried
        // progression and Castle resources are explicit late-entry controls,
        // not claims that this scenario earned those resources or tiers.
        let acquired_for_tiers = session.clone();
        let speed_ui = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 3)
            .expect("Speed has a source menu entry") as i8;
        for tier in 0_u8..=2 {
            let mut live = acquired_for_tiers.clone();
            let holder_slot = pickup.source_entity_index;
            let holder_handle = live.source_arena().handle(holder_slot).unwrap();
            live.apply_carried_spell_progression(&[CarriedSpellProgress {
                family: 3,
                persistent_experience: crate::native_world::SPELL_TIER_THRESHOLDS[3][2],
                runtime_experience: 0,
                unlocked_tier: 2,
                selected_tier: tier as i8,
            }])
            .expect("controlled carried Speed progression");
            live.step_outer_turn(
                PlayerCommand {
                    opcode: 31,
                    argument_1: speed_ui,
                    argument_2: tier as i8,
                    ..PlayerCommand::default()
                },
                0,
            );
            let holder = live.shared_spells().pickup(holder_slot).unwrap();
            let profile = crate::spell_activation::spell_tier_profile(3, tier).unwrap();
            assert_eq!(holder.level_gate, tier as i8);
            assert_eq!(holder.subspell_index, profile.subspell_index);
            assert_eq!(holder.activation_value, profile.word_0x30);
            assert_eq!(holder.max_mana, profile.max_mana);

            let castle_position = available_castle_upgrade_site(&live, player_entity_index, 6);
            let castle = live
                .fixture_world_objects_mut()
                .build_castle(castle_position, player_entity_index)
                .expect("controlled source Castle constructor");
            {
                let mut economy = live.fixture_world_objects_mut();
                for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
                    economy.set_castle_stage_footprint(stage, footprint);
                }
                let root = economy.castle_at_mut(castle).unwrap();
                root.level = 6;
                root.action = 5;
                root.build_state = 0;
                assert!(economy.step_castle_action(castle));
                assert_eq!(economy.castle_at(castle).unwrap().level, 7);
                // SetSpell reads the Castle threshold separately from the
                // player's cast price (loaded SPELLS.DAT family 3).
                let required_castle_mana = profile.mana_regen.max(profile.max_mana * 2);
                assert!(economy.castle_at(castle).unwrap().mana_capacity >= required_castle_mana);
                assert!(economy.set_castle_mana_prerequisite_for_test(castle, required_castle_mana));
            }
            live.session.state.live.sync_castle_player_relations();
            live.fixture_shared_spells_mut()
                .set_local_player_mana_for_test(profile.max_mana * 2);
            live.session.state.live.arena.entities[usize::from(player_entity_index)]
                .set_mana(profile.max_mana * 2);
            if let Some(fire) = live.session.state.live.core.context.spell_fire.as_mut() {
                fire.caster.mana = profile.max_mana * 2;
            }
            let safe = Position {
                x: 0x6000,
                y: 0x6000,
                z: 10_000,
            };
            live.set_entity_position(player_entity_index, safe)
                .unwrap();
            // Real reverse input establishes the sign before the cast;
            // the following no-movement command clears speed_changed.
            for _ in 0..64 {
                if live.state.target_speed < 0 {
                    break;
                }
                live.step_outer_turn(
                    PlayerCommand {
                        flags: 2,
                        ..PlayerCommand::default()
                    },
                    0,
                );
            }
            assert!(
                live.state.target_speed < 0,
                "reverse input must establish Speed direction"
            );
            let parent = live.entities()[usize::from(player_entity_index)].clone();
            let minimum_speed = parent.minimum_speed();
            let player = live
                .players()
                .iter()
                .find(|row| row.entity_index == player_entity_index)
                .unwrap();
            let fire_flag = if player.left_spell_slot == 3 {
                0x10
            } else if player.right_spell_slot == 3 {
                0x20
            } else {
                panic!("the acquired Speed holder must remain in a real hand");
            };
            let mut unaffordable = live.clone();
            unaffordable
                .fixture_shared_spells_mut()
                .set_local_player_mana_for_test(0);
            unaffordable.session.state.live.arena.entities[usize::from(player_entity_index)]
                .set_mana(0);
            if let Some(fire) = unaffordable
                .session
                .state
                .live
                .core
                .context
                .spell_fire
                .as_mut()
            {
                fire.caster.mana = 0;
            }
            unaffordable.step_outer_turn(
                PlayerCommand {
                    flags: fire_flag,
                    ..PlayerCommand::default()
                },
                0,
            );
            assert_eq!(
                unaffordable
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .active_value,
                0,
                "tier {tier} must refuse an unaffordable public cast"
            );

            let prior_trails = live
                .world_objects()
                .speed_trails()
                .iter()
                .filter(|row| row.active && row.source_id == parent.source_id)
                .map(|row| row.source_entity_index)
                .collect::<Vec<_>>();
            let cast_phase = live.shared_spells().pickup(holder_slot).unwrap().phase;
            live.step_outer_turn(
                PlayerCommand {
                    flags: fire_flag,
                    ..PlayerCommand::default()
                },
                0,
            );
            let first_phase = if holder_slot < player_entity_index {
                let armed = live.shared_spells().pickup(holder_slot).unwrap();
                assert_eq!(armed.active_value, profile.word_0x30 as i16);
                let phase = armed.phase;
                live.step_outer_turn(PlayerCommand::default(), 0);
                phase
            } else {
                cast_phase
            };
            let first = live.shared_spells().pickup(holder_slot).unwrap();
            assert_eq!(first.active_value, profile.word_0x30 as i16 - 1);
            let expected_first =
                -minimum_speed * (i16::try_from(profile.subspell_index).unwrap() + 1);
            assert_eq!(
                live.state.target_speed, expected_first,
                "tier {tier} first Speed pulse"
            );
            assert_eq!(live.state.actual_speed, expected_first);
            let mut trail = live
                .world_objects()
                .speed_trails()
                .iter()
                .find(|row| {
                    row.active
                        && row.source_id == parent.source_id
                        && !prior_trails.contains(&row.source_entity_index)
                })
                .copied()
                .map(|row| (row, first_phase));
            for _ in 0..4 {
                if trail.is_some() {
                    break;
                }
                let phase = live.shared_spells().pickup(holder_slot).unwrap().phase;
                live.step_outer_turn(PlayerCommand::default(), 0);
                trail = live
                    .world_objects()
                    .speed_trails()
                    .iter()
                    .find(|row| {
                        row.active
                            && row.source_id == parent.source_id
                            && !prior_trails.contains(&row.source_entity_index)
                    })
                    .copied()
                    .map(|row| (row, phase));
            }
            let (trail, trail_phase) =
                trail.expect("real Speed holder must produce a source trail on cadence");
            assert_eq!(trail_phase & 3, 0);
            assert_eq!((trail.class, trail.model, trail.action), (10, 2, 2));
            assert_eq!(trail.source_id, parent.source_id);
            assert_eq!(trail.control_flags & 0x0002_0001, 0x0002_0001);
            assert!(
                !live
                    .source_arena()
                    .objects
                    .map_chains
                    .is_linked(trail.source_entity_index)
            );
            assert!(
                live.campaign_entity_presentations(live.state.yaw)
                    .unwrap()
                    .iter()
                    .all(|row| row.entity_index != trail.source_entity_index)
            );
            let trail_handle = live
                .source_arena()
                .handle(trail.source_entity_index)
                .unwrap();

            let next_tier = if tier == 2 { 1 } else { tier + 1 };
            live.step_outer_turn(
                PlayerCommand {
                    opcode: 31,
                    argument_1: speed_ui,
                    argument_2: next_tier as i8,
                    ..PlayerCommand::default()
                },
                0,
            );
            let queued = live.shared_spells().pickup(holder_slot).unwrap();
            assert!(queued.active_value > 0);
            assert_eq!(
                u16::from_le_bytes([queued.record[48], queued.record[49]]),
                u16::from(next_tier) + 1
            );
            let expected_sustain = -minimum_speed * i16::try_from(profile.subspell_index).unwrap();
            assert_eq!(
                live.state.target_speed, expected_sustain,
                "tier {tier} later Speed pulse"
            );
            assert_eq!(live.state.actual_speed, expected_sustain);
            let duration = usize::from(profile.word_0x30);
            for _ in 0..=duration {
                if live
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .active_value
                    == 0
                {
                    break;
                }
                live.set_entity_position(player_entity_index, safe)
                    .unwrap();
                live.step_outer_turn(PlayerCommand::default(), 0);
            }
            let expired = live.shared_spells().pickup(holder_slot).unwrap();
            assert_eq!(
                expired.active_value, 0,
                "tier {tier} expires through source visits"
            );
            assert_eq!(expired.level_gate, next_tier as i8);
            assert_eq!(
                u16::from_le_bytes([expired.record[48], expired.record[49]]),
                0
            );
            assert_eq!(live.state.target_speed, -minimum_speed);
            assert_eq!(live.source_arena().handle(holder_slot), Some(holder_handle));
            assert!(
                live.source_arena().resolve(trail_handle).is_none(),
                "source trail must hide and be reclaimed"
            );
        }

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);

        let mut mismatch = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor reopens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        mismatch_session
            .consume_authored_group(0, 0, 11)
            .expect("real package group 11 materializes for the planted negative");
        let mismatch_slot = mismatch_session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|source| source.authored_index == 100)
            .map(|source| source.source_entity_index)
            .expect("the semantic Speed pickup has a source slot");
        let mut mismatch_economy = mismatch_session.fixture_world_objects_mut();
        let source = mismatch_economy
            .spell_pickups
            .iter_mut()
            .find(|source| source.source_entity_index == mismatch_slot)
            .expect("the package spell remains in the shared arena");
        source.family = 6;
        source.action = 19;

        mismatch_session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            mismatch_session
                .dispatch_events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::Error {
                        source_slot,
                        message,
                        ..
                    } if *source_slot == mismatch_slot
                        && message.contains("semantic speed")
                        && message.contains("family 6")
                ))
        );
        assert_eq!(mismatch_session.players()[0].enabled_spell_holders[3], 0);
    }

    #[test]
    fn cf14_level3_spell_pickups_share_one_entity_and_player_authority() {
        for (source_slot, family, pickup_action, active_action) in
            [(124_u16, 6_u8, 19_u8, 18_u8), (126, 11, 34, 33)]
        {
            let package = level_three_descriptor_fixture_path();
            let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
                .expect("qualified Level 3 descriptor opens");
            let baseline_hash = campaign.state_hash();
            let player_entity_index = campaign
                .simulation()
                .session
                .state
                .live
                .core
                .state
                .entity_index;
            let baseline_pickup = campaign.simulation().session.state.live.arena.entities
                [usize::from(source_slot)]
            .clone();
            assert_eq!(
                (
                    baseline_pickup.class,
                    baseline_pickup.model,
                    baseline_pickup.action
                ),
                (15, family, pickup_action)
            );
            let baseline_player = campaign
                .simulation()
                .session
                .state
                .live
                .core
                .players
                .iter()
                .find(|player| player.entity_index == player_entity_index)
                .cloned()
                .expect("local Level 3 player row");
            let family_index = usize::from(family);
            let unchanged_offsets = [398, 424, 450, 502, 528];

            campaign
                .simulation_mut()
                .set_entity_position(player_entity_index, baseline_pickup.position)
                .expect("public local-player input reaches the pickup position");
            for _ in 0..4 {
                let _ = campaign.step(PlayerCommand::default(), 0);
                if campaign.simulation().session.state.live.arena.entities
                    [usize::from(source_slot)]
                .action
                    == active_action
                {
                    break;
                }
            }

            let live = &campaign.simulation().session.state.live;
            let raw_pickup = &live.arena.entities[usize::from(source_slot)];
            let typed_pickup = live
                .shared_spells
                .pickups()
                .iter()
                .find(|pickup| pickup.index == source_slot)
                .expect("typed pickup projection remains addressable");
            assert_eq!(raw_pickup.action, active_action);
            assert_eq!(raw_pickup.record_bytes(), typed_pickup.record_bytes());
            let canonical_player = live
                .core
                .players
                .iter()
                .find(|player| player.entity_index == player_entity_index)
                .expect("canonical local player remains addressable");
            let shared_player = live
                .shared_spells
                .players()
                .iter()
                .find(|player| player.entity_index == player_entity_index)
                .expect("shared local player remains addressable");
            assert_eq!(
                canonical_player.record_bytes(),
                shared_player.record_bytes()
            );
            assert_eq!(
                canonical_player.enabled_spell_holders[family_index],
                source_slot
            );
            assert_eq!(canonical_player.acquired_spell_flags[family_index], 1);
            assert_eq!(canonical_player.record_bytes()[476 + family_index], 1);
            assert_eq!(canonical_player.left_spell_slot_raw, i16::from(family));
            assert_eq!(
                canonical_player.left_subspell_index,
                baseline_player.family_selected_tiers[family_index]
            );
            for offset in unchanged_offsets {
                assert_eq!(
                    canonical_player.record_bytes()[offset + family_index],
                    baseline_player.record_bytes()[offset + family_index],
                    "sub_68FF0 must not write compact player offset {} for family {family}",
                    offset + family_index
                );
            }

            let effects = campaign
                .effects_after(
                    crate::campaign::journal::EffectCursor {
                        generation: campaign.generation(),
                        next_sequence: 0,
                    },
                    16_384,
                )
                .expect("pickup journal")
                .records;
            let sound_sequence = effects
                .iter()
                .find_map(|record| match record.effect {
                    crate::campaign::journal::CampaignEffect::Flight(
                        crate::FlightEvent::PrepareSound {
                            entity_index,
                            player_index: -1,
                            sound_id: 18,
                            ..
                        },
                    ) if entity_index == player_entity_index => Some(record.sequence),
                    _ => None,
                })
                .expect("source pickup sound 18");
            let acquisition_sequence = effects
                .iter()
                .find_map(|record| match record.effect {
                    crate::campaign::journal::CampaignEffect::SharedSpell(
                        SpellEvent::SpellAcquired {
                            source_slot: event_slot,
                            family: event_family,
                            ..
                        },
                    ) if event_slot == source_slot && event_family == family => {
                        Some(record.sequence)
                    }
                    _ => None,
                })
                .expect("typed spell-acquisition receipt");
            assert!(sound_sequence < acquisition_sequence);

            let phase_before = raw_pickup.phase;
            let timer_before = u16::from_le_bytes(
                raw_pickup.record_bytes()[58..60]
                    .try_into()
                    .expect("pickup timer bytes"),
            );
            let _ = campaign.step(PlayerCommand::default(), 0);
            let raw_pickup = &campaign.simulation().session.state.live.arena.entities
                [usize::from(source_slot)];
            assert_eq!(raw_pickup.action, active_action);
            assert_eq!(raw_pickup.phase, phase_before.wrapping_add(1));
            assert_eq!(
                u16::from_le_bytes(
                    raw_pickup.record_bytes()[58..60]
                        .try_into()
                        .expect("pickup timer bytes")
                ),
                timer_before.wrapping_sub(1)
            );

            campaign.reset();
            assert_eq!(campaign.state_hash(), baseline_hash);
            assert!(
                campaign
                    .effects_after(
                        crate::campaign::journal::EffectCursor {
                            generation: campaign.generation(),
                            next_sequence: 0,
                        },
                        1,
                    )
                    .expect("reset pickup journal")
                    .records
                    .is_empty()
            );
            let reset_live = &campaign.simulation().session.state.live;
            assert_eq!(
                reset_live.arena.entities[usize::from(source_slot)].record_bytes(),
                baseline_pickup.record_bytes()
            );
            assert_eq!(
                reset_live
                    .core
                    .players
                    .iter()
                    .find(|player| player.entity_index == player_entity_index)
                    .expect("reset local player")
                    .record_bytes(),
                baseline_player.record_bytes()
            );
        }
    }

    #[test]
    fn level_three_player_upkeep_syncs_canonical_life_before_one_fireball_damage() {
        const DRAGON_SLOT: u16 = 119;
        const DRAGON_FIREBALL_DAMAGE: u16 = 500;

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
        let player_position = campaign.simulation().session.state.live.core.state.position;
        {
            let live = &mut campaign.simulation_mut().session.state.live;
            live.player_life = 2_000;
            live.shared_spells.set_player_entity_life(2_000);
            live.arena.entities[usize::from(player_entity_index)].set_life(2_000);
        }

        // The first source visit selects the outdoor max_life/2000 upkeep;
        // the following visit applies that exact five-point rate.
        let _ = campaign.step(PlayerCommand::default(), 0);
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            (
                live.player_life,
                live.shared_spells.player_entity.life,
                live.arena.entities[usize::from(player_entity_index)].life,
            ),
            (2_005, 2_005, 2_005),
            "source upkeep must publish the single player life to every damage carrier"
        );

        let hit = |campaign: &mut CampaignSession, position| {
            campaign.simulation_mut().apply_class10_model0_damage(economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index: DRAGON_SLOT,
                payload: DRAGON_FIREBALL_DAMAGE,
                position,
            });
        };
        // The first 100 player visits are protected even outdoors. Verify the
        // blocked hit, then deliver the same pulse after natural expiry.
        assert_eq!(live.player_protection_ticks, 98);
        hit(&mut campaign, player_position);
        for remaining in (0..98).rev() {
            let _ = campaign.step(PlayerCommand::default(), 0);
            let live = &campaign.simulation().session.state.live;
            assert_eq!(live.player_protection_ticks, remaining);
            if remaining == 97 {
                assert_eq!(live.player_life, 2_010);
            }
        }
        let live = &campaign.simulation().session.state.live;
        let before_hit = live.player_life;
        let position = live.core.state.position;
        hit(&mut campaign, position);
        let player = &campaign.simulation().session.state.live.arena.entities
            [usize::from(player_entity_index)];
        assert_eq!(
            (
                player.source_upkeep_payload(),
                player.source_upkeep_word_62()
            ),
            (i32::from(DRAGON_FIREBALL_DAMAGE), DRAGON_SLOT)
        );

        let events_before = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .events
            .len();
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            (
                live.player_life,
                live.shared_spells.player_entity.life,
                live.arena.entities[usize::from(player_entity_index)].life,
            ),
            (before_hit - 500, before_hit - 500, before_hit - 500),
            "one 500 pulse starts the source cooldown before same-visit outdoor upkeep"
        );
        assert_eq!(
            live.arena.events[events_before..]
                .iter()
                .filter(|event| matches!(
                    event,
                    EconomyEvent::DamageApplied {
                        target_entity_index,
                        attacker_entity_index: DRAGON_SLOT,
                        damage: 500,
                        lethal: false,
                    } if *target_entity_index == player_entity_index
                ))
                .count(),
            1
        );

        let mut protected = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 Castle-protection descriptor opens");
        let protected_player = protected
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;
        let protected_terrain = protected.simulation().session.state.live.terrain.clone();
        let protected_position = {
            let live = &mut protected.simulation_mut().session.state.live;
            let castle_slot = live
                .arena
                .build_castle(
                    live.core.state.position,
                    protected_player,
                    &protected_terrain,
                )
                .expect("focused Castle protection root");
            let castle = live.arena.castle.first_mut().expect("focused Castle root");
            assert_eq!(castle.source_entity_index, castle_slot);
            castle.shift_yaw = -8_192;
            castle.shift_pitch = 1_664;
            castle.shift_roll = 1_664;
            castle.shift_fov = 0x4000;
            crate::Position {
                x: castle.position.x,
                y: castle.position.y,
                z: castle.position.z.wrapping_add(1_000),
            }
        };
        {
            let live = &mut protected.simulation_mut().session.state.live;
            live.core.state.position = protected_position;
            let set_player = |entity: &mut EntitySnapshot| {
                entity.record[86..88].copy_from_slice(&100_i16.to_le_bytes());
                entity.record[88..90].copy_from_slice(&121_i16.to_le_bytes());
                entity.record[90..92].copy_from_slice(&121_i16.to_le_bytes());
                entity.record[92..94].copy_from_slice(&100_i16.to_le_bytes());
                entity.set_position(protected_position);
            };
            set_player(&mut live.shared_spells.player_entity);
            live.shared_spells.player_entities[0] = live.shared_spells.player_entity.clone();
            set_player(&mut live.arena.entities[usize::from(protected_player)]);
        }
        let _ = protected.step(PlayerCommand::default(), 0);
        {
            let live = &mut protected.simulation_mut().session.state.live;
            assert!(
                live.arena
                    .player_castle_shift_aabb_overlap(&live.shared_spells.player_entity)
            );
            assert_eq!(
                live.shared_spells.player_life_regen,
                live.shared_spells.player_entity.max_life / 250
            );
            live.player_life = 2_000;
            live.shared_spells.set_player_entity_life(2_000);
            live.arena.entities[usize::from(protected_player)].set_life(2_000);
        }
        protected
            .simulation_mut()
            .apply_class10_model0_damage(economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index: DRAGON_SLOT,
                payload: DRAGON_FIREBALL_DAMAGE,
                position: protected_position,
            });
        let protected_events_before = protected
            .simulation()
            .session
            .state
            .live
            .arena
            .events
            .len();
        let _ = protected.step(PlayerCommand::default(), 0);
        let live = &protected.simulation().session.state.live;
        let castle_slot = live.arena.player_castle_entity_index();
        assert_eq!(
            (
                live.player_life,
                live.shared_spells.player_entity.life,
                live.arena.entities[usize::from(protected_player)].life,
            ),
            (2_040, 2_040, 2_040),
            "an overlapping Castle receives the hostile mailbox before player upkeep"
        );
        assert_eq!(
            live.arena.events[protected_events_before..]
                .iter()
                .filter(|event| matches!(
                    event,
                    EconomyEvent::DamageApplied {
                        target_entity_index,
                        attacker_entity_index: DRAGON_SLOT,
                        ..
                    } if *target_entity_index == protected_player
                ))
                .count(),
            0,
            "Castle overlap must suppress the player damage consumer"
        );
        assert!(
            live.arena.events[protected_events_before..]
                .iter()
                .any(|event| matches!(
                    event,
                    EconomyEvent::DamageApplied {
                        target_entity_index,
                        attacker_entity_index: DRAGON_SLOT,
                        damage,
                        lethal: false,
                    } if *target_entity_index == castle_slot && *damage >= 500
                )),
            "the transferred hostile mailbox must reach the Castle damage consumer"
        );
    }

    #[test]
    fn cf14_level3_reach_bees_morph_and_final_dragons_follow_package_order() {
        const REACH_GATE_SLOT: u16 = 129;
        const FINAL_GATE_SLOT: u16 = 132;
        const REACH_STAGE: usize = 3;
        const BEE_STAGE: usize = 4;
        const BEE_ROWS: [u16; 6] = [149, 150, 152, 153, 154, 155];
        const FINAL_DRAGON_ROWS: [u16; 3] = [128, 131, 132];

        #[track_caller]
        fn step_with_command(campaign: &mut CampaignSession, command: PlayerCommand) {
            let _ = campaign.step(command, 0);
            assert!(
                campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "Level 3 final-chain dispatch errors: {:?}",
                campaign.simulation().dispatch_events()
            );
        }

        #[track_caller]
        fn step(campaign: &mut CampaignSession) {
            step_with_command(campaign, PlayerCommand::default());
        }

        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let baseline_hash = campaign.state_hash();
        let player_entity_index = campaign
            .simulation()
            .session
            .state
            .live
            .core
            .state
            .entity_index;

        // Skeleton, Dragon, and Castle-mana behavior are proven separately.
        // Stage only those upstream objective results; this test begins at
        // the real reach-location predicate and retains every later producer,
        // numeric callback, objective pause, constructor, and acquisition.
        {
            let runtime = &mut campaign.simulation_mut().session.state.live.core.runtime;
            for stage_index in 0..REACH_STAGE {
                runtime.set_objective_stage_selector_for(0, stage_index, 2);
            }
            runtime.set_objective_text_selector_for(0, REACH_STAGE);
        }

        let target = Position {
            x: 110_u16.wrapping_mul(256),
            y: 110_u16.wrapping_mul(256),
            z: campaign
                .simulation()
                .session
                .state
                .live
                .core
                .state
                .position
                .z,
        };
        let outside = Position {
            x: target.x.wrapping_add(
                u16::try_from(LEVEL2_OBJECTIVE_POINT_RADIUS + 1)
                    .expect("Level 3 objective radius fits u16"),
            ),
            ..target
        };
        campaign
            .simulation_mut()
            .set_entity_position(player_entity_index, outside)
            .expect("stage the real player just outside the reach radius");
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            live.core.runtime.objectives[0].stage_selectors[REACH_STAGE],
            1
        );
        assert!(live.arena.objects.bee_creatures().is_empty());
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 3, .. }
                ))
        );

        campaign
            .simulation_mut()
            .set_entity_position(player_entity_index, target)
            .expect("move the real player onto the package reach point");
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            live.core.runtime.objectives[0].stage_selectors[REACH_STAGE],
            2
        );
        assert_eq!(
            live.core.runtime.objectives[0].text_selector,
            BEE_STAGE as u8
        );
        assert!(live.arena.objects.bee_creatures().is_empty());
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 3, .. }
                ))
        );

        // Objective evaluation is post-pass. The imported model-32 gate sees
        // the completed selector only on the following numeric visit, then
        // synchronously constructs the six package Bees in authored order.
        step(&mut campaign);
        let events = campaign.simulation().dispatch_events();
        assert!(events.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: REACH_GATE_SLOT,
                group: 3,
                authored_indices,
                ..
            } if authored_indices.as_ref() == BEE_ROWS
        )));
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            live.core.runtime.objectives[0].stage_selectors[BEE_STAGE],
            1
        );
        let bees = live.arena.objects.bee_creatures();
        assert_eq!(
            bees.iter()
                .filter_map(BeeCreatureRuntime::authored_index)
                .collect::<Vec<_>>(),
            BEE_ROWS
        );
        let bee_slots = bees
            .iter()
            .map(|source| source.source_entity_index)
            .collect::<Vec<_>>();
        assert!(
            bee_slots.windows(2).all(|slots| slots[0] < slots[1]),
            "the shared allocator assigns the package rows in authored order: {bee_slots:?}"
        );
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        for (constructor_phase, bee) in bees.iter().enumerate() {
            let visited = bee.source_entity_index > REACH_GATE_SLOT;
            assert_eq!(
                (
                    bee.source_entity_index,
                    bee.action,
                    bee.stage_var1,
                    bee.stage_var2,
                    bee.stage_target,
                    bee.source_byte_3e,
                ),
                (
                    bee_slots[constructor_phase],
                    23,
                    3,
                    2,
                    Some(Position {
                        x: 111_u16.wrapping_mul(256),
                        y: 142_u16.wrapping_mul(256),
                        z: 0,
                    }),
                    u8::try_from(constructor_phase)
                        .expect("six Bee phases fit u8")
                        .wrapping_add(u8::from(visited)),
                )
            );
            assert_eq!(
                receipts.iter().any(|receipt| matches!(
                    receipt,
                    ScheduleReceipt::CallbackCompleted { slot, .. }
                        if *slot == bee.source_entity_index
                )),
                visited
            );
            assert_eq!(
                receipts.iter().any(|receipt| matches!(
                    receipt,
                    ScheduleReceipt::EpilogueCompleted { slot, .. }
                        if *slot == bee.source_entity_index
                )),
                visited
            );
        }

        // Supply source-shaped combat damage to each actual package Bee.
        // Their callbacks, death conversion, reclaim and the absence census
        // all run normally; no terminal hide or objective result is staged.
        let bee_lives = bees.iter().map(|bee| (bee.source_entity_index, bee.life))
            .collect::<Vec<_>>();
        let kill_credit_before = live.arena.objects.authored_bee_kill_census(player_entity_index);
        for &(slot, life) in &bee_lives {
            assert!(campaign.simulation_mut().fixture_world_objects_mut()
                .stage_bee_mailbox_damage_for_test(slot, player_entity_index, life + 1));
        }
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(live.core.runtime.objectives[0].stage_selectors[BEE_STAGE], 1,
            "the pass-start census still contains the Bees that consumed lethal damage");
        assert!(live.arena.objects.bee_creatures().iter().all(|bee|
            bee.life < 0 && bee.action == 20 && bee.drawing_enabled));
        step(&mut campaign);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(live.arena.objects.bee_creatures().len(), BEE_ROWS.len());
        assert!(live.arena.objects.bee_creatures().iter().all(|bee|
            bee.life < 0 && bee.action == 21 && bee.drawing_enabled),
            "the absence census excludes dead Bees before their conversion and reclaim");
        assert_eq!(live.arena.objects.authored_bee_kill_census(player_entity_index),
            kill_credit_before + u32::try_from(BEE_ROWS.len()).unwrap());
        assert_eq!(
            live.core.runtime.objectives[0].stage_selectors[BEE_STAGE],
            2
        );
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 4, .. }
                ))
        );

        step(&mut campaign);
        let events = campaign.simulation().dispatch_events();
        assert!(events.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: FINAL_GATE_SLOT,
                group: 4,
                authored_indices,
                ..
            } if authored_indices.as_ref() == [127, 157]
        )));
        let live = &campaign.simulation().session.state.live;
        let final_switch = *live
            .arena
            .objects
            .authored_switch_producers()
            .iter()
            .find(|source| source.authored_index == 127)
            .expect("group 4 constructs its package model-0 switch");
        assert_eq!(
            (
                final_switch.source_class,
                final_switch.model,
                final_switch.action,
                final_switch.stage_tag,
                final_switch.position.x,
                final_switch.position.y,
            ),
            (
                11,
                0,
                0,
                12,
                target.x.wrapping_add(128),
                target.y.wrapping_add(128),
            )
        );
        let morph_slot = *live
            .shared_spells
            .authored_pickup_slots()
            .get(&157)
            .expect("group 4 constructs the package Morph pickup");
        let morph = live
            .shared_spells
            .dynamic_pickups()
            .iter()
            .find(|pickup| pickup.index == morph_slot)
            .expect("Morph pickup remains in the shared entity authority");
        assert_eq!((morph.class, morph.model, morph.action,), (15, 4, 13));
        assert_ne!(morph_slot, final_switch.source_entity_index);
        assert_eq!(
            (
                morph.subspell_index,
                morph.source_spell_word_30(),
                morph.mana_regen,
                morph.max_mana,
                morph.mana,
            ),
            (100, 201, 40_000, 10_000, 49)
        );
        assert!(events.iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated { group: 12, .. }
        )));

        let journal_start = campaign.simulation().effect_journal().records().len();
        // Row 127 is not an eager area trigger. NewEvent may reuse any current
        // free slot, so pin the source rule rather than a stale slot number:
        // model-0 fires only on phase&7==0 and Morph acquires only on
        // phase&3==0. Every disallowed visit must remain inert.
        let mut saw_morph_acquisition = false;
        let mut firing_switch_phase = None;
        for _ in 0..8 {
            let live = &campaign.simulation().session.state.live;
            let switch = live
                .arena
                .objects
                .authored_switch_producers()
                .iter()
                .find(|source| source.source_entity_index == final_switch.source_entity_index)
                .expect("final switch remains allocated until its source cadence");
            let morph = live
                .shared_spells
                .dynamic_pickups()
                .iter()
                .find(|pickup| pickup.index == morph_slot)
                .expect("Morph pickup remains allocated through acquisition");
            let switch_may_fire = switch.phase & 7 == 0;
            let morph_may_acquire = morph.action == 13 && morph.phase & 3 == 0;
            let switch_phase = switch.phase;

            step(&mut campaign);
            let events = campaign.simulation().dispatch_events();
            let fired_group12 = events.iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated { group: 12, .. }
                )
            });
            let acquired_morph = events.iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::SpellAcquisition {
                        source_slot,
                        family: 4,
                        result: Some(_),
                        ..
                    } if *source_slot == morph_slot
                )
            });
            assert_eq!(fired_group12, switch_may_fire);
            assert_eq!(acquired_morph, morph_may_acquire);
            saw_morph_acquisition |= acquired_morph;
            if fired_group12 {
                firing_switch_phase = Some(switch_phase);
                break;
            }
        }
        assert!(firing_switch_phase.is_some_and(|phase| phase & 7 == 0));

        let events = campaign.simulation().dispatch_events();
        assert!(events.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot,
                group: 12,
                authored_indices,
                ..
            } if *source_slot == final_switch.source_entity_index
                && authored_indices.as_ref() == FINAL_DRAGON_ROWS
        )));
        let hidden_switch = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_switch_producers()
            .iter()
            .find(|source| source.source_entity_index == final_switch.source_entity_index)
            .expect("final switch remains allocated through its firing epilogue");
        assert!(hidden_switch.fired && !hidden_switch.drawing_enabled);
        assert_eq!(
            hidden_switch.phase,
            firing_switch_phase
                .expect("the final switch fired")
                .wrapping_add(1)
        );

        // These two constructors have independent source phases. Reused
        // slots can put model0's phase&7 firing before the pickup's first
        // phase&3 acquisition visit; source 6F030 does not wait for Morph.
        // Keep the firing-pass epilogue checks above, then require the real
        // pickup to acquire on its next eligible ordinary callback.
        for _ in 0..4 {
            if saw_morph_acquisition {
                break;
            }
            let morph = campaign
                .simulation()
                .shared_spells()
                .pickup(morph_slot)
                .expect("Morph remains live until acquisition");
            let may_acquire = morph.action == 13 && morph.phase & 3 == 0;
            step(&mut campaign);
            let acquired = campaign.simulation().dispatch_events().iter().any(|event| {
                matches!(event, Mc2DispatchEvent::SpellAcquisition {
                    source_slot, family: 4, result: Some(_), ..
                } if *source_slot == morph_slot)
            });
            assert_eq!(acquired, may_acquire);
            assert!(
                !campaign.simulation().dispatch_events().iter().any(
                    |event| matches!(event, Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot, group: 12, ..
                } if *source_slot == final_switch.source_entity_index)
                ),
                "the consumed final switch must not fire again"
            );
            saw_morph_acquisition |= acquired;
        }
        assert!(saw_morph_acquisition);

        // The objective can advance while action21 bodies are still waiting
        // for their phase-gated conversion. Retain the already-observed group
        // 4 and group 12 events above while the ordinary cursor finishes them.
        for _ in 0..9 {
            if campaign.simulation().world_objects().bee_creatures().iter().all(|bee|
                !bee.authored_index().is_some_and(|row| BEE_ROWS.contains(&row))) { break; }
            step(&mut campaign);
        }
        assert!(campaign.simulation().world_objects().bee_creatures().iter().all(|bee|
            !bee.authored_index().is_some_and(|row| BEE_ROWS.contains(&row))),
            "all six original Bee bodies convert and reclaim on their own source cadence");

        let live = &campaign.simulation().session.state.live;
        let morph = live
            .shared_spells
            .dynamic_pickups()
            .iter()
            .find(|pickup| pickup.index == morph_slot)
            .expect("the acquired Morph holder keeps the same source slot");
        assert_eq!(
            (
                morph.model,
                morph.action,
                morph.source_spell_parent_entity_index()
            ),
            (4, 12, player_entity_index)
        );
        let player = live
            .core
            .players
            .iter()
            .find(|player| player.entity_index == player_entity_index)
            .expect("local Level 3 player authority");
        assert_eq!(player.enabled_spell_holders[4], morph_slot);
        assert_eq!(player.acquired_spell_flags[4], 1);
        assert_eq!(
            live.arena
                .objects
                .authored_class5()
                .iter()
                .filter(|source| source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
                .map(|source| source.authored_index)
                .filter(|authored_index| FINAL_DRAGON_ROWS.contains(authored_index))
                .collect::<Vec<_>>(),
            FINAL_DRAGON_ROWS
        );
        let effects = &campaign.simulation().effect_journal().records()[journal_start..];
        let sound_sequence = effects
            .iter()
            .find_map(|record| match record.effect {
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    entity_index,
                    sound_id: 18,
                    ..
                }) if entity_index == player_entity_index => Some(record.sequence),
                _ => None,
            })
            .expect("Morph pickup sound 18");
        let acquired_sequence = effects
            .iter()
            .find_map(|record| match record.effect {
                crate::campaign::journal::CampaignEffect::SharedSpell(
                    SpellEvent::SpellAcquired {
                        source_slot,
                        family: 4,
                        ..
                    },
                ) if source_slot == morph_slot => Some(record.sequence),
                _ => None,
            })
            .expect("Morph acquisition receipt");
        assert!(sound_sequence < acquired_sequence);

        // Stage only Morph's already-proven Castle-mana and caster-mana
        // prerequisites. The real acquired holder, public spell command,
        // numeric holder visit, shared arena allocation, and follower visit
        // remain production-owned below.
        let player_position = available_castle_upgrade_site(campaign.simulation(), player_entity_index, 5);
        let castle_slot = campaign.simulation_mut().fixture_world_objects_mut()
            .build_castle(player_position, player_entity_index)
            .expect("the package arena can stage Morph's Castle prerequisite");
        {
            // Controlled late-entry prerequisite, not earned mission mana:
            // run the source Castle upgrade before staging its 40,000 gate.
            let mut economy = campaign.simulation_mut().fixture_world_objects_mut();
            for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
                economy.set_castle_stage_footprint(stage, footprint);
            }
            let root = economy.castle_at_mut(castle_slot).unwrap();
            root.level = 5;
            root.action = 5;
            root.build_state = 0;
            assert!(economy.step_castle_action(castle_slot));
            let root = economy.castle_at(castle_slot).unwrap();
            assert_eq!(root.level, 6);
            assert!(root.mana_capacity >= 40_000);
            assert!(economy.set_castle_mana_prerequisite_for_test(castle_slot, 40_000));
        }
        campaign.simulation_mut().session.state.live.sync_castle_player_relations();
        {
            let live = &mut campaign.simulation_mut().session.state.live;
            live.arena.refresh_owner_mana_rows();
            live.shared_spells.player_entity.set_mana(10_000);
            let player_snapshot = live.shared_spells.player_entity.clone();
            for player in &mut live.shared_spells.player_entities {
                if player.index == player_entity_index {
                    *player = player_snapshot.clone();
                }
            }
            live.shared_spells.caster.mana = 10_000;
            live.shared_spells.player_mana = 10_000;
            live.arena.entities[usize::from(player_entity_index)].set_mana(10_000);
        }
        let pre_cast_bee_count = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_creatures()
            .len();
        let pre_cast_sound_cursor = campaign.simulation().effect_journal().records().len();
        let pre_cast_experience = campaign
            .simulation()
            .session
            .state
            .live
            .shared_spells
            .spell_experience()[4];
        assert!(morph_slot > player_entity_index,
            "after real Bee deaths the acquired holder follows the player in source order");
        // Preserve an idle clone for the isolated allocator-failure branch.
        // Its holder will be armed there at the handler boundary; the success
        // branch uses the actual public command and numeric scheduler.
        let mut allocation_failure = campaign.clone();
        let success_journal_cursor = pre_cast_sound_cursor;
        step_with_command(
            &mut campaign,
            PlayerCommand {
                opcode: 6,
                argument_1: 4,
                flags: 0x40,
                ..PlayerCommand::default()
            },
        );
        let player_mana_before_pulse = campaign
            .simulation()
            .session
            .state
            .live
            .shared_spells
            .player_entity
            .mana;
        let success_live = &campaign.simulation().session.state.live;
        let holder = success_live
            .shared_spells
            .dynamic_pickups()
            .iter()
            .find(|holder| holder.index == morph_slot)
            .expect("Morph holder remains live after its first pulse");
        assert_eq!(holder.active_value, 200);
        // Following-pass reclamation and earlier numeric callbacks share
        // NewEvent. The live holder relation, rather than a pre-pass free
        // stack prediction, names this constructor's actual body.
        let expected_bee_slot = holder.source_word_96();
        assert_ne!(expected_bee_slot, 0);
        let morph_bee = success_live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| {
                source.source_entity_index == expected_bee_slot
                    && source.origin
                        == BeeCreatureOrigin::MorphSpell {
                            holder_slot: morph_slot,
                        }
            })
            .copied()
            .expect("Morph's first pulse constructs one semantic Bee");
        assert_eq!(success_live.arena.objects.bee_creatures().len(), pre_cast_bee_count + 1);
        assert_eq!(morph_bee.parent_entity_index, player_entity_index);
        assert_eq!(morph_bee.entity_id, player_entity_index);
        let bee_visited_on_birth_pass = expected_bee_slot > morph_slot;
        assert_eq!(
            (
                morph_bee.source_class,
                morph_bee.model,
                morph_bee.action,
                morph_bee.stage_var1,
                morph_bee.stage_var2,
                morph_bee.parent_entity_index,
                morph_bee.control_flags,
            ),
            (5, 2, 23, 0, 12, player_entity_index, 13)
        );
        assert_eq!(
            (
                morph_bee.minimum_speed,
                morph_bee.maximum_speed,
                morph_bee.actual_speed,
                morph_bee.max_life,
                morph_bee.life,
                morph_bee.mana,
                morph_bee.subspell_index,
            ),
            (64, 30, 32, 3_000, 3_000, 1_500, 200,)
        );
        assert_eq!(morph_bee.phase, u8::from(bee_visited_on_birth_pass));
        let expected_angle = (morph_bee.entity_rng & 0x07ff) as i16 - 1;
        let followed_parent = success_live.core.state;
        assert_eq!(
            (morph_bee.yaw, morph_bee.pitch, morph_bee.roll),
            (
                if bee_visited_on_birth_pass {
                    followed_parent.yaw
                } else {
                    expected_angle
                },
                expected_angle,
                if bee_visited_on_birth_pass {
                    followed_parent.roll_accumulator
                } else {
                    expected_angle
                },
            )
        );
        assert_eq!(morph_bee.position, followed_parent.position);
        assert_eq!(
            success_live.shared_spells.spell_experience()[4],
            pre_cast_experience.wrapping_add(1)
        );
        assert_eq!(
            (
                success_live.shared_spells.player_entity.mana_regen,
                success_live
                    .shared_spells
                    .player_entities
                    .iter()
                    .find(|entity| entity.index == player_entity_index)
                    .expect("local shared player")
                    .mana_regen,
                success_live.arena.entities[usize::from(player_entity_index)].mana_regen,
            ),
            (-10_000, -10_000, -10_000),
            "the later holder leaves Morph's charge for the next player visit"
        );
        assert_eq!(
            (
                success_live.shared_spells.player_entity.mana,
                success_live
                    .shared_spells
                    .player_entities
                    .iter()
                    .find(|entity| entity.index == player_entity_index)
                    .expect("local shared player")
                    .mana,
                success_live.arena.entities[usize::from(player_entity_index)].mana,
            ),
            (
                player_mana_before_pulse,
                player_mana_before_pulse,
                player_mana_before_pulse,
            ),
            "the player has already visited before the holder charges regeneration"
        );
        assert_eq!(success_live.shared_spells.caster.control_flags & 0x21, 0x21);
        assert_eq!(
            success_live
                .core
                .context
                .spell_fire
                .as_ref()
                .expect("Morph command context")
                .caster
                .control_flags
                & 0x21,
            0x21
        );
        let success_effects =
            &campaign.simulation().effect_journal().records()[success_journal_cursor..];
        assert_eq!(
            success_effects
                .iter()
                .filter(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        FlightEvent::PrepareSound {
                            entity_index,
                            sound_id: 60,
                            ..
                        }
                    ) if entity_index == player_entity_index
                ))
                .count(),
            1
        );
        assert_eq!(
            crate::SOURCE_AUDIO_CALL_BINDINGS
                .iter()
                .find(|(tag, _)| *tag == SourceAudioCallTag::MorphSpellStart)
                .map(|(_, hash)| *hash),
            Some("51d9ecbc8c8301f053d666cd4dd85e983569ca314534fa5e57d0a2d5014eaeaf")
        );
        let receipts = campaign.simulation().cf10_production_schedule_receipts();
        let holder_callback = receipts
            .iter()
            .position(|receipt| {
                matches!(
                    receipt,
                    ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == morph_slot
                )
            })
            .expect("Morph holder receives its numeric callback");
        let player_callback = receipts.iter().position(|receipt| matches!(receipt,
            ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == player_entity_index))
            .expect("the player receives its numeric callback");
        assert!(player_callback < holder_callback);
        let bee_callback = receipts.iter().position(|receipt| {
            matches!(
                receipt,
                ScheduleReceipt::CallbackCompleted { slot, .. }
                    if *slot == expected_bee_slot
            )
        });
        assert_eq!(bee_callback.is_some(), bee_visited_on_birth_pass);
        if let Some(bee_callback) = bee_callback {
            assert!(holder_callback < bee_callback);
        }

        let mut non_expiry = campaign.clone();
        let non_expiry_effect_cursor = non_expiry.simulation().effect_journal().records().len();
        step(&mut non_expiry);
        let next_live = &non_expiry.simulation().session.state.live;
        assert_eq!(next_live.shared_spells.player_entity.mana,
            player_mana_before_pulse.wrapping_sub(10_000),
            "the next player visit consumes the holder's charge");
        assert_eq!((next_live.shared_spells.player_entity.mana_regen,
            next_live.shared_spells.player_entities.iter().find(|row| row.index == player_entity_index)
                .expect("local shared player").mana_regen,
            next_live.arena.entities[usize::from(player_entity_index)].mana_regen), (0, 0, 0),
            "the later active holder suppresses the positive rate selected by the player visit");
        assert!(
            non_expiry.simulation().effect_journal().records()[non_expiry_effect_cursor..]
                .iter()
                .all(|record| !matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        FlightEvent::PrepareSound {
                            entity_index,
                            sound_id: 60,
                            ..
                        }
                    ) if entity_index == player_entity_index
                )),
            "an ordinary non-expiry Morph pulse must not emit either terminal sound"
        );

        let mut morph_hash_negative = campaign.clone();
        let morph_hash = campaign.state_hash();
        morph_hash_negative
            .simulation_mut()
            .fixture_world_objects_mut()
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == expected_bee_slot)
            .expect("Morph Bee hash discriminator")
            .parent_entity_index ^= 1;
        assert_ne!(morph_hash_negative.state_hash(), morph_hash);

        // Stage only the terminal counter and queued SetSpell carrier on the
        // already-real holder/body relation. The ordinary holder visit must
        // disable the body, clear the parent flag, emit the expiry sound, and
        // only then install the queued tier. The next idle action-12 visit is
        // valid after installing the next source constructor tier.
        let mut queued_expiry = campaign.clone();
        let body_before_expiry = queued_expiry
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == expected_bee_slot)
            .copied()
            .expect("live Morph body before expiry");
        {
            let holder = queued_expiry
                .simulation_mut()
                .session
                .state
                .live
                .shared_spells
                .pickup_mut(morph_slot)
                .expect("queued-expiry Morph holder");
            holder.active_value = 1;
            holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
            holder.set_source_word_2c(2);
        }
        let expiry_effect_cursor = queued_expiry.simulation().effect_journal().records().len();
        step(&mut queued_expiry);
        let expired_live = &queued_expiry.simulation().session.state.live;
        let expired_holder = expired_live
            .shared_spells
            .pickup(morph_slot)
            .expect("expired Morph holder remains owned");
        assert_eq!(
            (
                expired_holder.active_value,
                expired_holder.level_gate,
                expired_holder.activation_value,
                expired_holder.source_word_2c(),
                expired_holder.source_word_96(),
            ),
            (0, 1, 301, 0, 0)
        );
        assert_eq!(expired_live.shared_spells.caster.control_flags & 0x20, 0);
        let expired_body = expired_live
            .arena
            .objects
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == expected_bee_slot)
            .expect("disabled Morph body remains until the next source boundary");
        assert!(expired_body.active && !expired_body.drawing_enabled);
        assert_eq!(
            queued_expiry
                .simulation()
                .creature_kind_for_source_slot(expected_bee_slot),
            Some(CreatureKind::Bee),
            "the terminal Morph origin remains dispatchable after expiry clears the holder back-reference"
        );
        assert_eq!(
            (expired_body.source_byte_3e, expired_body.phase),
            (
                body_before_expiry.source_byte_3e.wrapping_add(1),
                body_before_expiry.phase.wrapping_add(1),
            ),
            "the pre-existing Morph body gets exactly one numeric callback in the expiry pass; slot order decides whether it runs before or after the holder hide"
        );
        assert_eq!(
            queued_expiry.simulation().effect_journal().records()[expiry_effect_cursor..]
                .iter()
                .filter(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        FlightEvent::PrepareSound {
                            entity_index,
                            sound_id: 60,
                            ..
                        }
                    ) if entity_index == player_entity_index
                ))
                .count(),
            1
        );
        assert_eq!(
            crate::SOURCE_AUDIO_CALL_BINDINGS
                .iter()
                .find(|(tag, _)| *tag == SourceAudioCallTag::MorphSpellExpiry)
                .map(|(_, hash)| *hash),
            Some("687653fd4ce5b3a30b90f6928339af0e948c20a8ad7f048e005ca8885c7887c6")
        );
        assert!(
            queued_expiry
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        step(&mut queued_expiry);
        assert!(
            queued_expiry
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "an idle queued tier must not require an unimplemented Morph product"
        );
        assert!(
            queued_expiry
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .bee_creatures()
                .iter()
                .all(|source| source.source_entity_index != expected_bee_slot),
            "the following source boundary reclaims the disabled Morph body"
        );
        assert!(
            !queued_expiry
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .map_chains()
                .is_linked(expected_bee_slot)
        );
        assert!(
            queued_expiry
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .slots.free_slots
                .contains(&expected_bee_slot),
            "Morph reclaim returns the exact NewEvent slot"
        );

        let mut severed_relation = campaign.clone();
        severed_relation
            .simulation_mut()
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(morph_slot)
            .expect("Morph holder exists in the semantic negative")
            .clear_source_word_96();
        let _ = severed_relation.step(PlayerCommand::default(), 0);
        assert!(
            severed_relation
                .simulation()
                .dispatch_events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::Error {
                        source_slot,
                        message,
                        ..
                    } if *source_slot == expected_bee_slot
                        && message.contains("no package-authored semantic identity")
                )),
            "a Morph Bee without its live holder relation must fail semantic dispatch"
        );

        // The selector-12 body follows the live player carrier and preserves
        // numeric ordering. A lower-slot body observes the preceding turn's
        // public orientation; a higher-slot body observes it in the same pass.
        let pre_turn_player = campaign.simulation().session.state.live.core.state;
        step_with_command(
            &mut campaign,
            PlayerCommand {
                roll: 127,
                ..PlayerCommand::default()
            },
        );
        if expected_bee_slot > player_entity_index {
            let live = &campaign.simulation().session.state.live;
            let follower = live
                .arena
                .objects
                .bee_creatures()
                .iter()
                .find(|source| source.source_entity_index == expected_bee_slot)
                .expect("same-pass Morph follower");
            assert_eq!(
                (follower.position, follower.yaw, follower.roll),
                (
                    live.core.state.position,
                    live.core.state.yaw,
                    live.core.state.roll_accumulator,
                )
            );
        } else {
            let follower = campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .bee_creatures()
                .iter()
                .find(|source| source.source_entity_index == expected_bee_slot)
                .expect("pre-player Morph follower");
            assert_eq!(
                (follower.position, follower.yaw, follower.roll),
                (
                    pre_turn_player.position,
                    pre_turn_player.yaw,
                    pre_turn_player.roll_accumulator,
                )
            );
        }

        // Let the real player callback publish the staged resources and
        // Castle relation in this idle clone, as it did before the successful
        // holder visit. Then stage only the source arming write at the holder
        // boundary so no prepass can free a slot before allocation.
        step(&mut allocation_failure);
        {
            let holder = allocation_failure.simulation_mut().session.state.live.shared_spells
                .pickup_mut(morph_slot).expect("the acquired Morph holder survives in the clone");
            holder.active_value = holder.activation_value.cast_signed();
            holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
        }
        let failure_mana_before_pulse = allocation_failure.simulation().shared_spells()
            .player_entity().mana;
        let failure_sound_cursor = allocation_failure
            .simulation()
            .effect_journal()
            .records()
            .len();
        let removed_slot = allocation_failure
            .simulation_mut()
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test()
            .expect("failure branch removes a real free slot");
        {
            let arena = &mut allocation_failure
                .simulation_mut()
                .session
                .state
                .live
                .arena;
            for row in &mut arena.entities {
                row.set_control_flags(
                    row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
                );
            }
            arena.finish_source_group();
        }
        {
            let session = allocation_failure.simulation();
            let holder = session.shared_spells().pickup(morph_slot).unwrap();
            let parent = session.current_morph_parent(player_entity_index).unwrap().unwrap();
            let castle_mana = source_target::status_castle_mana(
                &session.session.state.live.arena,
                &session.session.state.live.shared_spells,
                &parent,
            ).unwrap();
            assert_eq!((holder.active_value, holder.activation_value), (201, 201));
            assert!(parent.life >= 0 && parent.mana >= holder.max_mana
                && castle_mana.is_some_and(|mana| mana >= holder.mana_regen),
                "failure branch must reach the same source gate as a paid first pulse: parent life={} mana={} cost={} castle={castle_mana:?} requirement={}",
                parent.life, parent.mana, holder.max_mana, holder.mana_regen);
        }
        let failure_constructor_phase = allocation_failure
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .bee_model2_constructor_phase;
        // Isolate failure at the actual handler boundary: an outer pass may
        // legitimately reclaim another address before this numeric visit.
        assert!(
            allocation_failure
                .simulation_mut()
                .step_dynamic_morph_holder(0, morph_slot)
        );
        allocation_failure.simulation_mut().flush_shared_effects();
        let failed_live = &allocation_failure.simulation().session.state.live;
        let failed_holder = failed_live
            .shared_spells
            .dynamic_pickups()
            .iter()
            .find(|holder| holder.index == morph_slot)
            .expect("failed allocation still consumes the Morph pulse");
        assert_eq!(
            (failed_holder.active_value, failed_holder.source_word_96()),
            (200, 0)
        );
        assert_eq!(
            failed_live.shared_spells.spell_experience()[4],
            pre_cast_experience.wrapping_add(1)
        );
        assert_eq!(failed_live.shared_spells.player_entity.mana_regen, -10_000);
        assert_eq!(
            failed_live.shared_spells.player_entity.mana,
            failure_mana_before_pulse
        );
        assert_eq!(
            failed_live.arena.objects.bee_model2_constructor_phase,
            failure_constructor_phase
        );
        assert_eq!(
            failed_live
                .arena
                .objects
                .bee_creatures()
                .iter()
                .filter(|source| matches!(source.origin, BeeCreatureOrigin::MorphSpell { .. }))
                .count(),
            0
        );
        assert!(
            allocation_failure.simulation().effect_journal().records()[failure_sound_cursor..]
                .iter()
                .all(|record| !matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        sound_id: 60,
                        ..
                    })
                ))
        );
        assert!(
            allocation_failure
                .simulation_mut()
                .session
                .state
                .live
                .arena
                .objects
                .restore_new_event_slot_for_test(removed_slot)
        );
        step(&mut allocation_failure);
        let failed_live = &allocation_failure.simulation().session.state.live;
        let failed_holder = failed_live
            .shared_spells
            .dynamic_pickups()
            .iter()
            .find(|holder| holder.index == morph_slot)
            .expect("Morph holder remains live after the failed first pulse");
        assert_eq!(
            (failed_holder.active_value, failed_holder.source_word_96()),
            (199, 0)
        );
        assert_eq!(
            failed_live.shared_spells.player_entity.mana,
            failure_mana_before_pulse.wrapping_sub(10_000),
            "the following ordinary player visit must consume the failed cast's charge"
        );
        assert_eq!(
            failed_live
                .arena
                .objects
                .bee_creatures()
                .iter()
                .filter(|source| matches!(source.origin, BeeCreatureOrigin::MorphSpell { .. }))
                .count(),
            0,
            "restoring capacity must not retry a consumed first pulse"
        );
        allocation_failure.reset();
        assert_eq!(allocation_failure.state_hash(), baseline_hash);

        // Group 12's Dragons are real combatants, but the package's last
        // objective is Bee absence, not Dragon absence. Exercise their death
        // and body cleanup independently from the exit branch below: the
        // already-proven damage mailbox is the only staged combat input.
        let mut dragon_combat = campaign.clone();
        let final_dragons = dragon_combat.simulation().world_objects().authored_class5().iter()
            .filter(|source| FINAL_DRAGON_ROWS.contains(&source.authored_index)
                && source.model == crate::native_world::creatures::dragon::DRAGON_MODEL)
            .map(|source| (source.source_entity_index, source.life))
            .collect::<Vec<_>>();
        assert_eq!(final_dragons.len(), FINAL_DRAGON_ROWS.len());
        for &(slot, life) in &final_dragons {
            assert!(dragon_combat.simulation_mut().session.state.live.arena.objects
                .submit_authored_dragon_damage(slot, life + 1, player_entity_index));
        }
        let mut dragon_death_bursts = [false; 3];
        for _ in 0..32 {
            step(&mut dragon_combat);
            let economy = dragon_combat.simulation().world_objects();
            for (index, (slot, _)) in final_dragons.iter().enumerate() {
                dragon_death_bursts[index] |= economy.events().iter().any(|event| matches!(event,
                    EconomyEvent::DeathBurstSpawned { parent_entity_index, .. }
                        if parent_entity_index == slot
                ));
            }
            if final_dragons.iter().all(|(slot, _)| {
                economy.authored_class5().iter().all(|root| root.source_entity_index != *slot)
                    && economy.authored_dragon_parts().iter().all(|part| part.entity_id != *slot)
            }) {
                break;
            }
        }
        let economy = dragon_combat.simulation().world_objects();
        for (index, (slot, _)) in final_dragons.iter().enumerate() {
            assert!(economy.authored_class5().iter().all(|root| root.source_entity_index != *slot));
            assert!(economy.authored_dragon_parts().iter().all(|part| part.entity_id != *slot));
            assert!(dragon_death_bursts[index], "each final Dragon root reaches its own death producer");
        }

        // Continue the unmodified objective branch. No selector, win flag,
        // or exit group is staged: the Bee census above must cause the real
        // objective and its authored producer to expose the package exit.
        for _ in 0..256 {
            if campaign.simulation().campaign_exit_objective_target().is_some() {
                break;
            }
            step(&mut campaign);
        }
        let session = campaign.simulation();
        assert_eq!(session.runtime().objectives[0].stage_selectors[BEE_STAGE], 2);
        assert_eq!(session.runtime().objectives[0].is_level_end, 1);
        assert_eq!(session.world_objects().authored_class5().iter().filter(|source|
            FINAL_DRAGON_ROWS.contains(&source.authored_index)
                && source.model == crate::native_world::creatures::dragon::DRAGON_MODEL).count(), 3,
            "the final Dragons do not gate the Bee objective or exit");
        let (exit_slot, exit_position) = session.campaign_exit_objective_target()
            .expect("the completed Bee objective produces the live authored exit");
        assert!(session.world_objects().authored_switch_producers().iter().any(|source|
            source.source_entity_index == exit_slot && (source.model, source.action) == (12, 12)));
        campaign.simulation_mut().set_entity_position(player_entity_index, exit_position)
            .expect("move the real player into the born exit trigger");
        for _ in 0..16 {
            if campaign.simulation().level_exit_sequence().active { break; }
            step(&mut campaign);
        }
        assert!(campaign.simulation().level_exit_sequence().active,
            "the real authored overlap starts the source exit sequence");
        for _ in 0..700 {
            if campaign.simulation().level_exit_sequence().complete { break; }
            step(&mut campaign);
        }
        let session = campaign.simulation();
        assert!(session.level_exit_sequence().complete);
        assert_eq!(session.level_exit_sequence().result_code, 10);
        assert_eq!(session.session.state.live.source_player_result.result_byte(), 0x0a);

        campaign.reset();
        assert_eq!(campaign.state_hash(), baseline_hash);
    }

    #[test]
    fn possession_holder_missing_parent_still_dispatches_and_expires() {
        let mut session = level_two_nyphur_possession_session();
        session.select_campaign_entry_stage();
        let slot = LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX;
        let player = session.state.entity_index;
        let initial_phase = {
            let holder = &mut session.session.state.live.arena.entities[usize::from(slot)];
            holder.record[44..46].fill(0);
            holder.active_value = 2;
            holder.record[50..52].copy_from_slice(&2_i16.to_le_bytes());
            holder.phase
        };
        assert!(matches!(session.resolve_source_plan(slot, player),
            Some(ResolvedSourcePlan::Callback(visit)) if visit.route == SourceRoute::PossessionHolder));
        session.step_level2_source_pass(0);
        let holder = &session.session.state.live.arena.entities[usize::from(slot)];
        assert_eq!(holder.active_value, 1);
        assert_eq!(holder.phase, initial_phase.wrapping_add(1));
        session.step_level2_source_pass(1);
        let holder = &session.session.state.live.arena.entities[usize::from(slot)];
        assert_eq!(holder.active_value, 0);
        assert_eq!(holder.phase, initial_phase.wrapping_add(2));
        assert!(
            !session
                .world_objects()
                .possession_projectiles()
                .iter()
                .any(|row| row.holder_entity_index == slot)
        );
    }

    fn admit_nyphur_possession_tier(session: &mut Mc2Simulation, tier: u8) {
        install_nyphur_possession_profile(session, tier);
        let profile = spell_tier_profile(POSSESSION_SPELL_FAMILY, tier).unwrap();
        if profile.mana_regen == 0 {
            return;
        }
        let owner = LEVEL2_NYPHUR_ENTITY_INDEX;
        let position = session.arena.entities[usize::from(owner)].position;
        let castle = session
            .fixture_world_objects_mut()
            .build_castle(position, owner)
            .expect("tiered Nyphur control constructs a Castle");
        assert!(session
            .fixture_world_objects_mut()
            .set_castle_mana_prerequisite_for_test(castle, profile.mana_regen));
        let player = session.shared_spells.players.iter_mut()
            .find(|row| row.entity_index == owner)
            .expect("Nyphur's current player A4");
        player.record[42..44].copy_from_slice(&castle.to_le_bytes());
    }

    #[test]
    fn level_two_nyphur_possession_distinguishes_tiered_and_basic_launches() {
        for (tier, expected_model, expected_action, expected_byte_0x44) in
            [(0, 1, 1, 12), (1, 17, 18, 54)]
        {
            let mut session = level_two_nyphur_possession_session();
            session.select_campaign_entry_stage();
            admit_nyphur_possession_tier(&mut session, tier);
            let baseline_hash = session.campaign_state_hash();

            session.step_outer_turn(PlayerCommand::default(), 0);

            let projectile = session
                .world_objects()
                .possession_projectiles()
                .iter()
                .find(|projectile| {
                    projectile.holder_entity_index == LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX
                })
                .copied()
                .expect("ordinary Nyphur holder callback allocates one live projectile");
            assert_eq!(
                (
                    projectile.source_class,
                    projectile.source_model,
                    projectile.action,
                    projectile.output_model,
                ),
                (9, expected_model, expected_action, expected_byte_0x44),
                "physical tier {tier} preserves the pinned constructor identity"
            );
            assert_eq!(
                session
                    .shared_spells()
                    .activation_events()
                    .iter()
                    .filter(|event| matches!(
                        event,
                        FlightEvent::PrepareSound {
                            entity_index,
                            player_index: -1,
                            sound_id: 40,
                            ..
                        } if *entity_index == projectile.source_entity_index
                    ))
                    .count(),
                1,
                "physical tier {tier} emits the source sound only after allocation"
            );
            assert_ne!(session.campaign_state_hash(), baseline_hash);
        }
    }

    #[test]
    fn level_two_nyphur_possession_tiered_callback_retains_source_speed() {
        let mut session = level_two_nyphur_possession_session();
        session.select_campaign_entry_stage();
        admit_nyphur_possession_tier(&mut session, 1);
        session.step_outer_turn(PlayerCommand::default(), 0);
        let projectile_slot = session
            .world_objects()
            .possession_projectiles()
            .iter()
            .find(|projectile| {
                projectile.holder_entity_index == LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX
            })
            .map(|projectile| projectile.source_entity_index)
            .expect("ordinary tiered launch remains in the dynamic arena");
        session
            .fixture_world_objects_mut()
            .possession_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("ordinary tiered projectile remains addressable")
            .actual_speed = 400;

        session.step_outer_turn(PlayerCommand::default(), 0);
        let projectile = session
            .world_objects()
            .possession_projectiles()
            .iter()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .copied()
            .expect("following-pass tiered callback preserves the source row");
        assert_eq!(projectile.source_model, 17);
        assert_eq!(projectile.action, 18);
        // Action18 is sub_674C0, which moves at actual speed unchanged;
        // the old expectation of 398 came from unrelated sub_662E0.
        assert_eq!(projectile.actual_speed, 400);
    }

    #[test]
    fn level_two_nyphur_possession_tiered_launch_replays_stably() {
        let mut session = level_two_nyphur_possession_session();
        let mut first_receipt = None;
        for _ in 0..2 {
            session.select_campaign_entry_stage();
            admit_nyphur_possession_tier(&mut session, 1);
            session.step_outer_turn(PlayerCommand::default(), 0);
            let projectile = session
                .world_objects()
                .possession_projectiles()
                .iter()
                .find(|projectile| {
                    projectile.holder_entity_index == LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX
                })
                .copied()
                .expect("ordinary tiered launch remains in the source arena");
            let sound_entities = session
                .shared_spells()
                .activation_events()
                .iter()
                .filter_map(|event| match event {
                    FlightEvent::PrepareSound {
                        entity_index,
                        player_index: -1,
                        sound_id: 40,
                        ..
                    } => Some(*entity_index),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(sound_entities, vec![projectile.source_entity_index]);
            let receipt = (
                projectile.source_entity_index,
                projectile.source_model,
                projectile.action,
                projectile.output_model,
                projectile.position,
                projectile.axis_position,
                projectile.yaw,
                projectile.pitch,
                projectile.actual_speed,
                session.campaign_state_hash(),
            );
            if let Some(expected) = first_receipt {
                assert_eq!(
                    receipt, expected,
                    "tiered launch resets and replays identically"
                );
            } else {
                first_receipt = Some(receipt);
            }
            session.reset();
        }
    }
