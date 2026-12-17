    #[test]
    fn raw_objective_scan_publishes_the_current_mana_goal_and_reset_clears_it() {
        let package = super::super::tests::level_two_fixture_path();
        let mut session = NativeWorld::inspect_level2(package)
            .unwrap().level2_reset_session().unwrap();
        assert!(session.semantic_level_definition().is_none());
        assert_eq!(session.source_top_status().mana_goal_percent, 0);
        {
            let runtime = &mut session.session.state.live.core.runtime;
            runtime.stages[0].kind = 0;
            runtime.stages[0].relation = RuntimeRelation::Scalar(30);
            let objective = &mut runtime.objectives[0];
            objective.stage_selectors.fill(0);
            objective.stage_selectors[0] = 1;
            objective.text_selector = 0;
            objective.done = 0;
            objective.is_level_end = 0;
        }
        session.advance_objectives(&[false; 29], &[]).unwrap();
        assert_eq!(session.source_top_status().mana_goal_percent, 30);
        session.reset();
        assert_eq!(session.source_top_status().mana_goal_percent, 0);
    }

    #[test]
    fn paid_castle_and_collector_publish_source_top_status_and_admitted_hit_clocks() {
        fn marker(simulation: &Mc2Simulation, slot: u16) -> Option<crate::presentation::minimap::MinimapEntityInput> {
            let mut rows = simulation.campaign_minimap_owned_inputs().unwrap().into_iter()
                .filter(|row| row.source_slot == slot);
            let row = rows.next();
            assert!(rows.next().is_none(), "one source slot owns at most one typed minimap input");
            row
        }

        fn frame(campaign: &mut CampaignSession, command: PlayerCommand, top_bar: bool,
            menu: Option<sim_session::AbandonAction>) {
            let simulation = campaign.simulation_mut();
            simulation.configure_source_hud_tail(true, false);
            let mut command = command;
            let admitted = menu.is_some_and(|action| simulation.prepare_source_menu_action(action, &mut command));
            campaign.step(command, 0);
            assert!(campaign.events().iter().all(|row| !matches!(row, Mc2DispatchEvent::Error { .. })));
            campaign.simulation_mut().finish_source_menu_action(menu, admitted);
            campaign.simulation_mut().finish_source_hud_frame(top_bar);
        }
        let package = std::env::var_os("MC_CASTLE_HUD_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            PathBuf::from,
        );
        let mut campaign = CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap()).unwrap();
        assert_eq!(campaign.simulation().source_top_status().mana_goal_percent, 0,
            "InitStages clears the source goal, regardless of the package header");
        assert!(campaign.simulation().source_top_status().castle.is_none());
        // Explicit carried inventory and travel/aim controls. Mana, Castle,
        // children, damage and source draw clocks are not fabricated.
        campaign.simulation_mut().apply_carried_spell_families(&[0, 1, 2], Some(0)).unwrap();
        let owner = campaign.simulation().state.entity_index;
        let goat = campaign.simulation().goats().iter().find(|row| row.active && row.entity_index == 94).unwrap().clone();
        let mut launch = Position { x: goat.position.x.wrapping_add(2_304),
            y: goat.position.y.wrapping_add(4_096), z: 0 };
        launch.z = campaign.simulation().canonical_terrain().ground_height(launch).wrapping_add(512);
        campaign.simulation_mut().set_entity_position(owner, launch).unwrap();
        campaign.simulation_mut().set_level2_player_aim_for_test(0, 0);
        let mana_before = campaign.simulation().shared_spells().player_entity().mana;
        let holder_slot = campaign.simulation().shared_spells().local_player().enabled_spell_holders[2];
        let cost = campaign.simulation().shared_spells().pickup(holder_slot).unwrap().max_mana;
        assert_eq!((mana_before, cost), (1_000, 1_000));
        let mut no_cast = campaign.clone();
        frame(&mut no_cast, PlayerCommand::default(), true, None);
        frame(&mut no_cast, PlayerCommand::default(), true, None);
        let castle_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 2).unwrap() as i8;
        frame(&mut campaign, PlayerCommand { opcode: 6, argument_1: castle_ui,
            flags: 0x40, ..Default::default() }, true, None);
        let visible_flyer = |sim: &Mc2Simulation| {
            let flyer = sim.world_objects().castle_projectiles().iter()
                .find(|row| row.owner_entity_index == owner && row.active && !row.drawing_disabled)?;
            sim.campaign_visible_entity_presentations(0).unwrap().into_iter()
                .find(|sprite| sprite.entity_index == flyer.source_entity_index)
                .map(|sprite| {
                    assert_eq!((sprite.source_id, sprite.position, sprite.yaw), (owner, flyer.position, flyer.yaw));
                    assert_eq!((sprite.render_parameter_index, sprite.selected_tmap, sprite.render_mode), (18, 61, 21));
                    sprite.position
                })
        };
        let mut flight = Vec::new();
        flight.extend(visible_flyer(campaign.simulation()));
        // sub_68DE0 queues -cost in manaRegen at the holder's numeric visit;
        // the next player upkeep applies it. A single post-input mana read
        // can precede that source payment even though activation was accepted.
        frame(&mut campaign, PlayerCommand::default(), true, None);
        assert_eq!(no_cast.simulation().shared_spells().player_entity().mana, mana_before);
        assert_eq!(campaign.simulation().shared_spells().player_entity().mana, mana_before - cost,
            "two matching real source passes apply exactly the ordinary Castle price; player={:?}, holder={:?}, projectiles={:?}",
            campaign.simulation().shared_spells().player_entity(),
            campaign.simulation().shared_spells().pickup(holder_slot),
            campaign.simulation().world_objects().castle_projectiles());
        for _ in 0..512 {
            flight.extend(visible_flyer(campaign.simulation()));
            if campaign.simulation().world_objects().castle_for_owner(owner)
                .is_some_and(|root| root.level == 1 && root.action == 4) { break; }
            frame(&mut campaign, PlayerCommand::default(), true, None);
        }
        assert!(flight.windows(2).any(|pair| pair[0] != pair[1]), "Castle must be visible in flight");
        assert!(!campaign.simulation().campaign_entity_presentations(0).unwrap().iter()
            .any(|sprite| sprite.source_id == owner && sprite.render_parameter_index == 18),
            "the player's Castle projectile must disappear after landing");
        let root = *campaign.simulation().world_objects().castle_for_owner(owner)
            .filter(|root| root.level == 1 && root.action == 4).expect("source Castle completes stage one");
        let root_handle = campaign.simulation().source_arena().handle(root.source_entity_index).unwrap();
        // The action5->4 transition is not sub_5FF50. EndOfCastleProjectile
        // creates collectors at its next even byte3E visit, at most two real
        // callbacks later; do not assume a relation at construction completion.
        for _ in 0..2 {
            if campaign.simulation().world_objects().castle_for_owner(owner)
                .is_some_and(|root| root.defender_slots[0] != 0) { break; }
            frame(&mut campaign, PlayerCommand::default(), true, None);
        }
        assert_eq!(campaign.simulation().source_arena().handle(root.source_entity_index), Some(root_handle));
        let root = *campaign.simulation().world_objects().castle_for_owner(owner).unwrap();
        let collector_slot = root.defender_slots[0];
        let collector = *campaign.simulation().world_objects().castle_children().iter()
            .find(|row| row.active && row.source_entity_index == collector_slot && row.source_class == 3 && row.model == 3)
            .unwrap_or_else(|| panic!("the actual even-phase root must construct its first collector: root={root:?}, free={}",
                campaign.simulation().world_objects().free_slot_count()));
        let collector_handle = campaign.simulation().source_arena().handle(collector_slot).unwrap();
        let live_marker = marker(campaign.simulation(), collector_slot).expect("the stock collector owns a minimap input");
        assert_eq!((live_marker.class, live_marker.model, live_marker.action), (3, 3, 9));
        assert_eq!((live_marker.source_id, live_marker.position), (owner, collector.position));
        assert!(live_marker.active && live_marker.source_id_is_local_player && live_marker.source_id_is_player);
        let status = campaign.simulation().source_top_status();
        let castle = status.castle.unwrap();
        assert_eq!((castle.stage, castle.icon_selector, status.balloon_icon_selector), (1, 44, 51));
        assert_eq!((castle.life, castle.max_life, castle.mana, castle.max_mana),
            (root.life, root.max_life, root.mana, root.mana_capacity));
        assert_eq!(castle.owner_mana_aggregate, campaign.simulation().world_objects().owner_mana_aggregate(owner));
        assert_eq!(status.balloons[0], sim_session::SourceBalloonStatus { present: true,
            life: collector.life, max_life: collector.max_life, mana: collector.mana, max_mana: collector.max_mana });
        assert!(!status.balloons[1].present && !status.balloons[2].present);
        let before = campaign.simulation().campaign_state_hash();
        for _ in 0..4 { assert_eq!(campaign.simulation().source_top_status(), status); }
        assert_eq!(campaign.simulation().campaign_state_hash(), before, "observation never clocks a hit");

        // Independent source shape controls on a clone, not earned upgrades.
        // Stage zero still admits the balloon panel, and source pointer holes
        // keep their array position rather than compacting live collectors.
        let mut shape = campaign.simulation().clone();
        shape.fixture_world_objects_mut().castle_at_mut(root.source_entity_index).unwrap().level = 0;
        let zero = shape.source_top_status();
        assert_eq!((zero.castle.unwrap().panel_selector, zero.castle.unwrap().icon_selector), (54, 0));
        assert_eq!(zero.balloon_icon_selector, 50);
        assert!(zero.balloons.iter().all(|row| !row.present));
        assert!(matches!(zero.balloon_panel_selector, 41 | 55));
        {
            let mut economy = shape.fixture_world_objects_mut();
            let row = economy.castle_at_mut(root.source_entity_index).unwrap();
            row.level = 6;
            row.defender_slots = [0, collector_slot, 0];
        }
        let holes = shape.source_top_status();
        assert_eq!(holes.balloon_icon_selector, 53);
        assert!(!holes.balloons[0].present && holes.balloons[1].present && !holes.balloons[2].present);
        // Explicit local-A4 alias control only: ordinary NewEvent balloons
        // use shared A4, so their damage cannot establish this local byte.
        shape.session.state.live.shared_spells.local_player.balloon_hit_frame_time = 4;
        shape.finish_source_hud_frame(false);
        assert_eq!(shape.shared_spells().local_player().balloon_hit_frame_time, 4);
        for _ in 0..2 {
            shape.service_paused_outer_frame();
            shape.finish_source_hud_frame(true);
            if shape.session.state.scratch.day_hud_color_phase_1 != 0 { break; }
        }
        assert_eq!(shape.shared_spells().local_player().balloon_hit_frame_time, 3);
        assert_eq!(shape.source_top_status().balloon_panel_selector, 55);
        shape.session.state.live.shared_spells.local_player.balloon_hit_frame_time = -1;
        shape.finish_source_hud_frame(true);
        assert_eq!(shape.shared_spells().local_player().balloon_hit_frame_time, -1);
        assert_eq!(shape.source_top_status().balloon_panel_selector, 41,
            "source signed negative byte is not an unsigned hit countdown");

        // Exact source-id alias control; normal imported/local constructors
        // bind id and owner equally. Do not fabricate such a replay history.
        let mut alias = campaign.simulation().clone();
        alias.fixture_world_objects_mut().castle_at_mut(root.source_entity_index).unwrap().source_id_entity_index = 266;
        assert!(alias.fixture_world_objects_mut().submit_damage(root.source_entity_index, 1, 266));
        assert_eq!(alias.fixture_world_objects_mut().resolve_damage(root.source_entity_index), Some(false));
        assert_eq!(alias.world_objects().player_castle_aux_flags(), 0,
            "sub_609E0 selects local A4 by source id, not Castle ownership");

        // Feed the real damage mailbox/consumer. This is declared contact,
        // not a claim of earning a projectile hit during controlled travel.
        assert!(campaign.simulation_mut().fixture_world_objects_mut().submit_damage(root.source_entity_index, 1, 266));
        assert_eq!(campaign.simulation_mut().fixture_world_objects_mut().resolve_damage(root.source_entity_index), Some(false));
        assert_eq!(campaign.simulation().world_objects().player_castle_aux_flags(), 4);
        for (top_bar, menu, admitted) in [
            (false, None, false),
            (true, Some(sim_session::AbandonAction::ToggleGameplayMap), false),
            (true, None, false),
            (true, Some(sim_session::AbandonAction::ToggleGameplayMap), true),
        ] {
            let remaining = campaign.simulation().world_objects().player_castle_aux_flags();
            frame(&mut campaign, PlayerCommand::default(), top_bar, menu);
            let phase = campaign.simulation().session.state.scratch.day_hud_color_phase_1 != 0;
            let consume = admitted && phase && remaining > 0;
            assert_eq!(campaign.simulation().world_objects().player_castle_aux_flags(), remaining - u8::from(consume));
            if admitted {
                assert_eq!(campaign.simulation().source_top_status().castle.unwrap().panel_selector,
                    if consume { 55 } else { 41 });
            }
        }
        let tick = campaign.simulation().state.tick;
        // colorIndex[1]=Turn&1: eight actual paused outer frames contain
        // exactly four admitted hit draws, regardless of the initial phase.
        for _ in 0..8 {
            let remaining = campaign.simulation().world_objects().player_castle_aux_flags();
            campaign.paused_frame();
            campaign.simulation_mut().finish_source_hud_frame(true);
            let phase = campaign.simulation().session.state.scratch.day_hud_color_phase_1 != 0;
            let consume = phase && remaining > 0;
            assert_eq!(campaign.simulation().world_objects().player_castle_aux_flags(), remaining - u8::from(consume));
            assert_eq!(campaign.simulation().source_top_status().castle.unwrap().panel_selector,
                if consume { 55 } else { 41 });
            assert_eq!(campaign.simulation().state.tick, tick);
        }
        assert_eq!(campaign.simulation().world_objects().player_castle_aux_flags(), 0);

        {
            let live = &mut campaign.simulation_mut().session.state.live;
            area_damage::contact(&mut live.arena, None, collector_slot, 1, 266).unwrap();
            assert_eq!(area_damage::source_bounty(&live.arena, None, collector_slot).unwrap(), (1, 266));
        }
        let collector_life = campaign.simulation().world_objects().castle_children().iter()
            .find(|row| row.active && row.source_entity_index == collector_slot).unwrap().life;
        frame(&mut campaign, PlayerCommand::default(), true, None);
        assert_eq!(campaign.simulation().source_top_status().balloons[0].life, collector_life - 1,
            "the ordinary scheduled collector consumes its actual typed contact mailbox");
        assert_eq!(campaign.simulation().shared_spells().global_special_state.damage_flash_ticks, 4,
            "NewEvent's balloon A4 is the shared source context");
        assert_eq!(campaign.simulation().shared_spells().local_player().balloon_hit_frame_time, 0,
            "ordinary balloon damage must not invent a local A4 alias");

        // Qualify the area reader separately from the existing contact knob.
        // Stage the terminal products of source tier-zero Fireballs at the
        // live collector's pose. Ownership and damage are the ordinary
        // launch tail's two inputs here; the real constructor and scheduled
        // model0 callback retain their selectors, geometry, and map scan.
        {
            const RIVAL: u16 = 266;
            let mut branch = campaign.clone();
            let source = &branch.simulation().entities()[usize::from(RIVAL)];
            assert!(
                source.active && (source.class, source.model, source.source_id) == (3, 1, RIVAL)
            );
            let power = branch
                .simulation()
                .session
                .definition
                .fireball_properties
                .tiers[0]
                .power;
            let emit = |campaign: &mut CampaignSession, caster: u16| {
                let simulation = campaign.simulation_mut();
                let particles = &simulation.session.definition.presentation.particles;
                let live = &mut simulation.session.state.live;
                let collector = live
                    .arena
                    .castle_children()
                    .iter()
                    .find(|row| row.active && row.source_entity_index == collector_slot)
                    .unwrap();
                let position = collector.position;
                let slot = crate::world::effects::allocate(
                    &mut live.arena,
                    &mut live.terrain,
                    sim_definition::adapter::mc2_effect_definition(
                        crate::level_definition::EffectKind::Impact,
                    ),
                    position,
                    particles,
                )
                .unwrap()
                .expect("ordinary Fireball impact allocation");
                let impact = &mut live.arena.entities[usize::from(slot)];
                assert_eq!((impact.class, impact.model, impact.action), (10, 0, 0));
                impact.source_id = caster;
                impact.record[30..32].copy_from_slice(&caster.to_le_bytes());
                impact.set_subspell_index(power);
                live.arena.handle(slot).expect("current staged impact")
            };
            let mut control = branch.clone();
            frame(&mut control, PlayerCommand::default(), true, None);
            let friendly = emit(&mut branch, owner);
            area_damage::start_effect_damage_trace(collector_slot);
            frame(&mut branch, PlayerCommand::default(), true, None);
            let friendly_scan = area_damage::take_effect_damage_trace()
                .into_iter()
                .find(|receipt| receipt.source_handle == Some(friendly))
                .expect("the scheduled friendly impact scans the current collector");
            assert!(friendly_scan.target_in_scanned_cells);
            assert!(friendly_scan.target.is_some_and(|target| (
                target.class,
                target.model,
                target.source_id,
                target.damage_mask
            ) == (3, 3, owner, 1)));
            assert_eq!(friendly_scan.mailbox_before, friendly_scan.mailbox_after);
            let life_before_hostile = branch.simulation().source_top_status().balloons[0].life;
            assert_eq!(
                life_before_hostile,
                control.simulation().source_top_status().balloons[0].life,
                "a friendly impact leaves the collector at its normal same-turn life"
            );

            // The source death gate is strict (< 0); count from the current
            // post-regeneration life, including the final lethal impact.
            let stock = usize::try_from(life_before_hostile / i32::from(power) + 1).unwrap();
            let hostile = (0..stock)
                .map(|_| emit(&mut branch, RIVAL))
                .collect::<Vec<_>>();
            let mut hits = 0;
            let mut hidden = false;
            let mut reclaimed = false;
            for _ in 0..8 {
                area_damage::start_effect_damage_trace(collector_slot);
                frame(&mut branch, PlayerCommand::default(), true, None);
                for receipt in
                    area_damage::take_effect_damage_trace()
                        .into_iter()
                        .filter(|receipt| {
                            receipt
                                .source_handle
                                .is_some_and(|handle| hostile.contains(&handle))
                        })
                {
                    assert_eq!((receipt.pulse.owner, receipt.pulse.payload), (RIVAL, power));
                    if receipt.target_in_scanned_cells
                        && receipt.mailbox_before != receipt.mailbox_after
                    {
                        assert_eq!(receipt.target_generation, collector_handle.generation);
                        assert!(receipt.target.is_some_and(|actor| (
                            actor.class,
                            actor.model,
                            actor.source_id
                        ) == (3, 3, owner)));
                        assert_eq!(receipt.mailbox_after.unwrap().1, RIVAL);
                        hits += 1;
                    }
                }
                let simulated = branch.simulation();
                assert_eq!(
                    simulated.source_arena().handle(root.source_entity_index),
                    Some(root_handle),
                    "the collector retires while its original Castle is still allocated"
                );
                if simulated.source_arena().resolve(collector_handle).is_none() {
                    assert!(marker(simulated, collector_slot).is_none_or(|current| {
                        simulated.source_arena().handle(collector_slot).is_some_and(
                            |current_handle| {
                                current_handle.generation != collector_handle.generation
                                    && current.active
                            },
                        )
                    }));
                    reclaimed = true;
                    break;
                }
                let current = simulated
                    .world_objects()
                    .castle_children()
                    .iter()
                    .find(|row| row.active && row.source_entity_index == collector_slot)
                    .unwrap();
                if current.drawing_disabled() {
                    assert!(current.life < 0);
                    assert!(!marker(simulated, collector_slot).unwrap().active);
                    hidden = true;
                }
            }
            assert_eq!(
                hits, stock,
                "every real hostile impact must write the typed collector mailbox"
            );
            assert!(
                hidden && reclaimed,
                "ordinary hostile area hits retire the collector naturally"
            );
        }

        // Use the ordinary odd Castle callback so the collector's own lethal
        // damage is observable separately from even stock maintenance.
        if campaign.simulation().world_objects().castle_for_owner(owner).unwrap().phase & 1 == 0 {
            frame(&mut campaign, PlayerCommand::default(), true, None);
        }
        assert_ne!(campaign.simulation().world_objects().castle_for_owner(owner).unwrap().phase & 1, 0);
        {
            let live = &mut campaign.simulation_mut().session.state.live;
            area_damage::contact(&mut live.arena, None, collector_slot, u16::MAX, 266).unwrap();
        }
        frame(&mut campaign, PlayerCommand::default(), true, None);
        let simulation = campaign.simulation();
        let lethal = simulation.world_objects().castle_children().iter()
            .find(|row| row.active && row.source_entity_index == collector_slot).unwrap();
        assert!(lethal.life < 0 && !lethal.drawing_disabled());
        assert_eq!(simulation.source_arena().handle(collector_slot), Some(collector_handle));
        let lethal_marker = marker(simulation, collector_slot).unwrap();
        assert_eq!((lethal_marker.source_id, lethal_marker.position), (owner, lethal.position));
        assert!(lethal_marker.active, "a lethal mailbox on its own does not hide the minimap actor");

        frame(&mut campaign, PlayerCommand::default(), true, None);
        let simulation = campaign.simulation();
        assert_eq!(simulation.source_arena().handle(root.source_entity_index), Some(root_handle));
        assert_eq!(simulation.source_arena().handle(collector_slot), Some(collector_handle));
        let hidden = marker(simulation, collector_slot).expect("the hidden owner suppresses its raw row through this boundary");
        assert!(!hidden.active && hidden.control_flags & ENTITY_DRAW_DISABLED_BIT != 0);
        assert!(!campaign.simulation().source_top_status().balloons[0].present,
            "source balloon destruction/reclaim removes its HUD row");
        frame(&mut campaign, PlayerCommand::default(), true, None);
        let simulation = campaign.simulation();
        assert!(simulation.source_arena().resolve(collector_handle).is_none());
        assert!(marker(simulation, collector_slot).is_none(), "the retired collector releases its typed minimap input");
        assert!(!simulation.entities()[usize::from(collector_slot)].active,
            "the reclaimed raw record cannot reappear through minimap fallback");

        frame(&mut campaign, PlayerCommand::default(), true, None);
        let simulation = campaign.simulation();
        let current_root = simulation.world_objects().castle_for_owner(owner).unwrap();
        assert_eq!(simulation.source_arena().handle(current_root.source_entity_index), Some(root_handle));
        assert_eq!(current_root.defender_slots[0], collector_slot, "the real stock refill reuses the freed address");
        let replacement = simulation.source_arena().handle(collector_slot).unwrap();
        assert_ne!(replacement.generation, collector_handle.generation);
        assert!(simulation.source_arena().resolve(collector_handle).is_none());
        let replacement_actor = simulation.world_objects().castle_children().iter()
            .find(|row| row.active && row.source_entity_index == collector_slot).unwrap();
        let replacement_marker = marker(simulation, collector_slot).unwrap();
        assert!(replacement_actor.life > 0 && replacement_marker.active);
        assert_eq!((replacement_marker.class, replacement_marker.model, replacement_marker.action), (3, 3, 9));
        assert_eq!((replacement_marker.source_id, replacement_marker.position), (owner, replacement_actor.position));

        // A lethal root hit does not retrigger the nonlethal A4 byte195.
        assert!(campaign.simulation().world_objects().free_slot_count() > 0,
            "sub_5FCA0's real free-slot gate must admit stage destruction");
        assert!(campaign.simulation_mut().fixture_world_objects_mut().submit_damage(root.source_entity_index, root.max_life + 1, 266));
        assert_eq!(campaign.simulation_mut().fixture_world_objects_mut().resolve_damage(root.source_entity_index), Some(true));
        assert_eq!(campaign.simulation().world_objects().player_castle_aux_flags(), 0);
        // One action4 callback selects action6; its following callback runs
        // the actual stage-one final-loss operation. No visual timer is set.
        for _ in 0..2 {
            if campaign.simulation().source_top_status().castle.is_none() { break; }
            frame(&mut campaign, PlayerCommand::default(), true, None);
        }
        let removed = campaign.simulation().source_top_status();
        assert!(removed.castle.is_none(), "real source destruction removes the owner relation");
        assert_eq!((removed.balloon_panel_selector, removed.balloon_icon_selector), (54, 0));
        assert!(removed.balloons.iter().all(|row| !row.present));
        assert!(campaign.simulation().source_arena().resolve(root_handle).is_none()
            || campaign.simulation().world_objects().castle_for_owner(owner).is_none(),
            "a retained/reused old source address cannot retain the HUD relation");
        campaign.simulation_mut().reset();
        assert!(campaign.simulation().source_top_status().castle.is_none());
        assert_eq!(campaign.simulation().shared_spells().local_player().balloon_hit_frame_time, 0);
    }

    #[test]
    fn real_objective_expiry_requests_source_context_help_once_per_outer_frame() {
        use crate::campaign::journal::CampaignEffect;
        use crate::campaign::objective_speech::ObjectiveContextHelp;

        let baseline = CampaignSession::open(
            level_one_descriptor_fixture_path(), CampaignSelection::LEVEL1,
        ).expect("real ordinary objective owner");
        for show_help in [false, true] {
            for paused in [false, true] {
                let mut campaign = baseline.clone();
                campaign.set_speech_enabled(false);
                campaign.simulation_mut().set_help_enabled(show_help);
                let advance = |campaign: &mut CampaignSession| {
                    if paused {
                        campaign.paused_frame();
                    } else {
                        campaign.step(PlayerCommand::default(), 0);
                    }
                };
                // The ordinary opening phase, rather than a counter write,
                // installs the source's complete 200-frame textbox.
                for _ in 0..2 {
                    advance(&mut campaign);
                }
                assert_eq!(campaign.simulation().runtime().objective_textbox_ticks, 200);
                let tick = campaign.simulation().state.tick;
                let local = usize::from(campaign.simulation().runtime().local_player_slot);
                let color = usize::from(campaign.simulation().players()[local].player_color_index());
                let objective = campaign.simulation().runtime().objectives[color];
                let stage = campaign.simulation().runtime().stages[usize::from(objective.text_selector)].kind;
                let expected = ObjectiveContextHelp::for_stage(objective.is_level_end != 0, Some(stage)).event();
                let context_events = |campaign: &CampaignSession| {
                    campaign.simulation().effect_journal().records().iter().filter_map(|record| {
                        match record.effect {
                            CampaignEffect::Flight(event @ FlightEvent::ShowHelpHint { state: 8, .. }) => Some(event),
                            _ => None,
                        }
                    }).collect::<Vec<_>>()
                };
                for remaining in (0..200).rev() {
                    // Read/query repetition does not service the callback.
                    let hash = campaign.state_hash();
                    assert_eq!(campaign.simulation().runtime().objective_textbox_ticks, remaining + 1);
                    assert_eq!(campaign.state_hash(), hash);
                    advance(&mut campaign);
                    assert_eq!(campaign.simulation().runtime().objective_textbox_ticks, remaining);
                    assert_eq!(context_events(&campaign), if show_help && remaining == 0 { vec![expected] } else { vec![] });
                }
                assert_eq!(campaign.simulation().state.tick, if paused { tick } else { tick + 200 });
                advance(&mut campaign);
                assert_eq!(context_events(&campaign), if show_help { vec![expected] } else { vec![] });
                campaign.reset();
                assert!(context_events(&campaign).is_empty());
            }
        }
    }

    #[test]
    fn dynamic_castle_holder_preserves_phase_when_returning_to_ordinary_pickup() {
        let mut campaign = CampaignSession::open(
            level_one_descriptor_fixture_path(), CampaignSelection::LEVEL1,
        ).expect("real Level1 source package");
        let session = campaign.simulation_mut();
        // Controlled source group prerequisite, not an earned playthrough.
        // Use the real authored pickup constructor and acquisition callback.
        session.consume_authored_group(0, 0, 1).unwrap();
        let source = *session.world_objects().spell_pickups().iter()
            .find(|row| row.family == CASTLE_SPELL_FAMILY && row.active)
            .expect("group1 Castle jar");
        let slot = source.source_entity_index;
        let player = session.state.entity_index;
        session.set_entity_position(player, source.position).unwrap();
        for _ in 0..8 {
            assert!(session.step_dynamic_spell_pickup(0, slot, player, source.position, &[0]));
            if session.shared_spells().pickup(slot).unwrap().action == 6 { break; }
        }
        assert_eq!(session.shared_spells().pickup(slot).unwrap().action, 6);
        {
            let holder = session.session.state.live.shared_spells.pickup_mut(slot).unwrap();
            // A running, nonfresh active pulse exercises upkeep without
            // producing an unrelated Castle flyer in this focused test.
            holder.active_value = 1;
            holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
            holder.activation_value = 64;
            holder.mana_regen = 0;
        }
        let mut phase = session.shared_spells().pickup(slot).unwrap().phase;
        for _ in 0..10 {
            assert!(session.step_dynamic_castle_holder(0, slot));
            phase = phase.wrapping_add(1);
            let live = &session.session.state.live;
            let shared = live.shared_spells.pickup(slot).unwrap();
            let cursor = live.arena.spell_pickups().iter()
                .find(|row| row.source_entity_index == slot).unwrap();
            assert_eq!(shared.phase, phase);
            assert_eq!(cursor.phase, phase, "active holder must not leave an old cursor phase");
            assert_eq!(live.arena.entities[usize::from(slot)].phase, phase);
        }
        // Player-death cleanup returns this same carrier to ordinary action7.
        // Exercise its next callback with the acquisition position out of range.
        session.session.state.live.shared_spells.pickup_mut(slot).unwrap().set_source_action(7);
        assert!(session.session.state.live.arena.sync_spell_pickup_projection(slot, 7, source.position));
        let away = Position { x: source.position.x.wrapping_add(4096), ..source.position };
        assert!(session.step_dynamic_spell_pickup(0, slot, player, away, &[0]));
        phase = phase.wrapping_add(1);
        assert_eq!(session.shared_spells().pickup(slot).unwrap().phase, phase);
        assert_eq!(session.world_objects().spell_pickups().iter().find(|row| row.source_entity_index == slot).unwrap().phase, phase);
        assert_eq!(session.entities()[usize::from(slot)].phase, phase);
    }

    #[test]
    fn configured_static_scenery_rows_use_generic_construction_schedule_and_reclaim() {
        use crate::campaign::mc2_level_definition::Mc2LevelDefinition;
        use crate::level_definition::{LevelEntityKind, SceneryKind};
        use sim_definition::adapter::{activation_group_id, build_level_definition};
        use crate::world::scenery::static_objects;

        const GROUP: u16 = 200;
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/ribbon-20261104-integration/group-zero-owner-package-v4/level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2).unwrap();
        let definition = campaign.definition().clone();
        let original = campaign.simulation().semantic_level_definition().unwrap().clone();
        let original_bytes = std::fs::read(package.join("authored-level.bin")).unwrap();
        let original_features = crate::mission_content::authored_feature::parse_authored_features(&original_bytes).unwrap();
        assert!(original_features.iter().all(|row| row.activation_group != GROUP as i16));
        let unused = original_features.iter().filter(|row| row.index != 0 && row.kind == 0)
            .take(2).map(|row| row.index).collect::<Vec<_>>();
        assert_eq!(unused.len(), 2);
        // Declared source-language configuration, not shipped placements:
        // retain every original nonempty row and add only two dormant rows.
        // The generic group publisher, NewEvent, scheduler and DTO are real.
        let mut authored = original_bytes.clone();
        for (&index, model) in unused.iter().zip([4_i16, 5]) {
            let start = crate::mission_content::authored_feature::AUTHORED_FEATURE_OFFSET + usize::from(index) * 20;
            for (offset, value) in [(0, 2_u16), (2, model as u16), (4, 32 + model as u16), (6, 32), (8, GROUP)] {
                authored[start + offset..start + offset + 2].copy_from_slice(&value.to_le_bytes());
            }
        }
        let configured_features = crate::mission_content::authored_feature::parse_authored_features(&authored).unwrap();
        for row in original_features.iter().filter(|row| row.kind != 0) {
            assert_eq!(&configured_features[usize::from(row.index)], row);
        }
        let translated = Mc2LevelDefinition::catalog_binding(&authored, CampaignSelection::LEVEL2).unwrap();
        let mut entities = original.entities().to_vec();
        let mut authored_scenery = definition.scenery_bindings().clone();
        let mut authored_scenery_entities = definition.authored_scenery_entity_bindings();
        for &index in &unused {
            let id = translated.scenery_entity_by_authored_record.get(&index).unwrap();
            let entity = translated.semantic.entity(id).unwrap();
            assert_eq!(entity.kind(), LevelEntityKind::Scenery(SceneryKind::StaticObject));
            assert_eq!(entity.static_scenery(), Some(static_objects::Definition::default()));
            entities.push(entity.clone());
            authored_scenery.insert(index, SceneryKind::StaticObject);
            authored_scenery_entities.insert(index, id.clone());
        }
        let mut groups = original.activation_groups().collect::<Vec<_>>();
        groups.push(activation_group_id(GROUP));
        let level = build_level_definition(entities, original.objectives().to_vec(), groups).unwrap();
        assert_eq!(&level.entities()[..original.entities().len()], original.entities());
        assert_eq!(level.objectives(), original.objectives());
        let rival_wizard_by_id = definition.rival_wizard_selectors().iter().map(|(id, selector)| {
            let target = crate::campaign::objectives::rival_wizard::target_from_selector(*selector).unwrap();
            let sim = campaign.simulation();
            let bound = crate::campaign::objectives::rival_wizard::bind_target(
                &target, sim.players(), &sim.source_arena().entities,
            ).unwrap();
            (id.clone(), bound.entity_index)
        }).collect();
        let sim = campaign.simulation_mut();
        sim.bind_semantic_level_definition(SemanticLevelBindings {
            level,
            authored_creature_kinds: definition.creature_bindings().clone(),
            authored_creature_entities: definition.authored_creature_entity_bindings(),
            initial_source_creatures: definition.initial_creature_bindings().clone(),
            creature_models: definition.creature_models().clone(),
            authored_spells: definition.spell_bindings().clone(),
            spell_families: definition.spell_families().clone(),
            authored_buildings: definition.building_bindings().clone(),
            authored_building_entities: definition.authored_building_entity_bindings(),
            initial_source_buildings: definition.initial_building_bindings().clone(),
            authored_scenery, authored_scenery_entities,
            initial_source_scenery: definition.initial_scenery_bindings().clone(),
            authored_items: definition.item_bindings().clone(),
            authored_item_entities: definition.item_entity_bindings(),
            authored_switches: definition.switch_bindings().clone(),
            authored_switch_entities: definition.authored_switch_entity_bindings(),
            initial_source_switches: definition.initial_switch_bindings().clone(),
            initial_source_switch_entities: definition.initial_switch_entity_bindings().clone(),
            authored_mechanics: definition.mechanic_bindings().clone(),
            initial_source_mechanics: definition.initial_mechanic_bindings().clone(),
            authored_mechanic_entities: definition.mechanic_entity_bindings().clone(),
            initial_source_mechanic_entities: definition.initial_mechanic_entity_bindings().clone(),
            standing_building_chains: definition.standing_building_chains().clone(),
            rival_wizard_by_id,
        });
        sim.session.state.live.mission.authored_features_mut().copy_from_slice(&configured_features);
        sim.session.rebase();
        let baseline = sim.session.state.live.clone();
        let player = sim.state.entity_index;
        // Definition/asset admission must fail before NewEvent changes the
        // arena, source RNG, map topology or raw packets.
        for (properties, particles) in [
            (static_objects::Definition { max_life: 0 }, &sim.session.definition.presentation.particles[..]),
            (static_objects::Definition::default(), &[][..]),
        ] {
            let mut arena = sim.session.state.live.arena.clone();
            let mut terrain = sim.canonical_terrain().clone();
            let unchanged_arena = arena.clone();
            let unchanged_terrain = terrain.clone();
            assert!(static_objects::construct(&mut arena, &mut terrain, Position::default(),
                static_objects::Kind::Model4, properties, particles).is_err());
            assert_eq!(arena, unchanged_arena);
            assert_eq!(terrain, unchanged_terrain);
        }
        let rng = sim.source_global_rng();
        sim.publish_authored_group(0, player, GROUP, true).unwrap();
        assert_eq!(sim.source_global_rng(), rng, "these constructors draw no RNG");
        let births = sim.entities().iter().filter(|row| row.active && row.class == 2 && matches!(row.model, 4 | 5))
            .cloned().collect::<Vec<_>>();
        assert_eq!(births.len(), 2);
        for row in &births {
            let action = if row.model == 4 { 12 } else { 15 };
            let feature = &configured_features[usize::from(unused[usize::from(row.model - 4)])];
            let expected_position = feature.world_position(sim.canonical_terrain().ground_height(feature.world_position(0)));
            assert_eq!((row.class, row.action, row.position), (2, action, expected_position));
            assert_eq!((row.max_life, row.life, row.control_flags, row.actual_speed), (300, 300, 12, 16));
            assert_eq!((row.source_id, row.phase, row.entity_rng), (row.index, row.index as u8, row.index.wrapping_add(rng as u16)));
            assert_eq!(row.source_dword_10(), i32::from(row.index % 11));
            assert_eq!((row.parameter_relation, row.special_relation), (Some(59), EntitySpecialRelation::GlobalSpecialState));
            let particle = sim.session.definition.presentation.particles[48];
            assert_eq!((row.particle_parameter_index, row.array_yaw(), row.array_pitch(), row.array_roll(), row.array_fov()),
                (Some(48), (particle.rotation_speed / 2) as i16, (particle.speed / 2) as i16, (particle.speed / 2) as i16, (particle.rotation_speed / 2) as i16));
            assert!(sim.world_objects().map_chains().is_linked(row.index));
            let target = source_target::read(sim.source_arena(), source_target::Context::default(), row.index).unwrap().unwrap();
            assert_eq!((target.position, target.life, target.collision.unwrap().half_width), (row.position, 300, row.array_pitch()));
            assert_eq!(sim.scenery_kind_for_source_slot(row.index), Some(SceneryKind::StaticObject));
            assert!(sim.campaign_entity_presentations(0).unwrap().iter().any(|dto|
                dto.entity_index == row.index && dto.render_parameter_index == 48 && dto.position == row.position));
        }
        sim.step_level2_source_pass(0);
        assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })), "{:?}", sim.dispatch_events());
        let receipts = sim.cf10_production_schedule_receipts();
        for birth in &births {
            let mut expected = birth.clone();
            expected.set_phase(birth.phase.wrapping_add(1));
            assert_eq!(&sim.entities()[usize::from(birth.index)], &expected, "empty rule changes only scheduler phase");
            assert!(receipts.iter().any(|r| matches!(r, ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == birth.index)));
            assert!(receipts.iter().any(|r| matches!(r, ScheduleReceipt::EpilogueCompleted { slot, .. } if *slot == birth.index)));
        }
        // Explicit negative callback control: even a negative life/mailbox
        // packet does not gain invented death, motion or child behavior.
        let slot = births[0].index;
        let row = &mut sim.session.state.live.arena.entities[usize::from(slot)];
        row.set_life(-7);
        row.record[98..102].copy_from_slice(&900_i32.to_le_bytes());
        row.record[102..104].copy_from_slice(&player.to_le_bytes());
        let before = row.clone();
        sim.step_level2_source_pass(1);
        let mut expected = before;
        expected.set_phase(expected.phase.wrapping_add(1));
        assert_eq!(&sim.entities()[usize::from(slot)], &expected);
        let handle = sim.source_arena().handle(slot).unwrap();
        // The real source57390 class2 policy supplies hiding. No bespoke
        // destruction/lifetime is added; following UpdateEntities owns release.
        let position = sim.entities()[usize::from(slot)].position;
        {
            let live = &mut sim.session.state.live;
            crate::world::terrain::disasters::mc2::burial::cell(
                &mut live.arena, None, (position.x >> 8) as u8, (position.y >> 8) as u8, player,
            ).unwrap();
        }
        assert_eq!(sim.source_arena().handle(slot), Some(handle));
        assert!(sim.entities()[usize::from(slot)].drawing_disabled());
        sim.step_level2_source_pass(2);
        assert!(sim.source_arena().resolve(handle).is_none());
        assert!(!sim.world_objects().map_chains().is_linked(slot));
        assert!(sim.world_objects().free_source_slots().contains(&slot));
        assert_eq!(sim.entities()[usize::from(slot)].class, 0);
        assert!(sim.campaign_entity_presentations(0).unwrap().iter().all(|dto| dto.entity_index != slot));
        sim.reset();
        assert_eq!(sim.session.state.live, baseline);
        sim.publish_authored_group(0, player, GROUP, true).unwrap();
        assert_eq!(sim.entities().iter().filter(|row| row.active && row.class == 2 && matches!(row.model, 4 | 5))
            .cloned().collect::<Vec<_>>(), births, "configured reset preserves exact constructor packets");
    }

    #[test]
    fn configured_actor_writer_trace_preserves_other_target_and_generation() {
        // Configured mailbox/observer control over two genuine reset actors.
        // No scheduled attack, natural replacement or pressure producer is claimed.
        let package = std::env::var_os("MC_LEVEL9_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/ribbon-20261104-integration/group-zero-owner-package-v4/level9"),
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(9).unwrap())
            .unwrap()
            .simulation()
            .clone();
        let first = session.source_arena().handle(67).unwrap();
        let second = session.source_arena().handle(68).unwrap();
        let player = session.state.entity_index;
        area_damage::start_actor_damage_trace(&[first, second]);
        {
            // Source scope is configured metadata in this negative, not a
            // manufactured Meteor or evidence of an ordinary effect producer.
            let _source = area_damage::trace_effect_source(player);
            area_damage::replace_source_bounty(
                &mut session.session.state.live.arena,
                None,
                first.source_slot,
                1600,
                player,
            )
            .unwrap();
            area_damage::replace_source_bounty(
                &mut session.session.state.live.arena,
                None,
                second.source_slot,
                3200,
                player,
            )
            .unwrap();
        }
        let original = area_damage::current_actor_mailbox_writer(first, (1600, player)).unwrap();
        let untouched = area_damage::current_actor_mailbox_writer(second, (3200, player)).unwrap();
        assert!(untouched.sequence > original.sequence);
        assert_eq!(original.target, first);
        assert_eq!(untouched.target, second);
        area_damage::replace_source_bounty(
            &mut session.session.state.live.arena,
            None,
            first.source_slot,
            1600,
            player,
        )
        .unwrap();
        let replacement = area_damage::current_actor_mailbox_writer(first, (1600, player)).unwrap();
        assert_eq!(replacement.mailbox, original.mailbox);
        assert!(replacement.sequence > untouched.sequence);
        assert_eq!(replacement.source, area_damage::PlayerMailboxSource::Other);
        assert_eq!(
            area_damage::current_actor_mailbox_writer(second, (3200, player)),
            Some(untouched),
            "an identical overwrite retires only the actual target's old attribution"
        );
        let different_generation = SourceEntityHandle {
            source_slot: first.source_slot,
            generation: first.generation.wrapping_add(1),
        };
        assert!(
            area_damage::current_actor_mailbox_writer(different_generation, (1600, player))
                .is_none(),
            "another incarnation cannot qualify using this generation's identical packet"
        );
        assert_eq!(
            session.source_arena().handle(first.source_slot),
            Some(first)
        );
        assert_eq!(
            session.source_arena().handle(second.source_slot),
            Some(second)
        );
    }

    #[test]
    fn ordinary_level_nine_manticore_attacks_reach_damage_and_live_slowing_recovery() {
        use crate::level_definition::CREATURE17_CLASS_PROPERTIES as RULES;
        use std::collections::BTreeMap;

        let package = std::env::var_os("MC_LEVEL9_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/ribbon-20261104-integration/group-zero-owner-package-v4/level9"),
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(9).unwrap())
            .expect("whole ordinary Level9 owner package")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        let player_handle = session.source_arena().handle(player).unwrap();
        let actor = session.source_arena().handle(67).unwrap();
        assert_eq!(
            (
                session.entities()[67].class,
                session.entities()[67].model,
                session.entities()[67].action,
                session.entities()[67].record[76],
                session.entities()[67].record[77]
            ),
            (5, 17, 143, 2, 1)
        );
        // Declared carried Basic Fireball and initial player survival resources.
        // The original owner actor, phase, RNG, life, target and route are intact.
        session.apply_carried_spell_families(&[0], Some(0)).unwrap();
        {
            let live = &mut session.session.state.live;
            live.player_life = 200_000;
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_max_life(200_000);
            parent.set_life(200_000);
            let parent = parent.clone();
            live.shared_spells
                .sync_player_entity_from_authority(&parent);
        }
        let mut quiet = Position {
            x: 100 * 256,
            y: 100 * 256,
            z: 0,
        };
        quiet.z = session
            .canonical_terrain()
            .ground_height(quiet)
            .wrapping_add(768);
        session.set_entity_position(player, quiet).unwrap();
        for _ in 0..256 {
            if session.session.state.live.player_protection_ticks == 0 {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            session.set_entity_position(player, quiet).unwrap();
        }
        assert_eq!(session.session.state.live.player_protection_ticks, 0);
        assert_eq!(session.source_arena().handle(67), Some(actor));
        let original = session.entities()[67].clone();
        assert!(original.life > 250);
        let source_id = original.source_id;
        let parent = session.shared_spells().player_entity().clone();
        // Three finite player-only observation boundaries: a public provocation
        // firing line; one fixed ranged exposure pose; one interception of an
        // already emitted real projectile. After that one placement the player
        // retains its real flight trajectory, with forward input for eight
        // actual flight visits after the genuine slowing hit. No NPC is tracked
        // or rewritten, and no projectile/effect is injected or relocated.
        let yaw = 0_i16;
        let mut launch = original.position;
        crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 384);
        let mut anchor = launch;
        let parent_yaw =
            yaw.wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity) & 2047;
        crate::move_entity(&mut anchor, parent_yaw.wrapping_add(512), 0, 256);
        let centre = original.position.z.wrapping_add(original.array_yaw());
        anchor.z = centre
            .wrapping_sub(parent.array_fov())
            .max(
                session
                    .canonical_terrain()
                    .ground_height(anchor)
                    .wrapping_add(256),
            )
            .max(
                session
                    .canonical_terrain()
                    .ground_height(launch)
                    .wrapping_add(256),
            );
        launch.z = anchor.z.wrapping_add(parent.array_fov());
        let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
            launch,
            Position {
                z: centre,
                ..original.position
            },
        );
        let mut ranged_pose = original.position;
        crate::move_entity(&mut ranged_pose, yaw.wrapping_add(1024), 0, 3328);
        ranged_pose.z = session
            .canonical_terrain()
            .ground_height(ranged_pose)
            .wrapping_add(512);
        let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 0)
            .unwrap() as i8;
        session.set_entity_position(player, anchor).unwrap();
        session.set_level2_player_aim_for_test(yaw, pitch);
        area_damage::start_player_damage_trace(player_handle);
        let mut shots = BTreeMap::<(u16, u32), EntitySnapshot>::new();
        let mut impacts = BTreeMap::<(u16, u32), SourceEntityHandle>::new();
        let mut contacts = BTreeMap::<u64, ActorContactDamageReceipt>::new();
        let mut public_launch = false;
        let mut public_hit = false;
        let mut intercepted = false;
        let mut stance = false;
        let mut melee_consumed = false;
        let mut slowed = None;
        let mut forward_visits = 0;
        let mut slowing_flight = Vec::new();
        let mut changed_live_movement = false;
        let mut recovered = false;
        let mut cleanup = false;
        let mut sounds = 0;
        let mut history = Vec::new();
        for turn in 0..360 {
            assert_eq!(
                session.source_arena().handle(67),
                Some(actor),
                "original Manticore generation: {history:?}"
            );
            assert_eq!(session.source_arena().handle(player), Some(player_handle));
            if !intercepted
                && let Some((key, _)) = shots.iter().find(|(key, _)| {
                    session
                        .source_arena()
                        .handle(key.0)
                        .is_some_and(|handle| handle.generation == key.1)
                        && session.entities()[usize::from(key.0)].active
                        && !session.entities()[usize::from(key.0)].drawing_disabled()
                        && (
                            session.entities()[usize::from(key.0)].class,
                            session.entities()[usize::from(key.0)].model,
                        ) == (9, 20)
                })
            {
                let packet = &session.entities()[usize::from(key.0)];
                anchor = packet.position;
                crate::move_entity(&mut anchor, packet.yaw, packet.pitch, packet.actual_speed);
                session.set_entity_position(player, anchor).unwrap();
                intercepted = true;
            }
            if !intercepted {
                session.set_entity_position(player, anchor).unwrap();
            }
            let move_after_slowing = slowed.is_some() && forward_visits < 8;
            let journal_start = session.effect_journal().records().len();
            session.start_creature17_trace();
            area_damage::start_fireball_launch_trace();
            session.step_outer_turn(
                if turn == 0 {
                    PlayerCommand {
                        opcode: 6,
                        argument_1: fire_ui,
                        flags: 0x40,
                        ..PlayerCommand::default()
                    }
                } else if move_after_slowing {
                    PlayerCommand {
                        flags: 0x01,
                        ..PlayerCommand::default()
                    }
                } else {
                    PlayerCommand::default()
                },
                0,
            );
            public_launch |= area_damage::take_fireball_launch_trace()
                .iter()
                .any(|shot| shot.2 == player);
            let _ = area_damage::take_fireball_impact_birth_trace();
            let trace = session.take_creature17_trace();
            if move_after_slowing {
                forward_visits += trace
                    .flight
                    .iter()
                    .filter(|flight| {
                        flight.target == player_handle
                            && flight.evidence.movement_resolution != "skipped"
                    })
                    .count();
            }
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "turn{turn}: {:?}",
                session.dispatch_events()
            );
            let mut pursuit_callbacks = 0;
            for callback in trace
                .callbacks
                .iter()
                .filter(|callback| callback.source == actor)
            {
                let after = callback
                    .after
                    .expect("ordinary actor survives its nonlethal provocation");
                assert!(
                    after.life >= 0,
                    "natural encounter must retain the original actor: {history:?}"
                );
                pursuit_callbacks += usize::from(callback.before.action == 138);
                if callback.before.pending_attacker == player
                    && callback.before.pending_damage == 250
                    && after.life == callback.before.life - 250
                    && after.target == player
                {
                    assert!(public_launch);
                    if !public_hit {
                        anchor = ranged_pose;
                    }
                    public_hit = true;
                }
                stance |= after.attack_phase == 2
                    && after.descriptor == 87; // Pinned sub_24930 strike descriptor.
                if let Some((target, damage, attacker)) = callback.melee {
                    assert_eq!(
                        (target, damage, attacker),
                        (
                            player_handle,
                            i32::from(RULES.constructor_subspell),
                            source_id
                        )
                    );
                }
                if let Some((handle, ref packet)) = callback.projectile {
                    assert_eq!(
                        (
                            packet.class,
                            packet.model,
                            packet.action,
                            packet.source_id,
                            packet.source_word_96(),
                            packet.subspell_index
                        ),
                        (9, 20, 21, source_id, player, RULES.projectile_damage)
                    );
                    shots.insert((handle.source_slot, handle.generation), packet.clone());
                }
                if history.len() == 32 {
                    history.remove(0);
                }
                history.push((
                    turn,
                    callback.before.action,
                    after.action,
                    after.attack_phase,
                    after.position,
                    after.life,
                    after.target,
                ));
            }
            let actual_sounds = session.effect_journal().records()[journal_start..]
                .iter()
                .filter(|record| {
                    matches!(
                        record.effect,
                        crate::campaign::journal::CampaignEffect::Flight(
                            FlightEvent::PrepareSound {
                                audio_site: crate::MissionAudioSite::ManticorePursuit,
                                entity_index: 67,
                                sound_id: 58,
                                ..
                            }
                        )
                    )
                })
                .count();
            assert_eq!(
                actual_sounds, pursuit_callbacks,
                "one actual native sound at each138 entry"
            );
            sounds += actual_sounds;
            for contact in trace
                .contacts
                .iter()
                .filter(|receipt| receipt.producer == actor)
            {
                assert_eq!(
                    (
                        contact.current_producer,
                        contact.target,
                        contact.payload,
                        contact.attacker
                    ),
                    (
                        Some(actor),
                        player_handle,
                        i32::from(RULES.constructor_subspell),
                        source_id
                    )
                );
                let expected = if contact.mailbox_before.1 != 0 {
                    contact.payload
                } else {
                    contact.mailbox_before.0.wrapping_add(contact.payload)
                };
                assert_eq!(contact.mailbox_after, (expected, source_id));
                contacts.insert(contact.writer_sequence.unwrap(), *contact);
            }
            for consumed in area_damage::take_player_damage_consumptions() {
                if let Some(writer) = consumed.writer
                    && let Some(contact) = contacts.remove(&writer.sequence)
                {
                    assert_eq!(
                        (
                            writer.source,
                            consumed.target,
                            writer.mailbox,
                            consumed.mailbox
                        ),
                        (
                            area_damage::PlayerMailboxSource::Contact(actor),
                            player_handle,
                            contact.mailbox_after,
                            contact.mailbox_after
                        )
                    );
                    assert!(consumed.event_cursor >= contact.event_cursor);
                    assert_eq!(
                        consumed.life_after,
                        consumed.life_before - consumed.mailbox.0
                    );
                    assert!(
                        matches!(session.world_objects().events().get(consumed.event_cursor),
                        Some(EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage, lethal: false })
                            if *target_entity_index == player && *attacker_entity_index == source_id && *damage == consumed.mailbox.0)
                    );
                    melee_consumed = true;
                }
            }
            let pending = area_damage::latest_player_mailbox_writer().map(|write| write.sequence);
            contacts.retain(|sequence, _| Some(*sequence) == pending);
            for impact in &trace.impacts {
                if shots
                    .contains_key(&(impact.projectile.source_slot, impact.projectile.generation))
                {
                    assert_eq!(
                        (
                            impact.packet.class,
                            impact.packet.model,
                            impact.packet.action,
                            impact.packet.source_id,
                            impact.packet.subspell_index
                        ),
                        (10, 65, 70, source_id, RULES.projectile_damage)
                    );
                    impacts.insert(
                        (impact.impact.source_slot, impact.impact.generation),
                        impact.projectile,
                    );
                }
            }
            for status in &trace.slowing {
                if impacts.contains_key(&(status.source.source_slot, status.source.generation)) {
                    assert_eq!(status.target, player_handle);
                    assert_eq!(status.after.0, status.before.0 + 1);
                    assert_eq!(status.after.1, 8);
                    if status.before.0 == 0 {
                        assert_eq!(status.after.2, -80);
                    }
                    assert_eq!(
                        status.palette,
                        Some(crate::world::fields::PaletteRequest {
                            mode: 3,
                            count: 171 * i16::from(status.after.0) / 3 + 85,
                        })
                    );
                    assert!(status.source_hidden);
                    slowed = Some(status.source);
                }
            }
            for movement in &trace.flight {
                if movement.target != player_handle
                    || movement.before.speed_modifier == 0
                    || movement.evidence.movement_resolution == "skipped"
                {
                    continue;
                }
                let before = &movement.before;
                let after = &movement.after;
                if slowing_flight.len() < 32 {
                    slowing_flight.push((
                        turn,
                        before.speed_modifier,
                        before.speed_modifier_counter,
                        after.actual_speed,
                        movement.tether,
                        movement.evidence,
                    ));
                }
                let next = before.speed_modifier_counter.wrapping_sub(1);
                let stage = if next == 0 {
                    before.speed_modifier - 1
                } else {
                    before.speed_modifier
                };
                let counter = if next == 0 && stage != 0 { 8 } else { next };
                assert_eq!(
                    (after.speed_modifier, after.speed_modifier_counter),
                    (stage, counter)
                );
                if stage == 0 {
                    assert_eq!(movement.palette_submode, 1);
                    recovered = true;
                }
                if slowed.is_none()
                    || movement.tether.holder.is_some()
                    || movement.tether.target.is_some()
                    || movement.evidence.movement_resolution != "accepted"
                    || before.immobilize_counter != 0
                {
                    continue;
                }
                // Reconstruct this ACTUAL player callback's proposed point,
                // including its real heading, pitch, recoil and impulses. The
                // only comparison removes the source translation multiplier.
                let proposal = |modifier: u8| {
                    let scale =
                        |speed: i16| (i32::from(speed) * (4 - i32::from(modifier)) / 4) as i16;
                    let mut point = movement.evidence.before;
                    crate::move_entity(
                        &mut point,
                        after.yaw,
                        after.effective_pitch,
                        scale(after.actual_speed),
                    );
                    crate::move_entity(
                        &mut point,
                        after.yaw.wrapping_add(512) & 2047,
                        0,
                        scale(after.strafe_speed),
                    );
                    crate::move_entity(
                        &mut point,
                        before.recoil_yaw,
                        0,
                        before.recoil_speed.min(crate::RECOIL_POSITIVE_CAP),
                    );
                    point.x = point.x.wrapping_add_signed(before.impulse_x);
                    point.y = point.y.wrapping_add_signed(before.impulse_y);
                    point.z = point.z.wrapping_add(before.impulse_z);
                    point
                };
                let expected = proposal(before.speed_modifier);
                assert_eq!(
                    movement.evidence.proposed, expected,
                    "actual slowed displacement includes recoil/collision order"
                );
                assert_eq!(
                    (movement.evidence.committed.x, movement.evidence.committed.y),
                    (expected.x, expected.y)
                );
                changed_live_movement |= expected != proposal(0) && after.actual_speed != 0;
            }
            if let Some(impact) = slowed {
                let parent = impacts[&(impact.source_slot, impact.generation)];
                cleanup = session.source_arena().handle(impact.source_slot) != Some(impact)
                    && session.source_arena().handle(parent.source_slot) != Some(parent);
            }
            if public_hit
                && stance
                && melee_consumed
                && slowed.is_some()
                && changed_live_movement
                && recovered
                && cleanup
            {
                break;
            }
        }
        assert!(
            public_launch
                && public_hit
                && stance
                && melee_consumed
                && slowed.is_some()
                && changed_live_movement
                && recovered
                && cleanup
                && sounds != 0,
            "original67 must naturally provoke/strike/fire and slow real player movement through recovery/reclaim: public={public_launch}/{public_hit} stance={stance} melee={melee_consumed} shots={shots:?} slowing={slowed:?} movement={changed_live_movement} recovered={recovered} cleanup={cleanup} sounds={sounds} forward_visits={forward_visits} flight={slowing_flight:?} history={history:?}"
        );
    }

    #[test]
    fn configured_player_mailbox_identical_overwrite_retires_contact_attribution() {
        // Explicit mailbox-boundary control, not an ordinary Firefly producer.
        // Both writers and the life consumer are canonical. Only the real
        // player's input mailbox and the observer's source tag are configured.
        let mut session = crate::native_world::tests::level_two_campaign_session();
        let player = session.state.entity_index;
        let target = session.source_arena().handle(player).unwrap();
        area_damage::start_player_damage_trace(target);
        area_damage::replace_source_bounty(
            &mut session.session.state.live.arena,
            None,
            player,
            200,
            0,
        )
        .unwrap();
        session.start_firefly_attack_trace();
        {
            let _source = ActorContactTrace(CURRENT_ACTOR_CONTACT_SOURCE.with(|source| source.replace(Some(target))));
            session.queue_player_contact_damage(300, player);
        }
        let receipt = session.take_firefly_attack_trace().contacts.pop().unwrap();
        assert_eq!(receipt.mailbox_after, (500, player));
        let contact_sequence = receipt.writer_sequence.unwrap();
        // A true accepted replacement stores the IDENTICAL tuple. Comparing
        // values, owner and old matching events cannot distinguish these writes.
        area_damage::replace_source_bounty(
            &mut session.session.state.live.arena,
            None,
            player,
            500,
            player,
        )
        .unwrap();
        let replacement = area_damage::latest_player_mailbox_writer().unwrap();
        assert_eq!(replacement.mailbox, receipt.mailbox_after);
        assert!(replacement.sequence > contact_sequence);
        assert_eq!(replacement.source, area_damage::PlayerMailboxSource::Other);
        let before = session.canonical_player_life_for_test();
        assert_eq!(
            session.consume_player_damage(),
            Some((500, player, false))
        );
        let consumed = area_damage::take_player_damage_consumptions();
        assert_eq!(consumed.len(), 1);
        assert_eq!(consumed[0].writer, Some(replacement));
        assert_ne!(
            consumed[0].writer.unwrap().sequence,
            contact_sequence,
            "the overwritten contact cannot satisfy the real-consumption join"
        );
        assert_eq!(
            (consumed[0].life_before, consumed[0].life_after),
            (before, before - 500)
        );
        assert!(area_damage::latest_player_mailbox_writer().is_none());
        assert_eq!(session.consume_player_damage(), None);
        assert!(
            area_damage::take_player_damage_consumptions().is_empty(),
            "one actual consumption cannot qualify a second attack"
        );
    }

    #[test]
    fn ordinary_cave_ground_feature_schedules_smoke_current_parent_tail_and_reclaim() {
        use crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG;
        use crate::campaign::journal::CampaignEffect;
        fn set_turn(session: &mut Mc2Simulation, turn: i32) {
            let live = &mut session.session.state.live;
            let local = live.shared_spells.local_player.slot;
            live.shared_spells.local_player.turn = turn;
            live.shared_spells.local_player.record[8..12].copy_from_slice(&turn.to_le_bytes());
            for player in live.shared_spells.players.iter_mut().chain(live.core.players.iter_mut())
                .filter(|player| player.slot == local)
            {
                player.turn = turn;
                player.record[8..12].copy_from_slice(&turn.to_le_bytes());
            }
        }
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level4");
        let base = CampaignSession::open(package, CampaignSelection::ordinary(4).unwrap())
            .expect("unmodified ordinary Cave owner package").simulation().clone();
        assert_eq!(base.canonical_terrain().map_type(), MapType::Cave);
        assert_eq!(base.players().iter().find(|player| player.slot == 0).unwrap()
            .banishment_state_0x006, Some(1));
        let generations = base.entities().iter().map(|row| base.world_objects().slot_generation(row.index))
            .collect::<Vec<_>>();
        // Only turn/RNG are declared producer prerequisites. Each trial runs
        // the actual complete source pass and its unfiltered terrain scan;
        // no feature, child, target, or eligible tile is installed by hand.
        let mut ready = None;
        for seed in 0..64 {
            let mut candidate = base.clone();
            set_turn(&mut candidate, 8);
            candidate.session.state.live.arena.objects.global_rng = seed;
            candidate.step_level2_source_pass(0);
            let source = candidate.entities().iter().find(|row| row.active
                && (row.class, row.model, row.action) == (10, 86, 93)
                && candidate.world_objects().slot_generation(row.index) != generations[usize::from(row.index)])
                .cloned();
            let Some(source) = source else { continue; };
            assert_eq!((source.max_life, source.life, source.phase),
                (9, 8, (source.index as u8).wrapping_add(1)),
                "ambient birth participates in this same numeric scan");
            set_turn(&mut candidate, 9);
            for _ in 0..4 { candidate.step_level2_source_pass(0); }
            let current = &candidate.entities()[usize::from(source.index)];
            if current.active && !current.drawing_disabled() && current.life == 4 {
                ready = Some((candidate, source.index));
                break;
            }
        }
        let (ready, parent) = ready.expect("the real ambient producer reaches its ordinary sixth visit");
        let parent_generation = ready.world_objects().slot_generation(parent);
        let parent_particle = ready.entities()[usize::from(parent)].particle_parameter_index.unwrap();
        assert!((332..=334).contains(&parent_particle));
        let mut normal_audio = false;
        let mut alias_audio = false;
        for alias in [false, true] {
            for sound_seed in [0, 1] {
                let mut session = ready.clone();
                if alias {
                    // Real49F90 captures the ordinary replaceable ground
                    // feature. Exhaustion is an explicit pressure control;
                    // model87 has no multi-row admission budget.
                    let reset = session.session.baseline.arena.objects.slots.free_slots.clone();
                    let live = &mut session.session.state.live;
                    live.arena.objects.exhaust_new_event_capacity_for_test();
                    for row in &mut live.arena.entities {
                        if row.index != parent {
                            row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
                        }
                    }
                    assert_ne!(live.arena.entities[usize::from(parent)].control_flags & SOURCE_REPLACEABLE_FLAG, 0);
                    live.arena.rebuild_source_arena_with_terrain(&mut live.terrain, &reset).unwrap();
                    live.arena.objects.exhaust_new_event_capacity_for_test();
                    assert!(live.arena.objects.free_source_slots().is_empty());
                }
                session.session.state.live.arena.objects.global_rng = sound_seed;
                let journal_start = session.effect_journal().records().len();
                let parent_phase = session.entities()[usize::from(parent)].phase;
                let parent_position = session.entities()[usize::from(parent)].position;
                let before = session.entities().iter().map(|row| session.world_objects().slot_generation(row.index))
                    .collect::<Vec<_>>();
                session.step_level2_source_pass(0);
                let smoke = session.entities().iter().find(|row| row.active
                    && (row.class, row.model, row.action) == (10, 87, 94)
                    && session.world_objects().slot_generation(row.index) != before[usize::from(row.index)])
                    .cloned().expect("actual scheduled action93 constructs FadingSmoke87");
                let smoke_generation = session.world_objects().slot_generation(smoke.index);
                assert_eq!(smoke.particle_parameter_index, Some(67));
                assert!((17..=39).contains(&smoke.max_life));
                if alias {
                    assert_eq!(smoke.index, parent);
                    assert_ne!(smoke_generation, parent_generation);
                    assert_eq!((smoke.position, smoke.life, smoke.record[96], smoke.phase),
                        (Position::default(), smoke.max_life - 1, 1, (parent as u8).wrapping_add(1)),
                        "action93 continues current-parent decrement/animation; action94 waits until the next visit");
                } else {
                    assert_ne!(smoke.index, parent);
                    let source = &session.entities()[usize::from(parent)];
                    assert_eq!((source.life, source.phase), (3, parent_phase.wrapping_add(1)));
                    assert_eq!(smoke.life, smoke.max_life - i32::from(smoke.index > parent));
                }
                let sound = if alias { 67_u16.wrapping_sub(282) } else { parent_particle - 282 };
                for record in &session.effect_journal().records()[journal_start..] {
                    if matches!(record.effect, CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index, sound_id, .. }) if entity_index == parent && sound_id == sound)
                    {
                        assert_eq!(record.audio.is_some(), !alias,
                            "unsupported signed source sound remains a request, without an invalid prepared descriptor");
                        if alias { alias_audio = true; } else { normal_audio = true; }
                    }
                }
                let observer = Position { z: smoke.position.z.wrapping_add(1_024), ..smoke.position };
                session.set_entity_position(session.state.entity_index, observer).unwrap();
                let dto = session.campaign_entity_presentations(0).unwrap().into_iter()
                    .find(|view| view.entity_index == smoke.index).expect("the real smoke reaches original sprite projection");
                assert_eq!(dto.render_parameter_index, 67);
                if alias {
                    let z = smoke.position.z;
                    session.step_level2_source_pass(0);
                    let moved = &session.entities()[usize::from(smoke.index)];
                    assert_ne!(moved.position.z, z, "the following source visit now runs action94 physics");
                }
                let mut hidden = None;
                for _ in 0..64 {
                    let current = &session.entities()[usize::from(smoke.index)];
                    assert_eq!(session.world_objects().slot_generation(smoke.index), smoke_generation);
                    if current.drawing_disabled() {
                        assert!(!session.world_objects().free_source_slots().contains(&smoke.index));
                        assert!(session.world_objects().map_chains.is_linked(smoke.index));
                        hidden = Some(current.clone());
                        break;
                    }
                    session.step_level2_source_pass(0);
                }
                let hidden = hidden.expect("source smoke naturally hides after its lifetime");
                assert!(!session.campaign_entity_presentations(0).unwrap().iter()
                    .any(|view| view.entity_index == smoke.index));
                session.step_level2_source_pass(0);
                assert!(session.world_objects().free_source_slots().contains(&smoke.index));
                assert!(!session.world_objects().map_chains.is_linked(smoke.index));
                let retained = &session.entities()[usize::from(smoke.index)];
                assert_eq!((retained.class, retained.model, retained.life, retained.position),
                    (0, 87, hidden.life, hidden.position));
                assert_eq!(retained.control_flags & 4, 0);
                assert!(alias || parent_position != Position::default());
            }
        }
        assert!(normal_audio && alias_audio, "both current-parent source sound branches are observed");
    }

    #[test]
    fn source_family_feedback_updates_owner_progression_and_rejects_non_human_owner() {
        let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-1pb-16-level2-full-build-v2");
        let campaign = crate::campaign::CampaignSession::open(
            package,
            crate::campaign::spec::CampaignSelection::LEVEL2,
        ).unwrap();
        let mut live = campaign.simulation().session.state.live.clone();
        let owner = live.core.state.entity_index;
        let castle = usize::from(CASTLE_SPELL_FAMILY);
        assert!(live.core.players.iter().any(|player| player.entity_index == owner));
        assert!(live.core.context.spell_fire.as_ref()
            .is_some_and(|fire| fire.caster.entity_index == owner));
        // Declared arithmetic control: a non-Castle source award must
        // publish sub_6D9C0's cross-family Castle cap at the same boundary.
        for player in live.shared_spells.players.iter_mut().chain(live.core.players.iter_mut())
            .filter(|player| player.entity_index == owner)
        {
            player.runtime_spell_experience[castle] = 12;
            player.record[164 + castle * 4..168 + castle * 4]
                .copy_from_slice(&12_i32.to_le_bytes());
        }
        live.shared_spells.local_player.runtime_spell_experience[castle] = 12;
        live.shared_spells.spell_experience[castle] = 12;
        if let Some(fire) = live.core.context.spell_fire.as_mut()
            && fire.caster.entity_index == owner
        {
            fire.spell_experience[castle] = 12;
        }
        let before = live.shared_spells.players.iter()
            .find(|player| player.entity_index == owner).unwrap().runtime_spell_experience[19];
        award_family_spell_experience(
            &live.arena,
            &mut live.shared_spells,
            &mut live.core.players,
            live.core.context.spell_fire.as_mut(),
            owner,
            19,
            3,
        );
        for player in live.shared_spells.players.iter().chain(live.core.players.iter())
            .filter(|player| player.entity_index == owner)
        {
            assert_eq!(player.runtime_spell_experience[19], before.wrapping_add(3));
            assert_eq!(player.runtime_spell_experience[castle], 7);
        }
        if let Some(fire) = live.core.context.spell_fire.as_ref()
            && fire.caster.entity_index == owner
        {
            assert_eq!(fire.spell_experience[19], before.wrapping_add(3));
            assert_eq!(fire.spell_experience[castle], 7);
        }
        award_source_spell_experience(&mut live, owner, 19, -2);
        for player in live.shared_spells.players.iter().chain(live.core.players.iter())
            .filter(|player| player.entity_index == owner)
        {
            assert_eq!(player.runtime_spell_experience[19], before.wrapping_add(1));
        }
        if let Some(fire) = live.core.context.spell_fire.as_ref()
            && fire.caster.entity_index == owner
        {
            assert_eq!(fire.spell_experience[19], before.wrapping_add(1));
        }
        award_source_spell_experience(&mut live, owner, 19, 0x8000);
        let signed_boundary = before.wrapping_add(1).wrapping_add(i32::from(i16::MIN));
        for player in live.shared_spells.players.iter().chain(live.core.players.iter())
            .filter(|player| player.entity_index == owner)
        {
            assert_eq!(player.runtime_spell_experience[19], signed_boundary);
        }
        if let Some(fire) = live.core.context.spell_fire.as_ref()
            && fire.caster.entity_index == owner
        {
            assert_eq!(fire.spell_experience[19], signed_boundary);
        }
        let player = &mut live.arena.entities[usize::from(owner)];
        player.model = 1;
        player.record[68] = 1;
        award_family_spell_experience(
            &live.arena,
            &mut live.shared_spells,
            &mut live.core.players,
            live.core.context.spell_fire.as_mut(),
            owner,
            19,
            1,
        );
        assert_eq!(live.shared_spells.players.iter()
            .find(|player| player.entity_index == owner).unwrap().runtime_spell_experience[19],
            signed_boundary);
        live.arena.entities[usize::from(owner)].model = 0;
        live.arena.entities[usize::from(owner)].record[68] = 0;
        // Wind's retired adapter checked absent and reclaimed owners too;
        // retain those guards on the one runtime reward transition.
        for absent in [0, u16::MAX] {
            let mut missing = live.clone();
            award_source_spell_experience(&mut missing, absent, 21, 3);
            assert_eq!(missing, live, "a missing owner cannot award Wind experience");
        }
        let mut reclaimed = live.clone();
        reclaimed.arena.entities[usize::from(owner)].reclaim_source_row();
        let before_reclaimed_award = reclaimed.clone();
        award_source_spell_experience(&mut reclaimed, owner, 21, 3);
        assert_eq!(reclaimed, before_reclaimed_award,
            "a reclaimed human's stale inventory cannot award Wind experience");
        live.shared_spells.set_mission_rewards(crate::campaign::rewards::MissionRewards::Suppressed);
        let suppressed = live.clone();
        award_source_spell_experience(&mut live, owner, 19, 1);
        award_source_spell_experience(&mut live, owner, u8::MAX, 1);
        assert_eq!(live, suppressed, "completed-entry suppression precedes family lookup and publishes no reward");
    }

    #[test]
    fn source24_group_two_strips_receive_group_three_close_commands() {
        let package = std::env::var_os("MC_LEVEL25_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/mc-bhq10-owner-v3-level25-20261029"),
            std::path::PathBuf::from,
        );
        let cache = std::env::var_os("MC_LEVEL25_ENVIRONMENT").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/current-level25-environment"),
            std::path::PathBuf::from,
        );
        let mut campaign = CampaignSession::open_with_owner_cache(
            package,
            cache,
            CampaignSelection::ordinary(25).unwrap(),
        ).expect("actual source24 owner package opens");

        // These are declared progression boundaries, not a claim that the
        // preceding Firefly and creature waves were completed here. Both
        // groups use all their actual authored rows and normal constructors.
        campaign.simulation_mut().activate_authored_group_prerequisite_for_test(2)
            .expect("actual group2 constructs its unfiltered authored rows");
        let expected = [(21_u16, 115_u16, 96_u16), (22, 140, 98),
            (23, 116, 98), (24, 115, 129)];
        let mut controllers = Vec::new();
        for (index, x, y) in expected {
            let feature = campaign.simulation().session.state.live.mission.authored_features()
                .iter().find(|row| row.index == index).copied().unwrap();
            assert_eq!((feature.kind, feature.subtype, feature.activation_group,
                feature.tile_x, feature.tile_y), (14, 1, 2, x, y));
            let position = feature.world_position(0);
            let row = campaign.simulation().entities().iter().find(|row|
                row.active && row.class == 14 && row.model == 1
                    && row.position.x == position.x && row.position.y == position.y)
                .unwrap_or_else(|| panic!("group2 did not construct strip row{index}"));
            assert_eq!((row.action, row.life, row.source_dword_10()),
                (6, 0, i32::from(feature.parameter_2)));
            controllers.push(row.index);
        }
        campaign.simulation_mut().step_level2_source_pass(0);
        for slot in &controllers {
            let row = &campaign.simulation().entities()[usize::from(*slot)];
            assert_eq!((row.class, row.model, row.action, row.life, row.subspell_index),
                (14, 1, 6, 3, 48), "real controller must initialize before the close command");
        }

        // Row45 shares row21's cell. Sample its interior, where source
        // sub_59F60 closes a direction-zero strip, using the same ground
        // query read by flight and collision as well as the terrain plane.
        let sample = |terrain: &SessionTerrain| {
            (118_u16..=139).flat_map(|x| (96_u16..=97).map(move |y| {
                let position = Position { x: x << 8, y: y << 8, z: 0 };
                (terrain.ground_heights()[usize::from(y) * 256 + usize::from(x)],
                    terrain.ground_height(position))
            })).collect::<Vec<_>>()
        };
        let before_close = sample(campaign.simulation().canonical_terrain());
        let journal_start = campaign.simulation().effect_journal().records().len();
        campaign.simulation_mut().activate_authored_group_prerequisite_for_test(3)
            .expect("actual group3 constructs its unfiltered authored rows");
        let markers: Vec<_> = campaign.simulation().world_objects().terrain_strip_close_triggers()
            .iter().filter(|row| (45..=48).contains(&row.authored_index))
            .map(|row| (row.authored_index, row.source_entity_index, row.position))
            .collect();
        assert_eq!(markers.len(), 4, "group3 constructs all four real close markers");
        for (marker_index, controller_index) in [(45, 21), (46, 23), (47, 22), (48, 24)] {
            let marker = markers.iter().find(|marker| marker.0 == marker_index).unwrap();
            let feature = campaign.simulation().session.state.live.mission.authored_features()
                .iter().find(|row| row.index == controller_index).unwrap();
            let position = feature.world_position(0);
            assert_eq!((marker.2.x, marker.2.y), (position.x, position.y));
        }
        campaign.simulation_mut().step_level2_source_pass(1);
        for (_, slot, _) in &markers {
            let marker = campaign.simulation().world_objects().terrain_strip_close_triggers()
                .iter().find(|row| row.source_entity_index == *slot)
                .expect("marker remains through its callback epilogue");
            assert!(!marker.active && !marker.drawing_enabled);
            let receipts = campaign.simulation().cf10_production_schedule_receipts();
            assert!(receipts.iter().any(|receipt| matches!(receipt,
                ScheduleReceipt::CallbackCompleted { slot: visited, .. } if visited == slot)));
            assert!(receipts.iter().any(|receipt| matches!(receipt,
                ScheduleReceipt::EpilogueCompleted { slot: visited, .. } if visited == slot)));
        }
        campaign.simulation_mut().step_level2_source_pass(2);
        assert!(markers.iter().all(|(_, slot, _)| campaign.simulation().world_objects()
            .terrain_strip_close_triggers().iter().all(|row| row.source_entity_index != *slot)),
            "the next source pass reclaims the four hidden markers");

        for pass in 3..=64 {
            if campaign.simulation().entities()[usize::from(controllers[0])].life == 4 { break; }
            campaign.simulation_mut().step_level2_source_pass(pass);
        }
        let controller = &campaign.simulation().entities()[usize::from(controllers[0])];
        assert_eq!((controller.life, controller.subspell_index), (4, 0),
            "the real row21 controller must complete its close lifecycle");
        let after_close = sample(campaign.simulation().canonical_terrain());
        assert!(before_close.iter().zip(&after_close).any(|(before, after)|
            before.0 != after.0 && before.1 != after.1),
            "the close must change a real strip height and its flight/collision ground query");
        let journal = &campaign.simulation().effect_journal().records()[journal_start..];
        assert!(journal.iter().any(|record| matches!(record.effect,
            crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                entity_index, sound_id: 47, ..
            }) if entity_index == controllers[0])));
        assert!(journal.iter().any(|record| matches!(record.effect,
            crate::campaign::journal::CampaignEffect::Flight(FlightEvent::EndLoop {
                entity_index, sound_id: 47, ..
            }) if entity_index == controllers[0])));
    }

    #[test]
    fn source24_boss_constructor_requires_its_declared_target_stage() {
        let package = std::env::var_os("MC_LEVEL25_PACKAGE").map_or_else(
            || {
                std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES").map_or_else(
                    || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../private/generated/mc-bhq10-owner-v3-level25-20261029"),
                    |root| std::path::PathBuf::from(root).join("level25"),
                )
            },
            std::path::PathBuf::from,
        );
        let cache = std::env::var_os("MC_LEVEL25_ENVIRONMENT").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/current-level25-environment"),
            std::path::PathBuf::from,
        );
        let campaign = CampaignSession::open_with_owner_cache(
            package,
            cache,
            CampaignSelection::ordinary(25).unwrap(),
        )
        .expect("actual source24 owner package opens");
        let seed = campaign.simulation().clone();
        let feature = *seed
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .find(|feature| feature.index == 379 && feature.kind == 5 && feature.subtype == 10)
            .expect("source24 record379 is the actual boss producer");
        let target_stages = seed.session.definition.authored_creature_target_stages(379);
        assert!(!target_stages.is_empty());
        assert!(target_stages.iter().any(|&(_, kind)| kind == 1));

        // A declared scenery-position control on this whole owner package:
        // the actual boss callback must reach the shared burial consumer.
        let mut emergence = campaign.clone();
        emergence.step(PlayerCommand::default(), 0);
        emergence.simulation_mut().activate_authored_group_prerequisite_for_test(29).unwrap();
        let arena = emergence.simulation().source_arena();
        let boss_row = arena.entities.iter().find(|row| row.active && row.class == 5
            && row.model == 10 && !row.drawing_disabled()).unwrap().clone();
        assert_eq!(boss_row.record[74], 0);
        let scenery = arena.entities.iter().find(|row| row.active && row.class == 2
            && !row.drawing_disabled() && row.source_id != boss_row.source_id
            && arena.objects.live_arena_kind(row.index).is_none())
            .expect("actual imported foreign scenery for the boss footprint").clone();
        let scenery_handle = arena.handle(scenery.index).unwrap();
        emergence.simulation_mut().set_entity_position(scenery.index, boss_row.position).unwrap();
        let mut outside = emergence.clone();
        let outside_position = Position { x: boss_row.position.x.wrapping_add(40 * 256), ..boss_row.position };
        outside.simulation_mut().set_entity_position(scenery.index, outside_position).unwrap();
        emergence.step(PlayerCommand::default(), 0);
        outside.step(PlayerCommand::default(), 0);
        for case in [&emergence, &outside] {
            assert!(!case.simulation().dispatch_events().iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        assert_eq!(emergence.simulation().source_arena().handle(scenery.index), Some(scenery_handle));
        assert!(emergence.simulation().entities()[usize::from(scenery.index)].drawing_disabled(),
            "the actual phase0 callback buries foreign scenery inside its footprint");
        assert!(!outside.simulation().entities()[usize::from(scenery.index)].drawing_disabled(),
            "equal-elapsed scenery outside the same boss footprint stays visible");
        assert_eq!(&emergence.simulation().session.state.live.core.runtime.bytes()[0x87a..0x87c],
            &60_i16.to_le_bytes(), "the source initial progress write reaches retained state");
        emergence.step(PlayerCommand::default(), 0);
        assert!(emergence.simulation().source_arena().resolve(scenery_handle).is_none(),
            "buried scenery reclaims on the following ordinary pass");

        // Corrupt only the live relation in cloned runs. A declared target
        // must fail before NewEvent allocation rather than publish a false
        // target or mark the authored feature activated.
        for relation in [RuntimeRelation::Null, RuntimeRelation::AuthoredFeature(378)] {
            let mut mismatch = seed.clone();
            let (index, _) = target_stages[0];
            mismatch.session.state.live.core.runtime.stages[index].relation = relation;
            let free_before = mismatch.session.state.live.arena.slots.free_slots.clone();
            assert!(
                mismatch
                    .allocate_authored_final_boss_feature(feature)
                    .is_err()
            );
            assert_eq!(mismatch.session.state.live.arena.slots.free_slots, free_before);
            assert!(
                !mismatch
                    .session
                    .state
                    .live
                    .activation.class5
                    .contains(&379)
            );
        }

        let mut matching = seed;
        let slot = matching
            .allocate_authored_final_boss_feature(feature)
            .expect("declared boss target binds")
            .expect("source feature bit and arena admit boss construction");
        for (index, kind) in target_stages {
            let stage = &matching.session.state.live.core.runtime.stages[index];
            assert_eq!(stage.kind, kind);
            assert_eq!(
                stage.relation,
                if kind == 6 {
                    RuntimeRelation::LiveEntityIndex(slot)
                } else {
                    RuntimeRelation::LiveEntity(slot)
                },
            );
        }
        assert!(
            matching
                .session
                .state
                .live
                .activation.class5
                .contains(&379)
        );

        // A bounded producer/consumer control uses the actual group28 data
        // and ordinary building damage mailboxes. It does not claim the
        // preceding mission waves or a public spell/playthrough result.
        let mut production = campaign;
        let owner = production.simulation().state.entity_index;
        production.simulation_mut().consume_authored_group(0, owner, 28)
            .expect("actual group28 constructs the final BUILD68 chain");
        let initial = production.simulation().ordinary().houses().iter()
            .find(|house| house.active && house.building_index == 68)
            .expect("actual authored373 constructed BUILD68").entity_index;
        assert_eq!(production.simulation().session.state.live.core.runtime
            .registered_protection_slot(), Some(initial));
        assert_eq!(&production.simulation().session.state.live.core.runtime.bytes()[190..192],
            &initial.to_le_bytes());
        for selector in [68, 69, 72, 73] {
            let slot = production.simulation().ordinary().houses().iter()
                .find(|house| house.active && house.building_index == selector)
                .unwrap_or_else(|| panic!("real BUILD successor{selector} is absent"))
                .entity_index;
            for _ in 0..=crate::house::AUTHORED_HOUSE_CONSTRUCTION_VISITS + 2 {
                if production.simulation().ordinary().houses().iter().any(|house|
                    house.entity_index == slot && house.active
                        && house.action == crate::house::HOUSE_LIVE_ACTION) {
                    break;
                }
                production.step(PlayerCommand::default(), 0);
                let errors = production.simulation().dispatch_events().iter()
                    .filter(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
                    .collect::<Vec<_>>();
                assert!(errors.is_empty(), "BUILD{selector} construction errors: {errors:?}");
            }
            let house = production.simulation().ordinary().houses().iter()
                .find(|house| house.entity_index == slot).copied().unwrap();
            assert_eq!(house.action, crate::house::HOUSE_LIVE_ACTION,
                "BUILD{selector} must finish its ordinary construction");
            let attempts = u32::try_from(house.life.max(0)).unwrap() / u32::from(u16::MAX) + 3;
            for _ in 0..attempts {
                if !production.simulation().ordinary().houses().iter().any(|house|
                    house.entity_index == slot && house.active) {
                    break;
                }
                let live = &mut production.simulation_mut().session.state.live;
                if live.ordinary.houses().iter().any(|house| house.entity_index == slot
                    && house.active && house.action == crate::house::HOUSE_LIVE_ACTION) {
                    assert!(live.ordinary.houses.submit_source_damage(slot, u16::MAX, owner));
                }
                production.step(PlayerCommand::default(), 0);
                let errors = production.simulation().dispatch_events().iter()
                    .filter(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
                    .collect::<Vec<_>>();
                assert!(errors.is_empty(), "BUILD{selector} removal errors: {errors:?}");
            }
            assert!(!production.simulation().ordinary().houses().iter()
                .any(|house| house.entity_index == slot && house.active),
                "BUILD{selector} must remove through its scheduled damage consumer");
        }
        let live = &production.simulation().session.state.live;
        assert!(live.activation.class5.contains(&379),
            "real BUILD73 demolition must publish group29 record379");
        let boss = live.arena.entities.iter().find(|row|
            row.active && row.class == 5 && row.model == 10 && !row.drawing_disabled())
            .expect("group29 produced its actual live boss").index;
        let phase = live.arena.entities[usize::from(boss)].phase;
        let boss_handle = live.arena.handle(boss).unwrap();
        production.simulation().start_creature17_trace();
        production.step(PlayerCommand::default(), 0);
        let ordinary_audio = production.simulation().take_creature17_trace().boss_sound_calls;
        let errors = production.simulation().dispatch_events().iter()
            .filter(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
            .collect::<Vec<_>>();
        assert!(errors.is_empty(), "ordinary boss scheduler errors: {errors:?}");
        let live = &production.simulation().session.state.live;
        assert_eq!(live.arena.entities[usize::from(boss)].phase, phase.wrapping_add(1));
        assert_eq!(live.core.runtime.final_boss_active_counter(), Some(1));
        let approach = ordinary_audio.iter().find(|call| call.caller == Some(boss_handle)
            && call.site == creatures::creature_10::mc2::SoundSite::Approach)
            .expect("real group29 boss reaches source-time approach10 and its prepared consumer");
        assert_prepared_boss_sound(production.simulation(), approach, boss_handle, boss, 10,
            creatures::creature_10::mc2::SoundSite::Approach, false);

        // Configured source-call exceptions on that same genuinely produced
        // boss. These isolate addressed-ID/null/silence policy, not ordinary
        // attack selection or a claimed boss victory. RNG is never seeded.
        for (mode, sample) in [(1_u8, 15_u16), (2, 23), (8, 15), (9, 15)] {
            let mut projectile_control = production.clone();
            {
                let live = &mut projectile_control.simulation_mut().session.state.live;
                let local_index = live.shared_spells.local_player().slot;
                live.core.state.music_countdown = 0;
                live.shared_spells.local_player.source_music_countdown = Some(0);
                live.shared_spells.players[usize::from(local_index)].source_music_countdown = Some(0);
                for player in live.core.players.iter_mut().filter(|player| player.slot == local_index) {
                    player.source_music_countdown = Some(0);
                }
                let row = &mut live.arena.entities[usize::from(boss)];
                row.set_source_byte_46(9);
                row.record[71] = mode;
                row.record[40..42].copy_from_slice(&1_u16.to_le_bytes());
                row.set_source_dword_10(1);
            }
            projectile_control.simulation().start_creature17_trace();
            projectile_control.step(PlayerCommand::default(), 0);
            assert!(!projectile_control.simulation().dispatch_events().iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "actual projectile feedback mode{mode}: {:?}", projectile_control.simulation().dispatch_events());
            let trace = projectile_control.simulation().take_creature17_trace();
            let call = trace.boss_sound_calls.iter().find(|call|
                call.caller == Some(boss_handle) && call.sample == sample
                    && call.site == creatures::creature_10::mc2::SoundSite::Attack)
                .expect("successful actual boss projectile reaches its source-time sound");
            assert_eq!(call.player_music, (100, Some(100), Some(100)),
                "source5EF70 commits current local/shared/core A4 before the projectile's success sound");
        }
        for (mode, sample) in [(4_u8, 42_u16), (6, 44)] {
            for emitter in [owner, 0, boss] {
                let mut audio_control = production.clone();
                {
                    let row = &mut audio_control.simulation_mut().session.state.live.arena
                        .entities[usize::from(boss)];
                    row.set_source_byte_46(9);
                    row.record[71] = mode;
                    row.record[40..42].copy_from_slice(&1_u16.to_le_bytes());
                    row.set_source_dword_10(1);
                    row.source_id = emitter;
                    row.record[30..32].copy_from_slice(&emitter.to_le_bytes());
                    // Null bypasses even a silent caller; nonnull boss tests
                    // the addressed emitter's real mute branch.
                    row.set_control_flags(row.control_flags | 0x80);
                }
                audio_control.simulation().start_creature17_trace();
                audio_control.step(PlayerCommand::default(), 0);
                assert!(!audio_control.simulation().dispatch_events().iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "configured source audio must retain ordinary dispatch: {:?}",
                    audio_control.simulation().dispatch_events());
                let trace = audio_control.simulation().take_creature17_trace();
                let call = trace.boss_sound_calls.iter().find(|call|
                    call.caller == Some(boss_handle) && call.sample == sample
                        && call.site == creatures::creature_10::mc2::SoundSite::Attack)
                    .expect("actual successful configured constructor reaches its source sound");
                assert_prepared_boss_sound(audio_control.simulation(), call, boss_handle,
                    emitter, sample, creatures::creature_10::mc2::SoundSite::Attack, emitter != boss);
                if emitter == owner {
                    let source = call.source.expect("source-ID address resolves the real local player");
                    assert_eq!(source.0.source_slot, owner);
                    assert_ne!(source.0.source_slot, boss);
                }
            }
        }

        // Configured late-death callback, with a raised source pose solely to
        // discriminate sound-before22270 grounding. Preserve the real boss
        // generation; do not describe this branch entry as earned combat.
        for (counter, muted) in [(0_u8, false), (1, false), (0, true)] {
            let mut death = production.clone();
            let mut position = death.simulation().entities()[usize::from(boss)].position;
            let ground = death.simulation().session.state.live.terrain.ground_height(position);
            position.z = ground.checked_add(768).unwrap();
            {
                let row = &mut death.simulation_mut().session.state.live.arena.entities[usize::from(boss)];
                row.set_source_byte_46(14);
                row.set_source_dword_10(2);
                row.set_life(8);
                row.set_phase(counter);
                row.source_id = owner;
                row.record[30..32].copy_from_slice(&owner.to_le_bytes());
                row.set_control_flags((row.control_flags & !0x80) | if muted { 0x80 } else { 0 });
            }
            death.simulation_mut().set_entity_position(boss, position).unwrap();
            death.simulation().start_creature17_trace();
            death.step(PlayerCommand::default(), 0);
            assert!(!death.simulation().dispatch_events().iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "configured death sound/tail must retain source dispatch: {:?}", death.simulation().dispatch_events());
            let trace = death.simulation().take_creature17_trace();
            let rumble = trace.boss_sound_calls.iter().find(|call| call.caller == Some(boss_handle)
                && call.site == creatures::creature_10::mc2::SoundSite::DeathRumble)
                .expect("phase14 reaches its physical boss-slot sound10");
            assert_prepared_boss_sound(death.simulation(), rumble, boss_handle, boss, 10,
                creatures::creature_10::mc2::SoundSite::DeathRumble, false);
            assert_eq!(rumble.source.unwrap().1, position);
            let periodic = trace.boss_sound_calls.iter().find(|call| call.caller == Some(boss_handle)
                && call.site == creatures::creature_10::mc2::SoundSite::DeathPeriodic);
            assert_eq!(periodic.is_some(), counter & 3 == 0, "source63 cadence reads the entry byte3E");
            if let Some(periodic) = periodic {
                assert_prepared_boss_sound(death.simulation(), periodic, boss_handle, boss, 63,
                    creatures::creature_10::mc2::SoundSite::DeathPeriodic, false);
                assert_eq!(periodic.source.unwrap().1, position,
                    "sound63 freezes the current source before the grounding tail");
                assert!(rumble.journal_sequence < periodic.journal_sequence);
            }
            assert_eq!(death.simulation().entities()[usize::from(boss)].position,
                Position { z: ground, ..position }, "source22270 grounds only after both sound calls");
        }

        // Keep the actual BUILD/group29 producer and source scheduler. Seed
        // its phase-eight source selection in cloned bounded controls so each
        // real boss callback constructs one of its enabled child families.
        // This is not a claim about the preceding mission waves or ending.
        for (model, rng) in [(19_u8, 4_u16), (0, 1), (21, 40), (25, 0)] {
            let mut branch = production.clone();
            let parent_handle = branch.simulation().session.state.live.arena.handle(boss).unwrap();
            {
                let row = &mut branch.simulation_mut().session.state.live.arena.entities[usize::from(boss)];
                row.set_source_byte_46(8);
                row.set_subspell_index(0);
                row.set_entity_rng(rng);
            }
            branch.simulation().start_creature17_trace();
            branch.step(PlayerCommand::default(), 0);
            let attack_audio = branch.simulation().take_creature17_trace().boss_sound_calls;
            assert!(!branch.simulation().dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "boss model{model} birth: {:?}", branch.simulation().dispatch_events());
            let arena = &branch.simulation().session.state.live.arena;
            let census = arena.creature_runtime_census(&BTreeMap::new(), &BTreeMap::new());
            let child = census.entries().iter().find(|entry| entry.raw_model == Some(model)
                && entry.origin == crate::campaign::source_arena::CreatureRootOrigin::CreatureConversion { producer_slot: boss }
                && entry.role == crate::campaign::source_arena::CreatureRuntimeRole::Root)
                .unwrap_or_else(|| panic!("normal boss action did not construct model{model}"))
                .handle;
            assert_eq!(arena.creature_parent_binding(child), Some(parent_handle));
            let sample = match model { 19 => 44, 0 => 8, 21 => 42, 25 => 37, _ => unreachable!() };
            let call = attack_audio.iter().find(|call| call.caller == Some(parent_handle)
                && call.site == creatures::creature_10::mc2::SoundSite::Attack && call.sample == sample)
                .expect("successful actual child construction must reach its prepared source sound");
            assert_prepared_boss_sound(branch.simulation(), call, parent_handle,
                call.emitter, sample, creatures::creature_10::mc2::SoundSite::Attack, false);
            assert_eq!(call.emitter, branch.simulation().entities()[usize::from(boss)].source_id,
                "attack addresses current boss source ID, not the boss physical slot");
            let initial_target = match model {
                19 | 0 => arena.objects.authored_class5().iter()
                    .find(|row| row.source_entity_index == child.source_slot)
                    .expect("boss child has its actual typed source")
                    .word_0x96_150,
                _ => arena.entities[usize::from(child.source_slot)].source_word_96(),
            };
            assert_eq!(initial_target, owner,
                "the real boss launches model{model} toward the current player");
            let stage = |arena: &crate::campaign::source_arena::SourceArena| -> Option<u8> {
                if arena.resolve(child).is_none() { return None; }
                match model {
                    19 => arena.objects.authored_fireflies().iter()
                        .find(|state| state.source_entity_index == child.source_slot).map(|state| state.stage_var2),
                    0 => arena.objects.authored_dragons().iter()
                        .find(|state| state.source_entity_index == child.source_slot).map(|state| state.stage_var2),
                    _ => Some(arena.entities[usize::from(child.source_slot)].record[77]),
                }
            };
            assert_eq!(stage(arena), Some(17), "boss model{model} starts in launch mode");
            let mut reached_follow = false;
            for _ in 0..48 {
                branch.step(PlayerCommand::default(), 0);
                assert!(!branch.simulation().dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                    "boss model{model} child dispatch: {:?}", branch.simulation().dispatch_events());
                if stage(&branch.simulation().session.state.live.arena) == Some(16) {
                    reached_follow = true;
                    break;
                }
            }
            assert!(reached_follow, "the produced model{model} must reach its scheduled StageVar16");
            let mut reused = branch.clone();
            {
                let live = &mut reused.simulation_mut().session.state.live;
                live.arena.objects.release_slot(boss, None);
                assert_eq!(live.arena.allocate_source_slot_with_terrain(&mut live.terrain), Some(boss));
                let mut replacement = crate::native_world::cave_features::new_event(boss, 5, live.core.state.position);
                replacement.class = 3;
                replacement.model = 0;
                replacement.record[67] = 3;
                replacement.set_life(1_000);
                live.arena.entities[usize::from(boss)] = replacement;
                assert_ne!(live.arena.handle(boss), Some(parent_handle));
                assert!(live.arena.resolve(parent_handle).is_none(),
                    "the original parent generation is invalid");
                assert_eq!(live.arena.creature_parent(child), None,
                    "live address reuse does not restore generation-bound provenance");
            }
            // Source1E580 reads the current fixed record's life/flags. The
            // stale generation remains invalid provenance, but its live new
            // occupant must keep this callback's lifetime branch alive.
            let hidden = |arena: &crate::campaign::source_arena::SourceArena| -> bool {
                match model {
                    19 | 0 => arena.objects.authored_class5().iter()
                        .find(|row| row.source_entity_index == child.source_slot).is_some_and(|row| !row.drawing_enabled),
                    _ => arena.entities[usize::from(child.source_slot)].drawing_disabled(),
                }
            };
            let mut current_dead = reused.clone();
            current_dead.simulation_mut().session.state.live.arena.entities[usize::from(boss)]
                .set_life(-1);
            reused.step(PlayerCommand::default(), 0);
            let arena = &reused.simulation().session.state.live.arena;
            assert!(!reused.simulation().dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "boss model{model} live reused-parent callback: {:?}", reused.simulation().dispatch_events());
            assert!(arena.resolve(parent_handle).is_none());
            assert_eq!(arena.creature_parent(child), None,
                "the current occupant does not become generation-bound provenance");
            assert!(arena.resolve(child).is_some());
            assert!(!hidden(arena), "boss model{model} accepts the source-current live replacement");
            assert_eq!(stage(arena), Some(16));

            // Isolate the actual current-parent death from that live-reuse
            // visit so an intervening attack action cannot postpone1E580.
            current_dead.step(PlayerCommand::default(), 0);
            let arena = &current_dead.simulation().session.state.live.arena;
            assert!(!current_dead.simulation().dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "boss model{model} current-parent death callback: {:?}", current_dead.simulation().dispatch_events());
            assert_eq!(arena.creature_parent(child), None);
            assert!(arena.resolve(child).is_some(), "hidden child is retained for the source tail");
            assert!(hidden(arena), "boss model{model} hides when the current parent record is dead");
            current_dead.step(PlayerCommand::default(), 0);
            assert!(!current_dead.simulation().dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "boss model{model} following reclaim: {:?}", current_dead.simulation().dispatch_events());
            assert!(current_dead.simulation().session.state.live.arena.resolve(child).is_none(),
                "the following boundary reclaims boss model{model}");
        }
    }

    #[test]
    fn castle_construction_awards_experience_only_after_successful_child_allocation() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night");
        let footprint = campaign_castle_stage_footprints()
            .unwrap()
            .into_iter()
            .find(|(stage, _)| *stage == 1)
            .unwrap()
            .1;
        for allocation_fails in [false, true] {
            let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1).unwrap();
            let session = campaign.simulation_mut();
            let player = session.state.entity_index;
            let position = session.state.position;
            let castle = session
                .fixture_world_objects_mut()
                .build_castle_with_footprint(position, player, &footprint)
                .unwrap();
            assert_eq!(session.world_objects().castle().unwrap().level, 0);
            let before = session.shared_spells().spell_experience()[2];
            let journal_start = session.effect_journal().records().len();
            if allocation_fails {
                session.fixture_world_objects_mut().exhaust_new_event_capacity_for_test();
            }
            session.step_level2_source_pass(0);
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                session.dispatch_events()
            );
            let built = session.world_objects().castle().unwrap();
            assert_eq!(built.source_entity_index, castle);
            assert_eq!(built.level, u8::from(!allocation_fails));
            // A higher-slot child runs later in this same pass and can
            // complete/retire before observation. The constructor receipt
            // is emitted only after its model42 allocation succeeds.
            assert_eq!(
                session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::Economy { event: EconomyEvent::CastleConstructionSound {
                    source_entity_index, sound_id: 10,
                }, .. } if *source_entity_index == castle)),
                !allocation_fails
            );
            let construction_audio = session.effect_journal().records()[journal_start..].iter()
                .filter(|record| matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index, sound_id: 10, ..
                    }) if entity_index == castle))
                .collect::<Vec<_>>();
            assert_eq!(construction_audio.len(), usize::from(!allocation_fails),
                "only successful model42 allocation reaches playable Castle construction audio");
            if let Some(record) = construction_audio.first() {
                let prepared = record.audio.expect("typed Castle sound must reach the prepared audio consumer");
                assert_eq!(prepared.play_type, 1);
                assert_eq!(prepared.command.rate_delta_percent, 0);
            }
            let expected = before + i32::from(!allocation_fails);
            assert_eq!(session.shared_spells().spell_experience()[2], expected);
            let canonical = session
                .players()
                .iter()
                .find(|row| row.entity_index == player)
                .unwrap();
            assert_eq!(canonical.runtime_spell_experience[2], expected);
            assert_eq!(
                session
                    .session
                    .state
                    .live
                    .core
                    .context
                    .spell_fire
                    .as_ref()
                    .unwrap()
                    .spell_experience[2],
                expected
            );
            session.append_new_economy_events(0, castle);
            assert_eq!(session.effect_journal().records()[journal_start..].iter()
                .filter(|record| matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index, sound_id: 10, ..
                    }) if entity_index == castle)).count(), usize::from(!allocation_fails),
                "re-publishing the same source receipt must not play construction audio twice");
            assert_eq!(
                session.shared_spells().spell_experience()[2],
                expected,
                "re-publishing the same source receipt must not award twice"
            );
        }
    }

    #[test]
    fn owner_effect_impact_runs_damage_animation_hide_and_next_pass_reclaim() {
        let mut session = level_two_nyphur_possession_session();
        let particles = session.session.definition.presentation.particles.clone();
        let (slot, target, before, phase) = {
            let live = &mut session.session.state.live;
            let target = live
                .goats
                .goats()
                .iter()
                .find(|s| s.active)
                .expect("owner-package Goat");
            let target_slot = target.entity_index;
            let position = target.position;
            let before = target.life;
            let slot = crate::world::effects::allocate(
                &mut live.arena,
                &mut live.terrain,
                sim_definition::adapter::mc2_effect_definition(
                    crate::level_definition::EffectKind::Impact,
                ),
                position,
                &particles,
            )
            .unwrap()
            .expect("ordinary impact constructor");
            (
                slot,
                target_slot,
                before,
                live.arena.entities[usize::from(slot)].phase,
            )
        };
        session.step_level2_source_pass(0);
        let row = &session.entities()[usize::from(slot)];
        assert_eq!(row.phase, phase.wrapping_add(1));
        assert_eq!(
            row.record[96], 1,
            "actual callback advances the retained particle frame"
        );
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|s| s.entity_index == slot && s.selected_tmap == s.base_tmap.wrapping_add(1))
        );
        let goat = session
            .session
            .state
            .live
            .goats
            .goats()
            .iter()
            .find(|s| s.entity_index == target)
            .unwrap();
        assert!(
            goat.pending_damage > 0 || goat.life < before,
            "actual overlap writes the existing Goat damage carrier"
        );
        let mut hidden = false;
        for pass in 1..12 {
            session.step_level2_source_pass(pass);
            let row = &session.entities()[usize::from(slot)];
            if row.active && row.drawing_disabled() {
                hidden = true;
                assert!(
                    !session
                        .campaign_entity_presentations(0)
                        .unwrap()
                        .iter()
                        .any(|s| s.entity_index == slot)
                );
                session.step_level2_source_pass(pass.wrapping_add(1));
                assert!(
                    !session.entities()[usize::from(slot)].active,
                    "following prologue reclaims hidden occupant"
                );
                break;
            }
        }
        assert!(hidden, "ordinary lifetime reaches its hide callback");
    }

    #[test]
    fn owner_fire_spheres_root_moves_all_sectors_without_child_callbacks() {
        let mut session = level_two_nyphur_possession_session();
        let particles = session.session.definition.presentation.particles.clone();
        let (slot, phases) = {
            let live = &mut session.session.state.live;
            let position = live.core.state.position;
            let slot = crate::world::effects::allocate(
                &mut live.arena,
                &mut live.terrain,
                sim_definition::adapter::mc2_effect_definition(
                    crate::level_definition::EffectKind::FireSpheres,
                ),
                position,
                &particles,
            )
            .unwrap()
            .expect("ordinary root plus25 sectors");
            let phases = live
                .arena
                .model76_children()
                .iter()
                .filter(|s| s.parent_entity_index == slot)
                .map(|s| (s.source_entity_index, s.phase, s.position))
                .collect::<Vec<_>>();
            (slot, phases)
        };
        assert_eq!(phases.len(), 25);
        session.step_level2_source_pass(0);
        let children = session
            .world_objects()
            .model76_children()
            .iter()
            .filter(|s| s.parent_entity_index == slot)
            .collect::<Vec<_>>();
        assert!(
            children.iter().all(|s| phases
                .iter()
                .any(|(id, phase, _)| *id == s.source_entity_index && *phase == s.phase)),
            "disabled84 has no common phase increment"
        );
        assert!(
            children.iter().any(|s| phases
                .iter()
                .any(|(id, _, position)| *id == s.source_entity_index && *position != s.position)),
            "root actually moves linked sectors"
        );
        assert_eq!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .filter(|s| phases.iter().any(|(id, ..)| *id == s.entity_index))
                .count(),
            25
        );
        assert_eq!(
            session
                .world_objects()
                .authored_model76()
                .iter()
                .find(|s| s.source_entity_index == slot)
                .unwrap()
                .life,
            79
        );
    }

    #[test]
    fn authored_group_rebuild_drains_hidden_house_authority_before_reuse() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-1pb-16-level2-full-build-v2");
        let campaign = CampaignSession::open(package, CampaignSelection::LEVEL2).unwrap();
        let mut session = campaign.simulation().clone();
        let house = *session
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.entity_index == 10)
            .unwrap();
        let attacker = session.state.entity_index;
        session
            .fixture_ordinary_mut()
            .inject_house_damage(house.entity_index, house.life + 1, attacker as i16)
            .unwrap();
        session.step_level2_source_pass(0);
        session.step_level2_source_pass(1);
        assert!(session.ordinary().houses().iter().any(|row| {
            row.entity_index == house.entity_index && !row.active && row.source_retained()
        }));

        // Even an empty GenerateEvents group runs 49F90. It must drain the
        // owning family before exposing the same source address to NewEvent.
        session
            .publish_authored_group(0, attacker, 32767, true)
            .unwrap();
        assert!(
            session
                .ordinary()
                .houses()
                .iter()
                .all(|row| { row.entity_index != house.entity_index })
        );
        let arena = &session.session.state.live.arena;
        let raw = &arena.entities[usize::from(house.entity_index)];
        assert!(!raw.active && raw.class == 0);
        assert!(arena.slots.free_slots.contains(&house.entity_index));
        let tile = u16::from(house.position.x >> 8) | ((house.position.y >> 8) << 8);
        assert_eq!(
            session.canonical_terrain().planes().entity_indices[usize::from(tile)],
            arena.map_chains.tile_head(tile) as i16,
            "group rebuild publishes the retired House cell head"
        );
    }

    #[test]
    fn qualified_house_lazy_rollback_matches_eager_outputs_and_hashes() {
        fn eager_reference(
            compatibility: &mut Mc2Simulation,
            source_slot: u16,
        ) -> std::result::Result<Vec<HouseStepEvent>, String> {
            let live = &mut compatibility.session.state.live;
            let ordinary_before = live.ordinary.clone();
            let economy_before = live.arena.clone();
            let goats_before = live.goats.clone();
            let terrain_before = live.terrain.clone();
            let events = live
                .ordinary
                .step_house_action_52(source_slot, &live.terrain);
            match live.ordinary.apply_house_terrain_events(
                &mut live.arena,
                &mut live.goats,
                &events,
                &mut live.terrain,
                false,
            ) {
                Ok(()) => {
                    live.ordinary
                        .publish_house_source(&mut live.arena, source_slot);
                    Ok(events)
                }
                Err(error) => {
                    live.ordinary = ordinary_before;
                    live.arena = economy_before;
                    live.goats = goats_before;
                    live.terrain = terrain_before;
                    Err(format!("Level 2 House sink failed: {error}"))
                }
            }
        }
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level2-day-owner-cache/components/gameplay");
        let baseline = CampaignSession::open_with_owner_cache(
            &package,
            &gameplay_cache,
            CampaignSelection::LEVEL2,
        )
        .expect("qualified House rollback campaign opens with owner BUILD footprints");
        // The eager reference covers direct demolition. A House with a
        // destruction successor goes through authored construction instead.
        let house = baseline
            .simulation()
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.active && house.parameter.destruction_successor == 0)
            .expect("qualified House with a direct-demolition BUILD");
        let source_slot = house.entity_index;
        assert!(
            baseline
                .simulation()
                .ordinary()
                .house_build_footprints
                .contains_key(&house.building_index),
            "the real owner BUILD footprint used by both construction cases is bound"
        );
        for case in [
            "idle",
            "damaged",
            "construction",
            "missing-footprint",
            "removal",
            "missing-removal-footprint",
        ] {
            let mut actual = baseline.clone();
            {
                let live = &mut actual.simulation_mut().session.state.live;
                let house = live.ordinary.houses.house_mut(source_slot).unwrap();
                house.phase = 1;
                house.pending_damage = 0;
                house.pending_attacker = 0;
                house.pending_possession_payload = 0;
                house.pending_possession_owner = 0;
                match case {
                    "idle" => {}
                    "damaged" => {
                        house.pending_damage = 250;
                        house.pending_attacker = 111;
                    }
                    "construction" | "missing-footprint" => {
                        house.action = crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION;
                        house.life = 2;
                    }
                    "removal" | "missing-removal-footprint" => {
                        house.action = crate::house::HOUSE_REMOVE_ACTION;
                    }
                    _ => unreachable!(),
                }
                if matches!(case, "missing-footprint" | "missing-removal-footprint") {
                    let building_index = house.building_index;
                    assert!(
                        live.ordinary
                            .house_build_footprints
                            .remove(&building_index)
                            .is_some()
                    );
                }
            }
            let before = actual.clone();
            let mut reference = actual.clone();
            let expected = eager_reference(reference.simulation_mut(), source_slot);
            let observed = actual
                .simulation_mut()
                .step_house_sink_with_rollback(source_slot);
            assert_eq!(observed, expected, "ordered House events/error: {case}");
            assert_eq!(
                actual.simulation(),
                reference.simulation(),
                "all rollback and source carriers: {case}"
            );
            assert_eq!(
                actual.state_hash(),
                reference.state_hash(),
                "canonical hash: {case}"
            );
            if matches!(case, "missing-footprint" | "missing-removal-footprint") {
                assert!(observed.unwrap_err().contains("BUILD footprint"));
                assert_eq!(
                    actual.simulation(),
                    before.simulation(),
                    "failure restores every pre-callback domain"
                );
            } else {
                let events = observed.unwrap();
                match case {
                    "idle" => assert!(events.is_empty()),
                    "damaged" => assert!(
                        events
                            .iter()
                            .any(|event| matches!(event, HouseStepEvent::Damaged { .. }))
                    ),
                    "construction" => assert!(
                        events
                            .iter()
                            .any(|event| matches!(event, HouseStepEvent::ConstructionPass { .. }))
                    ),
                    "removal" => assert!(
                        events
                            .iter()
                            .any(|event| matches!(event, HouseStepEvent::RemoveFootprint { .. }))
                    ),
                    _ => unreachable!(),
                }
                let live = &actual.simulation().session.state.live;
                let house = live
                    .ordinary
                    .houses()
                    .iter()
                    .find(|house| house.entity_index == source_slot)
                    .unwrap();
                assert_eq!(house.phase, 2);
                let raw = &live.arena.entities[usize::from(source_slot)];
                assert_eq!(
                    (raw.life, raw.action, raw.phase, raw.position),
                    (house.life, house.action, house.phase, house.position),
                    "generic consumers see the completed House callback, including idle: {case}"
                );
            }
        }
    }

    #[test]
    fn house_demolition_uses_source_birth_order_and_predicted_altitude() {
        use crate::spells::castle::source::CastleBuildFootprint;
        let package = super::super::tests::level_two_fixture_path();
        let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level2-day-owner-cache/components/gameplay");
        let mut baseline = NativeWorld::inspect_level2_with_owner_cache(package, cache)
            .unwrap().level2_reset_session().unwrap();
        let house = *baseline.ordinary().houses().iter().find(|house|
            house.active && house.parameter.produces_villagers()
                && house.parameter.destruction_successor == 0
        ).expect("original resident-producing House");
        let x = ((house.position.x.wrapping_add(128) >> 8) as u8).wrapping_sub(1);
        let y = (house.position.y.wrapping_add(128) >> 8) as u8;
        let tile_index = |x, y| usize::from(u16::from(x) | (u16::from(y) << 8));
        let tile = tile_index(x, y);
        let birth_position = Position { x: u16::from(x) << 8, y: u16::from(y) << 8, z: 0 };
        let footprint = CastleBuildFootprint::from_owner_cells(
            house.building_index, 2, 1, &[0xff, 80, 0xff, 80],
        ).unwrap();
        {
            let live = &mut baseline.session.state.live;
            live.ordinary.house_build_footprints.insert(house.building_index, footprint.clone());
            let row = live.ordinary.houses.house_mut(house.entity_index).unwrap();
            row.action = crate::house::HOUSE_REMOVE_ACTION;
            row.occupants = 2;
            for (cell_x, cell_y, height) in [
                (x, y, 80), (x.wrapping_add(1), y, 80), (x.wrapping_add(2), y, 28),
                (x, y.wrapping_add(1), 28), (x.wrapping_add(2), y.wrapping_add(1), 28),
            ] {
                live.terrain.planes.ground_heights[tile_index(cell_x, cell_y)] = height;
            }
        }
        let mut terrain_probe = baseline.canonical_terrain().clone();
        let mut births = Vec::new();
        terrain_probe.apply_house_removal_with_births(
            house.position, house.rng, 2, true, &footprint, |terrain, resident| {
                births.push((resident.model, terrain.ground_height(birth_position),
                    terrain.ground_height(resident.position)));
            },
        ).unwrap();
        assert_eq!(births, [(4, 80 * 32, 80 * 32), (12, 0, 80 * 32)]);
        let mut historical = baseline.clone();
        historical.set_replay_legacy_house_demolition_source_order(true);
        // AddArchers copies the four-corner predicted Z rather than the
        // height of the birth cell before or after lowering.
        for (simulation, expected_z) in [(&mut baseline, 41 * 32), (&mut historical, 0)] {
            simulation.step_house_sink_with_rollback(house.entity_index).unwrap();
            let census = simulation.creature_runtime_census();
            let resident = census.roots_of_kind(crate::level_definition::CreatureKind::Archer)
                .find(|resident| resident.origin == crate::campaign::source_arena::CreatureRootOrigin::HouseSpawn {
                    house_slot: house.entity_index,
                }).expect("the House callback publishes its Archer");
            let source = simulation.world_objects().authored_class5().iter()
                .find(|source| source.source_entity_index == resident.handle.source_slot).unwrap();
            assert_eq!(source.position, Position { z: expected_z, ..birth_position });
            assert_eq!(simulation.canonical_terrain().ground_height(birth_position), 0);
            assert_eq!(
                simulation.canonical_terrain().planes().entity_indices[tile],
                resident.handle.source_slot as i16,
            );
        }
        assert_eq!(baseline.canonical_terrain(), historical.canonical_terrain());
    }

    #[test]
    fn qualified_public_recovery_uses_current_castle_or_source_spawn() {
        fn assert_no_dispatch_error(campaign: &CampaignSession) {
            assert!(
                campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                campaign.simulation().dispatch_events()
            );
        }
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        for (dead, with_castle) in [(true, true), (true, false), (false, true)] {
            let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2).unwrap();
            // Retain an already advanced world, rather than a reset-state-only fixture.
            let _ = campaign.step(PlayerCommand::default(), 0);
            assert_no_dispatch_error(&campaign);
            let actor_slot = campaign.simulation().state.entity_index;
            let held_before = campaign
                .simulation()
                .shared_spells()
                .local_player()
                .enabled_spell_holders;
            let castle_position = if with_castle {
                let live = &mut campaign.simulation_mut().session.state.live;
                let terrain = live.terrain.clone();
                live.arena
                    .build_castle(live.core.state.position, actor_slot, &terrain)
                    .expect("ordinary qualified Castle constructor");
                let castle = live.arena.castle.first_mut().unwrap();
                // Same source shift-AABB setup as the adjacent protection regression.
                castle.shift_yaw = -8_192;
                castle.shift_pitch = 1_664;
                castle.shift_roll = 1_664;
                castle.shift_fov = 0x4000;
                Some(castle.position)
            } else {
                None
            };
            let away = {
                let session = campaign.simulation();
                let actor = &session.entities()[usize::from(actor_slot)];
                let parameter = actor.parameter_relation.unwrap();
                let row = &session.session.definition.presentation.entity_parameters
                    [usize::from(parameter)];
                let offset = i16::from_le_bytes([row[12], row[13]]);
                let mut position = actor.position;
                position.x = position.x.wrapping_add(0x4000);
                position.z = session.terrain.ground_height(position).wrapping_add(offset);
                position
            };
            let attacker = campaign
                .simulation()
                .session
                .state
                .live
                .core
                .players
                .iter()
                .find(|player| player.is_ai)
                .unwrap()
                .entity_index;
            {
                let session = campaign.simulation_mut();
                session
                    .set_entity_position(actor_slot, away)
                    .unwrap();
                if dead {
                    // A real nonlethal source contact sets the music latch
                    // before the separately controlled lethal contact.
                    session.queue_player_contact_damage(250, attacker);
                    assert_eq!(session.consume_player_damage(), Some((250, attacker, false)));
                    assert_eq!(session.session.state.live.core.state.music_countdown, 100);
                    let actor = &session.entities()[usize::from(actor_slot)];
                    assert_eq!((actor.source_upkeep_payload(), actor.source_upkeep_word_62()), (250, 0),
                        "the nonlethal source epilogue retains payload but clears its owner");
                }
                let damage = if dead { session.player_life + 1 } else { 750 };
                // The next source contact adds to the retained ownerless payload.
                // Supply only the remainder so the total remains exactly lethal.
                let contact = if dead { damage - 250 } else { damage };
                session.queue_player_contact_damage(contact, attacker);
                assert_eq!(
                    session.consume_player_damage(),
                    Some((damage, attacker, dead))
                );
                if dead {
                    // Real grounded death tail releases the old holders. No direct
                    // life/action/inventory assignments manufacture the precondition.
                    let lists = area_damage::capture_effect_lists(&mut session.session.state.live.arena, None);
                    session
                        .step_player_dying_action(0, actor_slot, away, lists.mana_chain())
                        .unwrap();
                    assert!(session.player_life < 0);
                    for (family, old_slot) in held_before.iter().enumerate() {
                        if *old_slot != 0 {
                            assert_eq!(
                                session.shared_spells().local_player().enabled_spell_holders
                                    [family],
                                1
                            );
                            let old = &session.entities()[usize::from(*old_slot)];
                            assert!(old.active);
                            assert_eq!(
                                (old.class, old.model, old.action),
                                (15, family as u8, family as u8 * 3 + 1)
                            );
                            assert_eq!(old.control_flags & 1, 0);
                        }
                    }
                }
            }
            let before = campaign.clone();
            let before_live = &before.simulation().session.state.live;
            assert!(before_live.core.state.music_countdown > 0);
            let music_start = before.simulation().effect_journal().cursor(0);
            let before_actor = &before_live.arena.entities[usize::from(actor_slot)];
            let before_player = before_live.shared_spells.local_player().clone();
            let castle_slot = before_live.arena.player_castle_entity_index();
            let recovery_position = castle_position.unwrap_or_else(|| {
                let source_row = before_live.source_player_result.source_player_slot();
                let mut position = before_live.mission.authored_features().iter()
                    .filter(|feature| feature.index > 0 && feature.index < 1200
                        && feature.activation_group == 0 && feature.kind == 3
                        && feature.subtype == 4 + source_row as i16)
                    .max_by_key(|feature| feature.index)
                    .map_or(Position::default(), |feature| feature.world_position(0));
                let recorded = before_live.player_spawn_positions.get(source_row).unwrap();
                assert_eq!((recorded.x, recorded.y), (position.x, position.y),
                    "real group-zero constructor seeded the current player-row spawn");
                position.z = before_live.terrain.ground_height(position).wrapping_add(256);
                position
            });
            let expected_protection = {
                let mut probe = before_actor.clone();
                probe.set_position(recovery_position);
                if before_live.arena.player_castle_shift_aabb_overlap(&probe) {
                    1
                } else {
                    99
                }
            };
            let mut neutral = before.clone();
            let _ = neutral.step(PlayerCommand::default(), 0);
            assert_no_dispatch_error(&neutral);
            let _ = campaign.step(
                PlayerCommand {
                    opcode: 0x0f,
                    ..Default::default()
                },
                0,
            );
            assert_no_dispatch_error(&campaign);
            let live = &campaign.simulation().session.state.live;
            assert_eq!(live.core.state.music_countdown, 0,
                "sub_5C950 clears combat music on both Castle and no-Castle recovery");
            let first_music = campaign.simulation().effect_journal().page(0, music_start, usize::MAX)
                .unwrap().records.iter().find_map(|record| match record.effect {
                    crate::campaign::journal::CampaignEffect::Flight(
                        crate::FlightEvent::UpdateMusic { mode, .. }) => Some(mode),
                    _ => None,
                });
            assert_eq!(first_music, Some(1));
            let reference = &neutral.simulation().session.state.live;
            let actor = &live.arena.entities[usize::from(actor_slot)];
            let player = live.shared_spells.local_player();
            assert_eq!(campaign.generation(), before.generation());
            assert_eq!(
                live.core.runtime.global_turn,
                reference.core.runtime.global_turn
            );
            // This raw campaign step retains the imported source wall clock.
            // Its advancing authorities are the outer-frame index and the
            // local player's source-pass tick (including action-3 orbit).
            assert_eq!(
                live.core.runtime.global_turn,
                before_live.core.runtime.global_turn
            );
            assert_eq!(
                live.source_frame_timing_index,
                before_live.source_frame_timing_index.wrapping_add(1)
            );
            assert_eq!(
                reference.source_frame_timing_index,
                before_live.source_frame_timing_index.wrapping_add(1)
            );
            assert_eq!(
                live.source_setting_30.value(),
                before_live.source_setting_30.value().wrapping_add(1)
            );
            assert_eq!(
                reference.source_setting_30.value(),
                before_live.source_setting_30.value().wrapping_add(1)
            );
            assert_eq!(
                campaign.tick(),
                before.tick().wrapping_add(1),
                "one speed-0 player pass preserves prior progress and advances once"
            );
            assert_eq!(
                neutral.tick(),
                before.tick().wrapping_add(1),
                "dead/no-Castle action 3 also advances its camera-orbit tick"
            );
            assert!(live.core.runtime.stage_index >= before_live.core.runtime.stage_index);
            let completed = usize::from(before_live.core.runtime.stage_index);
            assert_eq!(
                &live.core.runtime.objectives[..completed],
                &before_live.core.runtime.objectives[..completed]
            );
            assert!(
                before_live
                    .activation.consumed
                    .is_subset(&live.activation.consumed)
            );
            assert_eq!(actor.index, before_actor.index);
            assert_eq!(actor.source_id, before_actor.source_id);
            assert_eq!(
                live.arena.slot_generation(actor_slot),
                before_live.arena.slot_generation(actor_slot)
            );
            assert_eq!(live.arena.player_castle_entity_index(), castle_slot);
            if with_castle {
                assert_eq!(
                    live.arena.slot_generation(castle_slot),
                    before_live.arena.slot_generation(castle_slot)
                );
                assert_eq!(
                    live.arena.castle().unwrap().mana,
                    reference.arena.castle().unwrap().mana,
                    "recovery does not debit, refill or replace the Castle"
                );
            }
            {
                let position = recovery_position;
                assert_eq!(
                    (actor.max_life, actor.life, actor.action),
                    (10_000, 10_000, 0)
                );
                assert_eq!(live.player_life, 10_000);
                assert_eq!(
                    (actor.position.x, actor.position.y),
                    (position.x, position.y)
                );
                assert_eq!(live.core.state.position, actor.position);
                // First normal source visit has already applied the old regen
                // to the exact 1000-mana revival value, then projected max mana.
                assert_eq!(
                    actor.mana,
                    1_000_i32
                        .wrapping_add(before_actor.mana_regen)
                        .clamp(0, actor.max_mana)
                );
                assert_eq!(live.shared_spells.player_mana(), actor.mana);
                assert_eq!(live.player_protection_ticks, expected_protection);
                if !with_castle {
                    assert_eq!(live.source_player_result.raw_word() & 0x0c, 0x0c);
                }
                assert_eq!(
                    player.persistent_spell_experience,
                    before_player.persistent_spell_experience
                );
                assert_eq!(
                    player.runtime_spell_experience,
                    before_player.runtime_spell_experience
                );
                assert_eq!(
                    (player.left_spell_slot_raw, player.right_spell_slot_raw),
                    (
                        before_player.left_spell_slot_raw,
                        before_player.right_spell_slot_raw
                    )
                );
                assert_eq!(
                    player.acquired_spell_flags,
                    before_player.acquired_spell_flags
                );
                let fire = live.core.context.spell_fire.as_ref().unwrap();
                for (family, old_slot) in held_before.iter().enumerate() {
                    if *old_slot == 0 {
                        continue;
                    }
                    let new_slot = player.enabled_spell_holders[family];
                    assert!(new_slot > 1 && new_slot != *old_slot);
                    let holder = &live.arena.entities[usize::from(new_slot)];
                    assert!(holder.active);
                    assert_eq!(
                        (holder.class, holder.model, holder.action),
                        (15, family as u8, family as u8 * 3)
                    );
                    assert_eq!(holder.source_spell_parent_entity_index(), actor_slot);
                    assert_eq!(fire.enabled_holder_indices[family], new_slot);
                    assert!(fire.holders.iter().any(|row| row.entity_index == new_slot));
                    let old = &live.arena.entities[usize::from(*old_slot)];
                    let expected_old = &reference.arena.entities[usize::from(*old_slot)];
                    assert_eq!(
                        (
                            old.active,
                            old.class,
                            old.model,
                            old.action,
                            old.life,
                            old.position
                        ),
                        (
                            expected_old.active,
                            expected_old.class,
                            expected_old.model,
                            expected_old.action,
                            expected_old.life,
                            expected_old.position
                        )
                    );
                    assert_eq!(
                        live.arena.slot_generation(*old_slot),
                        before_live.arena.slot_generation(*old_slot),
                        "released world holder is not reclaimed to resurrect its owner"
                    );
                }
                let core_player = live
                    .core
                    .players
                    .iter()
                    .find(|row| row.entity_index == actor_slot)
                    .unwrap();
                assert_eq!(
                    core_player.enabled_spell_holders,
                    player.enabled_spell_holders
                );
                let mut fast = before.clone();
                let _ = fast.step(
                    PlayerCommand {
                        opcode: 0x0f,
                        ..Default::default()
                    },
                    1,
                );
                assert_no_dispatch_error(&fast);
                assert_eq!(
                    fast.state_hash(),
                    campaign.state_hash(),
                    "successful source revival restores speedIndex=0 before entity dispatch"
                );
                assert_eq!(fast.simulation().source_speed_index(), 0, "the actual auxiliary speed carrier resets too");
            }
        }
    }

    #[test]
    fn qualified_castle_protection_clears_each_mailbox_and_one_departure_visit() {
        fn assert_protected_projection(campaign: &CampaignSession, counter: u16) {
            let live = &campaign.simulation().session.state.live;
            let player_slot = live.core.state.entity_index;
            for entity in [
                &live.arena.entities[usize::from(player_slot)],
                &live.shared_spells.player_entity,
            ] {
                assert_eq!(
                    &entity.record[98..134],
                    &[0; 36],
                    "the source memset clears all 36 bytes, including ownerless damage"
                );
            }
            for entity in &live.shared_spells.player_entities {
                if entity.index == player_slot {
                    assert_eq!(&entity.record[98..134], &[0; 36]);
                }
            }
            assert_eq!(
                (live.player_pending_damage, live.player_pending_attacker),
                (0, 0)
            );
            assert_eq!(live.player_protection_ticks, counter);
            assert_eq!(
                live.shared_spells.player_life_regen_cooldown, 0,
                "the protected branch must skip the normal damage consumer"
            );
        }
        fn move_player(campaign: &mut CampaignSession, position: Position) {
            let live = &mut campaign.simulation_mut().session.state.live;
            let player_slot = live.core.state.entity_index;
            live.core.state.position = position;
            live.arena.entities[usize::from(player_slot)].set_position(position);
            live.shared_spells.player_entity.set_position(position);
            for entity in &mut live.shared_spells.player_entities {
                if entity.index == player_slot {
                    entity.set_position(position);
                }
            }
        }
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("qualified Castle protection campaign opens");
        let terrain = campaign.simulation().session.state.live.terrain.clone();
        let (player_slot, attacker, castle_slot, protected_position, player_life) = {
            let live = &mut campaign.simulation_mut().session.state.live;
            let player_slot = live.core.state.entity_index;
            let attacker = live
                .core
                .players
                .iter()
                .find(|player| player.is_ai)
                .expect("real qualified hostile player carrier")
                .entity_index;
            assert_ne!(attacker, player_slot);
            let castle_slot = live
                .arena
                .build_castle(live.core.state.position, player_slot, &terrain)
                .expect("ordinary qualified Castle constructor");
            let castle = live.arena.castle.first_mut().expect("owned Castle root");
            assert_eq!(castle.source_entity_index, castle_slot);
            castle.shift_yaw = -8_192;
            castle.shift_pitch = 1_664;
            castle.shift_roll = 1_664;
            castle.shift_fov = 0x4000;
            let position = Position {
                x: castle.position.x,
                y: castle.position.y,
                z: castle.position.z.wrapping_add(1_000),
            };
            for entity in [
                &mut live.arena.entities[usize::from(player_slot)],
                &mut live.shared_spells.player_entity,
            ] {
                entity.record[86..88].copy_from_slice(&100_i16.to_le_bytes());
                entity.record[88..90].copy_from_slice(&121_i16.to_le_bytes());
                entity.record[90..92].copy_from_slice(&121_i16.to_le_bytes());
                entity.record[92..94].copy_from_slice(&100_i16.to_le_bytes());
            }
            live.shared_spells.player_entities[0] = live.shared_spells.player_entity.clone();
            (
                player_slot,
                attacker,
                castle_slot,
                position,
                live.player_life,
            )
        };
        move_player(&mut campaign, protected_position);
        assert!(
            campaign
                .simulation()
                .world_objects()
                .player_castle_shift_aabb_overlap(
                    &campaign
                        .simulation()
                        .session
                        .state
                        .live
                        .shared_spells
                        .player_entity
                )
        );
        // A zero-damage visit still refreshes 2 and consumes exactly one visit.
        let compact_spell_bytes =
            campaign.simulation().shared_spells().local_player().record[345..347].to_vec();
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_protected_projection(&campaign, 1);
        assert_eq!(
            &campaign.simulation().shared_spells().local_player().record[345..347],
            compact_spell_bytes.as_slice(),
            "source word159 must not overwrite compact spell bytes"
        );
        let castle_life = campaign.simulation().world_objects().castle().unwrap().life;
        let castle_generation = campaign.simulation().world_objects().slot_generation(castle_slot);
        let events_before = campaign.simulation().world_objects().events().len();
        for hit in 1..=2 {
            {
                let live = &mut campaign.simulation_mut().session.state.live;
                // Distinguish the source full-struct memset from payload/attacker-only clears.
                live.arena.entities[usize::from(player_slot)].record[104..134].fill(0x5a);
                live.shared_spells.player_entity.record[104..134].fill(0x5a);
                for entity in &mut live.shared_spells.player_entities {
                    if entity.index == player_slot {
                        entity.record[104..134].fill(0x5a);
                    }
                }
            }
            campaign
                .simulation_mut()
                .queue_player_contact_damage(200, attacker);
            assert_eq!(
                campaign.simulation().entities()[usize::from(player_slot)].source_upkeep_payload(),
                200,
                "the next real contact starts with a cleared ownerless payload"
            );
            let _ = campaign.step(PlayerCommand::default(), 0);
            assert_protected_projection(&campaign, 1);
            let live = &campaign.simulation().session.state.live;
            assert_eq!(live.player_life, player_life);
            assert_eq!(
                live.arena.castle().unwrap().life,
                castle_life - hit * 200,
                "two contact producers must transfer 200 each, never 200 then 400"
            );
            assert_eq!(live.arena.slot_generation(castle_slot), castle_generation);
        }
        let away = Position {
            x: protected_position.x.wrapping_add(0x4000),
            y: protected_position.y,
            z: protected_position.z,
        };
        move_player(&mut campaign, away);
        assert!(
            !campaign
                .simulation()
                .world_objects()
                .player_castle_shift_aabb_overlap(
                    &campaign
                        .simulation()
                        .session
                        .state
                        .live
                        .shared_spells
                        .player_entity
                )
        );
        campaign
            .simulation_mut()
            .queue_player_contact_damage(200, attacker);
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_protected_projection(&campaign, 0);
        assert_eq!(
            campaign.simulation().session.state.live.player_life,
            player_life,
            "the first callback after departure consumes the remaining protected visit"
        );
        assert_eq!(
            campaign.simulation().world_objects().castle().unwrap().life,
            castle_life - 400
        );
        campaign
            .simulation_mut()
            .queue_player_contact_damage(200, attacker);
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        assert_eq!(
            live.player_life,
            player_life - 200,
            "the next unprotected visit reaches the ordinary damage consumer"
        );
        assert_eq!(live.shared_spells.player_life_regen_cooldown, 15);
        assert_eq!(
            (
                live.arena.entities[usize::from(player_slot)].source_upkeep_payload(),
                live.arena.entities[usize::from(player_slot)].source_upkeep_word_62()
            ),
            (200, 0),
            "normal source damage retains its ownerless residue; contact accumulation is unchanged"
        );
        let damage: Vec<_> = live.arena.events[events_before..]
            .iter()
            .filter_map(|event| {
                if let EconomyEvent::DamageApplied {
                    target_entity_index,
                    attacker_entity_index,
                    damage,
                    lethal,
                } = event
                {
                    (*attacker_entity_index == attacker).then_some((
                        *target_entity_index,
                        *damage,
                        *lethal,
                    ))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            damage,
            vec![
                (castle_slot, 200, false),
                (castle_slot, 200, false),
                (player_slot, 200, false)
            ],
            "protected transfer and normal damage are separate source visits"
        );
    }

    #[test]
    fn configured_player_contact_keeps_source_word_and_mailbox_semantics() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("qualified Level 2 campaign opens");
        let sim = campaign.simulation_mut();
        let player = sim.state.entity_index;
        let row = &mut sim.session.state.live.arena.entities[usize::from(player)];
        row.record[98..102].copy_from_slice(&i32::MAX.to_le_bytes());
        row.record[102..104].fill(0);

        let mailbox = |sim: &Mc2Simulation| {
            let row = &sim.entities()[usize::from(player)];
            (row.source_upkeep_payload(), row.source_upkeep_word_62())
        };
        sim.queue_player_contact_damage(1, 0);
        assert_eq!(
            mailbox(sim),
            (i32::MIN, 0),
            "unowned contact adds with wrapping"
        );
        sim.queue_player_contact_damage(0, 7);
        assert_eq!(
            mailbox(sim),
            (i32::MIN, 7),
            "zero payload still claims residue"
        );
        sim.queue_player_contact_damage(0, 8);
        assert_eq!(
            mailbox(sim),
            (0, 8),
            "owned contact replaces even with zero"
        );
        sim.queue_player_contact_damage(65_537, 9);
        assert_eq!(
            mailbox(sim),
            (1, 9),
            "source contact payload narrows to u16"
        );

        // Configured dead-player exception: 11900 still writes; 5EFA0 does
        // not consume an owned mailbox while the actual player life is negative.
        sim.session.state.live.player_life = -1;
        sim.session.state.live.arena.entities[usize::from(player)].set_life(-1);
        sim.session.state.live.shared_spells.set_player_entity_life(-1);
        sim.queue_player_contact_damage(3, 0);
        assert_eq!(mailbox(sim), (3, 0));
        sim.queue_player_contact_damage(-1, 6);
        assert_eq!(mailbox(sim), (65_538, 6));
        assert_eq!(sim.consume_player_damage(), None);
        assert_eq!(mailbox(sim), (65_538, 6));
    }

    #[test]
    fn qualified_player_hit_suppresses_sixteen_upkeep_visits_then_regenerates() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("qualified Level 2 campaign opens");
        let baseline_hash = campaign.state_hash();
        let player_slot = campaign.simulation().state.entity_index;
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .shared_spells
                .player_life_regen_cooldown,
            0,
            "the source full-player reset clears dword_0x18D"
        );
        let starting_life = {
            let live = &mut campaign.simulation_mut().session.state.live;
            let life = live.shared_spells.player_entity.max_life / 2;
            live.player_life = life;
            live.arena.entities[usize::from(player_slot)].set_life(life);
            live.arena.entities[usize::from(player_slot)].set_mana(0);
            live.arena.entities[usize::from(player_slot)].set_mana_regen(7);
            live.shared_spells.set_player_entity_life(life);
            live.shared_spells.player_entity.set_mana(0);
            live.shared_spells.player_entity.set_mana_regen(7);
            live.shared_spells.player_entities[0] = live.shared_spells.player_entity.clone();
            live.shared_spells.player_mana = 0;
            live.shared_spells.caster.mana = 0;
            life
        };
        // One speed-zero outer turn is one actual local-player source visit.
        // It applies the old zero life rate and selects the outdoor rate.
        let _ = campaign.step(PlayerCommand::default(), 0);
        let regen = campaign
            .simulation()
            .session
            .state
            .live
            .shared_spells
            .player_life_regen;
        assert!(regen > 0);
        assert_eq!(
            campaign.simulation().canonical_player_life_for_test(),
            starting_life
        );
        assert_eq!(campaign.simulation().shared_spells().player_mana(), 7);
        // Both contact controls need a real unprotected player visit. Let the
        // source Castle-protection countdown expire rather than bypassing it.
        for turn in 0..256 {
            if campaign.simulation().session.state.live.player_protection_ticks == 0 {
                break;
            }
            let _ = campaign.step(PlayerCommand::default(), 0);
            assert!(
                campaign
                    .simulation()
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "contact protection turn{turn}"
            );
        }
        assert_eq!(
            campaign.simulation().session.state.live.player_protection_ticks,
            0
        );
        // Restore the already-declared half-life test setup after natural
        // upkeep during protection, retaining every authoritative projection.
        {
            let live = &mut campaign.simulation_mut().session.state.live;
            live.player_life = starting_life;
            live.arena.entities[usize::from(player_slot)].set_life(starting_life);
            live.shared_spells.set_player_entity_life(starting_life);
            live.shared_spells.player_entities[0] = live.shared_spells.player_entity.clone();
        }
        // A source-admitted zero payload is still an owned contact. The
        // player's scheduled callback consumes it, arms the normal hit
        // cooldown and leaves health unchanged. Keep a no-contact branch for
        // the independent positive-damage regeneration control below.
        let mut zero_contact = campaign.clone();
        let before_zero = zero_contact.simulation().canonical_player_life_for_test();
        assert!(
            before_zero >= 0,
            "zero-contact consumer requires a living player"
        );
        let event_start = zero_contact.simulation().world_objects().events().len();
        zero_contact
            .simulation_mut()
            .queue_player_contact_damage(0, 1);
        {
            let row = &zero_contact.simulation().entities()[usize::from(player_slot)];
            assert_eq!(
                (row.source_upkeep_payload(), row.source_upkeep_word_62()),
                (0, 1)
            );
        }
        let _ = zero_contact.step(PlayerCommand::default(), 0);
        assert_eq!(
            zero_contact.simulation().canonical_player_life_for_test(),
            before_zero
        );
        assert_eq!(
            zero_contact.simulation().session.state.live.shared_spells.player_life_regen_cooldown,
            15
        );
        let row = &zero_contact.simulation().entities()[usize::from(player_slot)];
        assert_eq!(
            (row.source_upkeep_payload(), row.source_upkeep_word_62()),
            (0, 0)
        );
        assert!(zero_contact.simulation().world_objects().events()[event_start..]
            .iter()
            .any(|event| matches!(event,
                EconomyEvent::DamageApplied { target_entity_index,
                    attacker_entity_index: 1, damage: 0, lethal: false }
                    if *target_entity_index == player_slot)));
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(
            campaign.simulation().canonical_player_life_for_test(),
            starting_life + regen
        );
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .shared_spells
                .player_life_regen_cooldown,
            0
        );
        let held_spells = campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders;
        let selector_bytes = campaign
            .simulation()
            .shared_spells()
            .local_player()
            .record_bytes()[372..398]
            .to_vec();
        let events_before = campaign.simulation().world_objects().events().len();
        campaign
            .simulation_mut()
            .queue_player_contact_damage(100, 1);
        let damaged_life = starting_life + regen - 100;
        for visit in 0..16 {
            let mana_before = campaign.simulation().shared_spells().player_entity.mana;
            let mana_regen = campaign
                .simulation()
                .shared_spells()
                .player_entity
                .mana_regen;
            let _ = campaign.step(PlayerCommand::default(), 0);
            let live = &campaign.simulation().session.state.live;
            assert_eq!(live.shared_spells.player_life_regen_cooldown, 15 - visit);
            assert_eq!(
                (
                    live.player_life,
                    live.shared_spells.player_entity.life,
                    live.shared_spells.player_entities[0].life,
                    live.arena.entities[usize::from(player_slot)].life
                ),
                (damaged_life, damaged_life, damaged_life, damaged_life),
                "damage visit and following fifteen source visits suppress healing"
            );
            assert_eq!(
                live.shared_spells.player_entity.mana,
                mana_before
                    .wrapping_add(mana_regen)
                    .clamp(0, live.shared_spells.player_entity.max_mana),
                "life cooldown preserves ordinary mana recharge"
            );
            assert_eq!(
                live.shared_spells.local_player.enabled_spell_holders,
                held_spells
            );
            assert_eq!(
                &live.shared_spells.local_player.record_bytes()[372..398],
                selector_bytes.as_slice()
            );
            if visit == 0 {
                let clone = campaign.clone();
                assert_eq!(clone.state_hash(), campaign.state_hash());
                let mut changed = live.shared_spells.clone();
                changed.player_life_regen_cooldown -= 1;
                assert_ne!(changed.reset_hash(), live.shared_spells.reset_hash());
                assert_ne!(
                    changed.reset_hash_with_terrain(&live.terrain),
                    live.shared_spells.reset_hash_with_terrain(&live.terrain)
                );
            }
        }
        assert_eq!(
            campaign.simulation().world_objects().events()[events_before..]
                .iter()
                .filter(|event| matches!(event,
                EconomyEvent::DamageApplied { target_entity_index,
                    attacker_entity_index: 1, damage: 100, lethal: false }
                    if *target_entity_index == player_slot))
                .count(),
            1,
            "the retained ownerless mailbox must not reapply damage"
        );
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(
            campaign.simulation().canonical_player_life_for_test(),
            damaged_life + regen
        );
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .shared_spells
                .player_life_regen_cooldown,
            0
        );
        campaign.reset();
        assert_eq!(campaign.state_hash(), baseline_hash);
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .shared_spells
                .player_life_regen_cooldown,
            0
        );
    }

    #[test]
    fn authored_vault_repair_stands_until_destroyed_then_constructs_successor_and_reward() {
        let mut campaign =
            CampaignSession::open(authored_vault_package_path(), CampaignSelection::LEVEL2)
                .unwrap();
        campaign.reset();
        let session = campaign.simulation_mut();
        for (selector, expected) in [(21, (6, 8, 54)), (54, (8, 8, 0))] {
            let parameter = session.session.state.live.ordinary.house_parameters[&selector];
            assert_eq!(
                (
                    parameter.life_mana_scalar,
                    parameter.flags,
                    parameter.destruction_successor
                ),
                expected,
                "campaign reset must retain the actual BUILD bank"
            );
        }
        let (objective_index, target_stage_index) = install_authored_type_two_target(session, 153);
        session.consume_authored_group(0, 0, 8).unwrap();
        let vaults = [153, 154].map(|record| {
            session
                .world_objects()
                .authored_house_source_slot(record)
                .expect("group8 vault House")
        });
        {
            let runtime = &session.session.state.live.core.runtime;
            let stage_offset = 192 + target_stage_index * 14;
            let raw = runtime.bytes();
            assert_eq!(
                runtime.stages[target_stage_index].relation,
                RuntimeRelation::LiveEntity(vaults[0]),
                "the authored group binds record153 to its real House source"
            );
            assert_eq!(raw[stage_offset + 1] & 1, 1);
            assert_eq!(raw[stage_offset + 6], 2);
            assert_eq!(
                u32::from_le_bytes(
                    raw[stage_offset + 10..stage_offset + 14]
                        .try_into()
                        .unwrap()
                ),
                u32::from(vaults[0]) + 1
            );
        }
        {
            let runtime = &mut session.session.state.live.core.runtime;
            let stage_offset = 192 + target_stage_index * 14;
            let before = runtime.bytes()[stage_offset..stage_offset + 14].to_vec();
            for index in 0..runtime.objectives.len() {
                runtime.set_objective_stage_selector_for(index, target_stage_index, 0);
            }
            assert_eq!(runtime.replace_open_type2_target(vaults[0], vaults[1]), 0);
            assert_eq!(runtime.bytes()[stage_offset..stage_offset + 14], before);
            runtime.set_objective_stage_selector_for(objective_index, target_stage_index, 1);
            runtime.set_objective_level_end_for(objective_index, 1);
            assert_eq!(runtime.replace_open_type2_target(vaults[0], vaults[1]), 0);
            runtime.set_objective_level_end_for(objective_index, 0);
        }
        for _ in 0..32 {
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
        for slot in vaults {
            let house = session
                .session
                .state
                .live
                .ordinary
                .houses()
                .iter()
                .find(|house| house.entity_index == slot)
                .unwrap();
            assert_eq!(
                (house.active, house.action, house.building_index, house.life),
                (true, 52, 21, 6000)
            );
            assert_eq!(house.parameter.destruction_successor, 54);
        }
        let player = session.state.entity_index;
        let slot = vaults[0];
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(slot, 6001, player)
        );
        // Inspect the replacement callback before its new House advances
        // construction. Later callbacks can change the same protection bits.
        let mut replacement = session.clone();
        replacement.step_level2_source_pass(0);
        let old = *replacement.ordinary().houses().iter()
            .find(|row| row.entity_index == slot).unwrap();
        assert_eq!(old.action, crate::house::HOUSE_REMOVE_ACTION);
        let live = &mut replacement.session.state.live;
        let footprint = &live.ordinary.house_build_footprints[&old.building_index];
        let x = ((old.position.x.wrapping_add(128) >> 8) as u8).wrapping_sub(footprint.width / 2);
        let y = ((old.position.y.wrapping_add(128) >> 8) as u8).wrapping_sub(footprint.height / 2);
        let origin = usize::from(x) | (usize::from(y) << 8);
        let (cell, _) = footprint.cells().iter().enumerate().skip(1)
            .find(|(_, cell)| **cell != [0xff, 0xff]).expect("occupied adjacent BUILD cell");
        let neighbor_x = x.wrapping_add((cell % usize::from(footprint.width)) as u8);
        let neighbor_y = y.wrapping_add((cell / usize::from(footprint.width)) as u8);
        let neighbor = usize::from(neighbor_x) | (usize::from(neighbor_y) << 8);
        live.terrain.planes.angles[origin] |= 0x80;
        live.terrain.planes.angles[neighbor] |= 0x80;
        let mut historical = replacement.clone();
        historical.set_replay_legacy_house_demolition_source_order(true);
        replacement.step_house_sink_with_rollback(slot).unwrap();
        historical.step_house_sink_with_rollback(slot).unwrap();
        assert_eq!(replacement.canonical_terrain().planes().angles[origin] & 0x80, 0);
        assert_eq!(replacement.canonical_terrain().planes().angles[neighbor] & 0x80, 0x80);
        assert_eq!(historical.canonical_terrain().planes().angles[neighbor] & 0x80, 0);
        for _ in 0..4 {
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        let successor = *session
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .find(|house| house.active && house.building_index == 54)
            .expect("source successor BUILD54");
        assert_eq!(successor.xtype, 22);
        {
            let live = &session.session.state.live;
            let runtime = &live.core.runtime;
            let stage_offset = 192 + target_stage_index * 14;
            let successor_row = &live.arena.entities[usize::from(successor.entity_index)];
            assert_eq!((successor_row.class, successor_row.model), (10, 45));
            assert!(successor_row.active);
            assert_eq!(successor_row.font_type_index, 0);
            assert_eq!(
                runtime.stages[target_stage_index].relation,
                RuntimeRelation::LiveEntity(successor.entity_index)
            );
            assert_eq!(
                u32::from_le_bytes(
                    runtime.bytes()[stage_offset + 10..stage_offset + 14]
                        .try_into()
                        .unwrap()
                ),
                u32::from(successor.entity_index) + 1
            );
            assert_eq!(
                runtime.objectives[objective_index].stage_selectors[target_stage_index],
                1
            );
            assert_eq!(runtime.objectives[objective_index].is_level_end, 0);
        }
        for _ in 0..32 {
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
        let standing = session
            .session
            .state
            .live
            .ordinary
            .houses()
            .iter()
            .find(|house| house.entity_index == successor.entity_index)
            .unwrap();
        assert_eq!(
            (standing.active, standing.action, standing.life),
            (true, 52, 8000),
            "{standing:?}"
        );
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(successor.entity_index, u16::MAX, player)
        );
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
        assert!(
            session
                .world_objects()
                .spell_pickups()
                .iter()
                .any(|row| row.authored_index == 155),
            "final demolition must publish source reward group22"
        );
        let objective = &session.session.state.live.core.runtime.objectives[objective_index];
        // The injected raw Type2 relation above verifies source rebinding.
        // The semantic campaign still evaluates the authored Type9 objective.
        assert_eq!(objective.stage_selectors[target_stage_index], 1);
        assert_eq!(objective.is_level_end, 0);
        assert_eq!(
            session
                .campaign_building_objective_targets(target_stage_index)
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>(),
            vec![vaults[1]]
        );
    }

    #[test]
    fn authored_vault_successor_no_slot_keeps_the_original_type_two_target() {
        let mut campaign =
            CampaignSession::open(authored_vault_package_path(), CampaignSelection::LEVEL2)
                .unwrap();
        campaign.reset();
        let session = campaign.simulation_mut();
        let (objective_index, target_stage_index) = install_authored_type_two_target(session, 153);
        session.consume_authored_group(0, 0, 8).unwrap();
        let source_slot = session.world_objects().authored_house_source_slot(153).unwrap();
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        let player = session.state.entity_index;
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(source_slot, 6001, player)
        );
        session.step_level2_source_pass(0);
        assert_eq!(
            session
                .session
                .state
                .live
                .ordinary
                .houses()
                .iter()
                .find(|house| house.entity_index == source_slot)
                .unwrap()
                .action,
            crate::house::HOUSE_REMOVE_ACTION
        );
        assert!(
            session
                .fixture_world_objects_mut()
                .exhaust_new_event_capacity_for_test()
                .is_some()
        );
        session.step_level2_source_pass(0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses()
                .iter()
                .all(|house| !house.active || house.building_index != 54)
        );
        let runtime = &session.session.state.live.core.runtime;
        let stage_offset = 192 + target_stage_index * 14;
        assert_eq!(
            runtime.stages[target_stage_index].relation,
            RuntimeRelation::LiveEntity(source_slot)
        );
        assert_eq!(
            u32::from_le_bytes(
                runtime.bytes()[stage_offset + 10..stage_offset + 14]
                    .try_into()
                    .unwrap()
            ),
            u32::from(source_slot) + 1
        );
        assert_eq!(
            runtime.objectives[objective_index].stage_selectors[target_stage_index],
            1
        );
    }

    #[test]
    fn authored_vault_successor_missing_build_footprint_fails_before_mutation() {
        let mut campaign =
            CampaignSession::open(authored_vault_package_path(), CampaignSelection::LEVEL2)
                .unwrap();
        campaign.reset();
        let session = campaign.simulation_mut();
        let _ = install_authored_type_two_target(session, 153);
        session.consume_authored_group(0, 0, 8).unwrap();
        let source_slot = session.world_objects().authored_house_source_slot(153).unwrap();
        {
            let live = &mut session.session.state.live;
            let house = live.ordinary.houses.house_mut(source_slot).unwrap();
            house.action = crate::house::HOUSE_REMOVE_ACTION;
            assert_ne!(house.parameter.destruction_successor, 0);
            let building_index = house.building_index;
            assert!(
                live.ordinary
                    .house_build_footprints
                    .remove(&building_index)
                    .is_some()
            );
        }
        let before = campaign.clone();
        let error = campaign
            .simulation_mut()
            .step_house_sink_with_rollback(source_slot)
            .unwrap_err();
        assert!(error.contains("BUILD footprint"));
        assert_eq!(campaign.simulation(), before.simulation());
        assert_eq!(campaign.state_hash(), before.state_hash());
    }

    #[test]
    fn semantic_house_uses_the_ordinary_source_lifecycle_and_rejects_effect_substitution() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();
        let house = session
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.active && house.action == 52)
            .copied()
            .expect("real package contains a live House");
        assert_eq!(
            session.building_kind_for_source_slot(house.entity_index, SourceRoute::House),
            Some(BuildingKind::House)
        );

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::House { source_slot, .. }
                if *source_slot == house.entity_index
        )));
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let visited_house = session
            .ordinary()
            .houses()
            .iter()
            .find(|candidate| candidate.entity_index == house.entity_index)
            .expect("ordinary House remains live after its callback");
        assert_eq!(visited_house.phase, house.phase.wrapping_add(1));

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);

        let mut mismatch = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor reopens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        let mismatch_slot = mismatch_session
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.active && house.action == 52)
            .map(|house| house.entity_index)
            .expect("real package House has a source slot");
        mismatch_session
            .fixture_ordinary_mut()
            .house_mut(mismatch_slot)
            .expect("semantic House carrier remains live")
            .action = 5;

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
                        && message.contains("semantic house")
                        && message.contains("action 5")
                ))
        );
        assert!(
            mismatch_session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::House { source_slot, .. } if *source_slot == mismatch_slot
                ))
        );
    }

    #[test]
    fn semantic_area_exit_trigger_activates_its_package_group_and_rejects_entry_substitution() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();
        let trigger = session
            .entities()
            .iter()
            .find(|source| {
                source.active
                    && session.switch_kind_for_source_slot(source.index)
                        == Some(SwitchKind::AreaExitTrigger)
                    && source.source_id == 1
            })
            .cloned()
            .expect("real Level 1 reset contains the group-1 area-exit trigger");
        assert_eq!((trigger.model, trigger.action), (1, 1));

        let turns_until_inside_cadence =
            usize::from((8_u8.wrapping_sub(trigger.phase & 7)) & 7) + 1;
        for _ in 0..turns_until_inside_cadence {
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot,
                group: 1,
                ..
            } if *source_slot == trigger.index
        )));
        let inside = &session.entities()[usize::from(trigger.index)];
        assert!(inside.active);
        assert!(!inside.drawing_disabled());

        let player_entity_index = session.state.entity_index;
        session
            .set_entity_position(
                player_entity_index,
                Position {
                    x: trigger.position.x.wrapping_add(20_000),
                    y: trigger.position.y,
                    z: trigger.position.z,
                },
            )
            .expect("stage the real player outside the package trigger extent");
        let phase_before_exit = session.entities()[usize::from(trigger.index)].phase;
        let turns_until_exit_cadence =
            usize::from((8_u8.wrapping_sub(phase_before_exit & 7)) & 7) + 1;
        for _ in 0..turns_until_exit_cadence {
            session.step_outer_turn(PlayerCommand::default(), 0);
        }

        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot,
                group: 1,
                authored_indices,
                ..
            } if *source_slot == trigger.index
                && authored_indices.starts_with(&[31, 99, 104])
        )));
        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::Error { source_slot, .. } if *source_slot == trigger.index
        )));
        let fired = &session.entities()[usize::from(trigger.index)];
        assert!(fired.active);
        assert!(fired.drawing_disabled());
        assert_eq!(
            fired.phase,
            phase_before_exit
                .wrapping_add(u8::try_from(turns_until_exit_cadence).expect("one cadence fits u8"))
        );

        let trigger_handle = session
            .source_arena()
            .handle(trigger.index)
            .expect("the hidden trigger retains its incarnation until the next source pass");
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session.source_arena().resolve(trigger_handle).is_none(),
            "the following source pass reclaims the fired trigger"
        );
        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);

        let mut mismatch = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor reopens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        let mismatch_slot = mismatch_session
            .entities()
            .iter()
            .find(|source| {
                source.active
                    && mismatch_session.switch_kind_for_source_slot(source.index)
                        == Some(SwitchKind::AreaExitTrigger)
                    && source.source_id == 1
            })
            .map(|source| source.index)
            .expect("semantic area-exit trigger has a source slot");
        mismatch_session.session.state.live.arena.entities[usize::from(mismatch_slot)].action = 0;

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
                        && message.contains("semantic area_exit_trigger")
                        && message.contains("model 1 action 0")
                ))
        );
        assert!(
            mismatch_session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot,
                        group: 1,
                        ..
                    } if *source_slot == mismatch_slot
                ))
        );
    }

    #[test]
    fn initial_ordinary_exit_route_is_hashed_resettable_and_not_rebound_after_publication() {
        use crate::world::portals::OrdinaryExitRoute;

        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let original = campaign.state_hash();
        campaign
            .simulation_mut()
            .install_initial_ordinary_exit_route(OrdinaryExitRoute::CampaignMap)
            .unwrap();
        assert_eq!(campaign.state_hash(), original);
        let mut hashes = std::collections::BTreeSet::from([original]);
        for route in [
            OrdinaryExitRoute::UnfinishedSecretContinuation,
            OrdinaryExitRoute::SecretReturnFromParentContinuation,
        ] {
            let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1).unwrap();
            campaign
                .simulation_mut()
                .install_initial_ordinary_exit_route(route)
                .unwrap();
            let continued = campaign.state_hash();
            assert!(hashes.insert(continued));
            campaign.reset();
            assert_eq!(campaign.state_hash(), continued);
            assert_eq!(
                campaign.simulation().level_exit_sequence().ordinary_exit_route,
                route
            );
            assert!(
                campaign
                    .simulation_mut()
                    .install_initial_ordinary_exit_route(OrdinaryExitRoute::CampaignMap)
                    .is_err()
            );
            assert_eq!(campaign.state_hash(), continued);
        }

        let mut running = CampaignSession::open(&package, CampaignSelection::LEVEL1).unwrap();
        running
            .simulation_mut()
            .step_outer_turn(PlayerCommand::default(), 0);
        let before = running.state_hash();
        assert!(
            running
                .simulation_mut()
                .install_initial_ordinary_exit_route(
                    OrdinaryExitRoute::UnfinishedSecretContinuation
                )
                .is_err()
        );
        assert_eq!(running.state_hash(), before);
    }

    #[test]
    fn semantic_exit_portal_trigger_starts_once_then_reclaims_and_rejects_raw_substitution() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();

        // The preceding objective gate is a separate package-present chain.
        // Stage only its real group-4 boundary; construction, numeric visits,
        // trigger cadence, audio, hide, and reclaim remain production-owned.
        session
            .consume_authored_group(0, 0, 4)
            .expect("real package group 4 materializes through the shared arena");
        let portal = session
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == 132)
            .copied()
            .expect("package row 132 is the exit portal");
        let trigger = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.authored_index == 137)
            .copied()
            .expect("package row 137 is the exit-sequence trigger");
        assert_eq!(
            session.scenery_kind_for_source_slot(portal.source_entity_index),
            Some(SceneryKind::ExitPortal)
        );
        assert_eq!(
            session.switch_kind_for_source_slot(trigger.source_entity_index),
            Some(SwitchKind::ExitSequenceTrigger)
        );
        assert_eq!((portal.model, portal.action), (3, 8));
        assert_eq!(portal.control_flags & 1, 1);
        assert_eq!((trigger.model, trigger.action), (12, 12));

        let player_entity_index = session.state.entity_index;
        assert!(
            player_entity_index < trigger.source_entity_index,
            "the package player cursor must precede the newly allocated exit trigger"
        );
        session
            .set_entity_position(player_entity_index, trigger.position)
            .expect("stage the real player inside the real package trigger");
        let turns_until_cadence = usize::from((8_u8.wrapping_sub(trigger.phase & 7)) & 7) + 1;
        for _ in 1..turns_until_cadence {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(!session.level_exit_sequence().active);
            assert!(
                session.dispatch_events().iter().all(|event| !matches!(
                    event,
                    Mc2DispatchEvent::LevelExitSequenceStarted { .. }
                ))
            );
        }

        let journal_start = session.effect_journal().records().len();
        session.step_outer_turn(PlayerCommand::default(), 0);
        let exit = session.level_exit_sequence();
        assert_eq!(
            (
                exit.active,
                exit.complete,
                exit.phase,
                exit.timer,
                exit.trigger_entity_index,
                exit.portal_entity_index,
            ),
            (
                true,
                false,
                0,
                0,
                trigger.source_entity_index,
                portal.source_entity_index,
            )
        );
        assert_eq!(
            session
                .world_objects()
                .authored_class14()
                .iter()
                .find(|source| source.source_entity_index == portal.source_entity_index)
                .expect("the captured exit portal remains in the shared arena")
                .control_flags
                & 1,
            0,
            "the trigger reveals the authoritative portal row"
        );
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::LevelExitSequenceStarted {
                trigger_entity_index,
                portal_entity_index,
                ..
            } if *trigger_entity_index == trigger.source_entity_index
                && *portal_entity_index == portal.source_entity_index
        )));
        let new_records = &session.effect_journal().records()[journal_start..];
        let sound_ordinal = new_records
            .iter()
            .position(|record| {
                matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        entity_index,
                        sound_id: 41,
                        ..
                    }) if entity_index == player_entity_index
                )
            })
            .expect("the overlap sound is journaled against the player");
        let start_ordinal = new_records
            .iter()
            .position(|record| {
                matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Dispatch(
                        Mc2DispatchEvent::LevelExitSequenceStarted {
                            trigger_entity_index,
                            ..
                        }
                    ) if trigger_entity_index == trigger.source_entity_index
                )
            })
            .expect("the semantic exit start is journaled");
        assert!(sound_ordinal < start_ordinal);
        assert!(
            new_records.iter().all(|record| !matches!(
                record.effect,
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::ExitSequenceSwitch,
                    ..
                })
            )),
            "the already-visited player slot cannot run action 12 in the trigger pass"
        );
        let armed_player = &session.entities()[usize::from(player_entity_index)];
        assert_eq!(armed_player.action, crate::world::portals::EXIT_PLAYER_ACTION);
        assert_eq!(armed_player.record_bytes()[74], 0);
        let retained = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.source_entity_index == trigger.source_entity_index)
            .expect("the hidden trigger is retained through its firing pass");
        assert!(retained.active);
        assert!(retained.fired);
        assert!(!retained.drawing_enabled);
        assert_eq!(
            retained.phase,
            trigger
                .phase
                .wrapping_add(u8::try_from(turns_until_cadence).expect("one cadence fits u8"))
        );

        let phase_zero_journal_start = session.effect_journal().records().len();
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .world_objects()
                .authored_switch_producers()
                .iter()
                .all(|source| source.source_entity_index != trigger.source_entity_index)
        );
        let phase_one = session.level_exit_sequence();
        assert_eq!(
            (
                phase_one.active,
                phase_one.complete,
                phase_one.phase,
                phase_one.palette_submode,
                phase_one.player_status_flags,
            ),
            (
                true,
                false,
                1,
                crate::world::portals::EXIT_PALETTE_ENTRY_FLASH_REQUEST,
                0x20
            )
        );
        let phase_one_player = &session.entities()[usize::from(player_entity_index)];
        assert_eq!(
            phase_one_player.action,
            crate::world::portals::EXIT_PLAYER_ACTION
        );
        assert_eq!(phase_one_player.record_bytes()[74], 1);
        assert!(
            session.effect_journal().records()[phase_zero_journal_start..]
                .iter()
                .any(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::ExitSequenceSwitch,
                        entity_index,
                        sound_id: crate::world::portals::EXIT_SWITCH_SOUND,
                        ..
                    }) if entity_index == player_entity_index
                ))
        );
        assert_eq!(
            session
                .campaign_state()
                .live
                .core
                .context
                .effects
                .as_ref()
                .expect("campaign flight effects remain present")
                .palette_submode,
            crate::world::portals::EXIT_PALETTE_ENTRY_FLASH_REQUEST
        );

        let generation = session.session.generation;
        let mut effect_cursor = session.effect_journal().cursor(generation);
        let mut acceleration_sound_count = 0;
        let mut palette_modes = std::collections::BTreeSet::new();
        for _ in 0..700 {
            if session.level_exit_sequence().complete {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            palette_modes.insert(session.level_exit_sequence().palette_submode);
            let page = session
                .effect_journal()
                .page(generation, effect_cursor, usize::MAX)
                .expect("exit sequence effects remain page-readable");
            acceleration_sound_count += page
                .records
                .iter()
                .filter(|record| {
                    matches!(
                        record.effect,
                        crate::campaign::journal::CampaignEffect::Flight(
                            FlightEvent::PrepareSound {
                                sound_id: crate::world::portals::EXIT_ACCELERATION_SOUND,
                                ..
                            }
                        )
                    )
                })
                .count();
            effect_cursor = page.next_cursor;
        }
        let completed = session.level_exit_sequence();
        assert_eq!(
            session.session.state.live.source_player_result.result_byte(),
            0x0a
        );
        assert_eq!(
            (
                completed.active,
                completed.complete,
                completed.phase,
                completed.result_code,
                completed.player_status_flags,
                completed.display_blank,
                completed.blur_mode,
                completed.camera_fov,
                completed.palette_submode,
            ),
            (
                false,
                true,
                12,
                10,
                10,
                true,
                0,
                121,
                crate::world::portals::EXIT_PALETTE_NONE,
            )
        );
        // PaletteChanges consumes request5 into fade10, then clears the
        // request at step28. The installed black colors survive mode0.
        assert!(palette_modes.contains(&crate::world::portals::EXIT_PALETTE_BLACK_REQUEST));
        assert!(palette_modes.contains(&10));
        assert!(palette_modes.contains(&crate::world::portals::EXIT_PALETTE_NONE));
        let mut final_palette = [252_u8; 768];
        session.session.state.live.arena.fields.palette.apply_rgb8(&mut final_palette);
        assert_eq!(final_palette, [0; 768]);
        assert_eq!(acceleration_sound_count, 1);
        assert_eq!(
            session
                .dispatch_events()
                .iter()
                .filter(|event| matches!(
                    event,
                    Mc2DispatchEvent::LevelExitSequenceCompleted {
                        player_entity_index: completed_player,
                        result_code: 10,
                        ..
                    } if *completed_player == player_entity_index
                ))
                .count(),
            1
        );
        let completed_player = &session.entities()[usize::from(player_entity_index)];
        assert_eq!(
            completed_player.action,
            crate::world::portals::EXIT_PLAYER_ACTION
        );
        assert_eq!(completed_player.record_bytes()[74], 12);
        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);
        assert_eq!(
            campaign.simulation().level_exit_sequence(),
            LevelExitSequence::default()
        );

        let mut mismatch = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor reopens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        mismatch_session
            .consume_authored_group(0, 0, 4)
            .expect("real package group 4 materializes for the planted negative");
        let mismatch_slot = mismatch_session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.authored_index == 137)
            .map(|source| source.source_entity_index)
            .expect("the semantic exit trigger has a source slot");
        mismatch_session
            .fixture_world_objects_mut()
            .authored_switch_producers
            .iter_mut()
            .find(|source| source.source_entity_index == mismatch_slot)
            .expect("the package trigger remains in the shared arena")
            .action = 0;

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
                        && message.contains("semantic exit_sequence_trigger")
                        && message.contains("model 12 action 0")
                ))
        );
        assert_eq!(
            mismatch_session.level_exit_sequence(),
            LevelExitSequence::default()
        );
    }

    #[test]
    fn semantic_tree_dispatch_rejects_raw_stone_selector_in_source_pass() {
        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let session = campaign.simulation_mut();
        session
            .consume_authored_group(0, 0, 1)
            .expect("real package group 1 materializes through the shared arena");
        let tree = session
            .world_objects()
            .authored_trees()
            .iter()
            .find(|source| source.authored_index == 155)
            .copied()
            .expect("package-authored Tree is present in the shared arena");
        {
            let mut economy = session.fixture_world_objects_mut();
            let source = economy
                .authored_trees
                .iter_mut()
                .find(|source| source.source_entity_index == tree.source_entity_index)
                .expect("allocated Tree remains in the shared arena");
            source.action = 3;
        }

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session.dispatch_events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::Error {
                        source_slot,
                        message,
                        ..
                    } if *source_slot == tree.source_entity_index
                        && message.contains("semantic tree")
                        && message.contains("Stone")
                )
            }),
            "dispatch events: {:?}",
            session.dispatch_events()
        );
    }

    #[test]
    fn package_stone_is_not_misclassified_as_an_area_exit_switch() {
        const REUSED_SWITCH_SLOT: u16 = 150;

        let package = level_one_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens");
        let session = campaign.simulation_mut();
        assert_eq!(
            session
                .session
                .definition
                .switch_for_initial_source_slot(REUSED_SWITCH_SLOT),
            Some(SwitchKind::AreaEntryTrigger)
        );
        assert_eq!(session.world_objects().slot_generation(REUSED_SWITCH_SLOT), 0);
        let stone_feature = session
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| feature.index == 154)
            .expect("package group 6 contains its authored Stone");
        assert_eq!((stone_feature.kind, stone_feature.subtype), (2, 1));
        session.fixture_world_objects_mut().exhaust_new_event_capacity_for_test();
        assert!(
            session
                .fixture_world_objects_mut()
                .restore_new_event_slot_for_test(REUSED_SWITCH_SLOT)
        );
        let stone_slot = session
            .allocate_authored_stone_feature(stone_feature)
            .expect("the real package Stone reuses the semantic switch slot");
        assert_eq!(stone_slot, REUSED_SWITCH_SLOT);
        assert!(session.world_objects().slot_generation(stone_slot) > 0);
        let phase_before = session.entities()[usize::from(stone_slot)].phase;

        session.step_outer_turn(PlayerCommand::default(), 0);

        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::Error { source_slot, .. } if *source_slot == stone_slot
        )));
        let stone = &session.entities()[usize::from(stone_slot)];
        assert_eq!((stone.class, stone.model, stone.action), (2, 1, 3));
        assert_eq!(stone.phase, phase_before.wrapping_add(1));
    }

    #[test]
    fn level_two_no_standing_buildings_waits_for_reclaim_and_cadence_then_opens_group31() {
        const PRIOR_STAGE: usize = 3;
        const FINAL_STAGE: usize = 4;
        const GROUP31_ROWS: [u16; 15] = [
            209, 244, 260, 261, 262, 264, 265, 266, 267, 268, 269, 270, 271, 272, 274,
        ];

        // Stage the preceding objective boundary and supply fixed damage
        // mailboxes. Construction, successors, reclaim, objective evaluation
        // and the exit producer still run through the ordinary scheduler.
        let package = authored_vault_package_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("real Level 2 descriptor opens");
        let baseline_hash = campaign.state_hash();
        let session = campaign.simulation_mut();
        let objective_id =
            crate::level_definition::LevelObjectiveId::parse("objective.clear.payahandra_vaults")
                .unwrap();
        assert_eq!(
            session
                .session
                .definition
                .standing_building_chain(&objective_id),
            Some(&[21, 54][..])
        );
        let ordinary_house_rows = session
            .ordinary()
            .houses()
            .iter()
            .filter(|house| house.active)
            .map(|house| (house.entity_index, house.building_index))
            .collect::<Vec<_>>();
        let ordinary_houses = ordinary_house_rows
            .iter()
            .map(|(_, selector)| *selector)
            .collect::<Vec<_>>();
        assert_eq!(ordinary_houses.len(), 22);
        assert!(
            session
                .campaign_building_objective_targets(FINAL_STAGE)
                .is_empty()
        );
        assert!(
            ordinary_houses
                .iter()
                .all(|selector| ![21, 54].contains(selector))
        );
        let group31_root = session
            .entities()
            .iter()
            .find(|entity| {
                entity.active
                    && entity.class == 11
                    && entity.model == 4
                    && entity.action == 4
                    && entity.source_id == 31
            })
            .map(|entity| entity.index)
            .expect("real Level 2 group-31 root");
        assert_eq!(group31_root, 37);

        // Stage only the preceding real model-32 boundary, then invoke its
        // canonical group-8 consumer before the turn under test. The
        // tested turns still own every model-45 callback, epilogue, reclaim,
        // objective evaluation, and group-31 consumer.
        {
            let objective = &mut session.session.state.live.core.runtime.objectives[0];
            objective.stage_selectors.fill(0);
            objective.stage_selectors[PRIOR_STAGE] = 2;
            objective.text_selector = PRIOR_STAGE as u8;
            objective.done = 0;
            objective.is_level_end = 0;
        }
        let group8_root = session.entities().iter()
            .filter(|entity| entity.active && entity.class == 11 && entity.model == 32
                && entity.action == 32 && entity.source_id == 8)
            .min_by_key(|entity| entity.index)
            .expect("real imported group-8 objective producer").index;
        assert_eq!(group8_root, 32);
        session.consume_authored_group(0, group8_root, 8).expect("canonical group-8 source scan");
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 32,
                group: 8,
                authored_indices,
                ..
            } if authored_indices.as_ref() == [153, 154]
        )));
        let vault_slots = [153, 154].map(|record| {
            session
                .world_objects()
                .authored_house_source_slot(record)
                .unwrap()
        });
        let frozen_before_group8 = session
            .session
            .state
            .live
            .source_model45_building_selectors
            .clone();
        let mut expected_current_census = ordinary_houses.clone();
        expected_current_census.extend([21, 21]);
        expected_current_census.sort_unstable();
        let live = &session.session.state.live;
        let mut current_census = live
            .ordinary
            .current_building_rows(&live.arena)
            .into_iter()
            .map(|(_, selector, _)| selector)
            .collect::<Vec<_>>();
        current_census.sort_unstable();
        assert_eq!(current_census, expected_current_census);

        // A zero-pass outer turn must not rebuild the source list. The two
        // newly born targets are visible in current rows but remain absent
        // from the last UpdateEntities membership until a real pass starts.
        session.session.state.live.source_frame_timing_index = 14;
        session.step_outer_turn(PlayerCommand::default(), 3);
        assert_eq!(session.source_frame_timing_index, 15);
        let marked = session.campaign_building_objective_targets(FINAL_STAGE);
        assert_eq!(
            marked.len(),
            2,
            "completed outer-turn group-8 births are objective map targets"
        );
        assert!(
            session
                .campaign_building_objective_targets(PRIOR_STAGE)
                .is_empty(),
            "the preceding reach-location objective does not acquire building targets"
        );
        assert_eq!(
            session.session.state.live.source_model45_building_selectors,
            frozen_before_group8
        );

        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        for slot in vault_slots {
            let house = session
                .ordinary()
                .houses()
                .iter()
                .find(|house| house.entity_index == slot)
                .unwrap();
            assert_eq!(
                (house.active, house.building_index, house.action, house.life),
                (true, 21, 52, 6000)
            );
        }
        {
            let live = &mut session.session.state.live;
            let objective = &mut live.core.runtime.objectives[0];
            objective.stage_selectors.fill(2);
            objective.stage_selectors[FINAL_STAGE] = 1;
            objective.text_selector = FINAL_STAGE as u8;
            objective.done = 0;
            objective.is_level_end = 0;
            live.objective_pause = 0;
            live.objective_done = false;
        }

        let player = session.state.entity_index;
        for slot in vault_slots {
            assert!(
                session
                    .session
                    .state
                    .live
                    .ordinary
                    .houses
                    .submit_source_damage(slot, 6001, player)
            );
        }
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                session.runtime().objectives[0].stage_selectors[FINAL_STAGE],
                1
            );
        }
        let successors = session
            .ordinary()
            .houses()
            .iter()
            .filter(|house| house.active && house.building_index == 54)
            .map(|house| {
                assert_eq!((house.action, house.life), (52, 8000));
                house.entity_index
            })
            .collect::<Vec<_>>();
        assert_eq!(successors.len(), 2);
        assert_eq!(
            session
                .campaign_building_objective_targets(FINAL_STAGE)
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>(),
            successors
        );

        // Leave the second successor standing across a cadence boundary.
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(successors[0], 8001, player)
        );
        for _ in 0..16 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                session.runtime().objectives[0].stage_selectors[FINAL_STAGE],
                1
            );
        }
        assert_eq!(
            session
                .campaign_building_objective_targets(FINAL_STAGE)
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>(),
            successors[1..]
        );

        // Even when demolition runs on a due frame, its pass-start membership
        // blocks completion. The next due frame may complete after reclaim.
        session.session.state.live.source_frame_timing_index = 15;
        session.session.state.live.core.players[0].turn = 3;
        assert!(
            session
                .session
                .state
                .live
                .ordinary
                .houses
                .submit_source_damage(successors[1], 8001, player)
        );
        for frame in 16..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(session.source_frame_timing_index, frame);
            assert_eq!(
                session.runtime().objectives[0].stage_selectors[FINAL_STAGE],
                1
            );
        }
        assert!(
            session
                .campaign_building_objective_targets(FINAL_STAGE)
                .is_empty()
        );
        assert!(
            session
                .world_objects()
                .spell_pickups()
                .iter()
                .any(|row| row.authored_index == 155)
        );
        assert!(
            session
                .world_objects()
                .spell_pickups()
                .iter()
                .any(|row| row.authored_index == 156)
        );
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.source_frame_timing_index, 32);
        assert_eq!(
            session.runtime().objectives[0].stage_selectors[FINAL_STAGE],
            2
        );
        assert_eq!(session.runtime().objectives[0].is_level_end, 1);
        assert!(
            session.campaign_exit_objective_target().is_none(),
            "completion alone must not invent an exit before its group is born"
        );
        assert_eq!(
            session
                .ordinary()
                .houses()
                .iter()
                .filter(|house| house.active)
                .count(),
            22,
            "ordinary Houses are not members of the package-bound [21,54] target chain"
        );
        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated { group: 31, .. }
        )));

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot: 37,
                group: 31,
                authored_indices,
                ..
            } if authored_indices.as_ref() == GROUP31_ROWS
        )));
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );

        let target = session
            .campaign_exit_objective_target()
            .expect("ordinary group-31 birth exposes the live exit arrow target");
        let exit = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.active && source.source_entity_index == target.0)
            .expect("target uses the dynamic source carrier, not a stale imported row");
        assert_eq!((exit.model, exit.action), (12, 12));
        assert_eq!(target.1, exit.position);
        let before_map_poll = session.campaign_state_hash();
        assert_eq!(session.campaign_exit_objective_target(), Some(target));
        assert_eq!(session.campaign_state_hash(), before_map_poll);

        campaign.reset();
        assert_eq!(campaign.state_hash(), baseline_hash);
        let reset = campaign.simulation();
        assert_eq!(reset.source_frame_timing_index, 0);
        assert_eq!(reset.runtime().objectives[0].is_level_end, 0);
        assert!(reset.campaign_exit_objective_target().is_none());
        assert!(
            reset
                .entities()
                .get(usize::from(group31_root))
                .is_some_and(|root| root.active && !root.drawing_disabled())
        );
    }

    #[test]
    fn semantic_experience_scroll_collects_and_reclaims_through_the_source_scheduler() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("real Level 2 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();
        session
            .consume_authored_group(0, 0, 5)
            .expect("real package group 5 materializes through the shared arena");
        let scroll = session
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == 248)
            .copied()
            .expect("package-authored experience scroll is present in the shared arena");
        assert_eq!(
            session.item_kind_for_source_slot(scroll.source_entity_index),
            Some(ItemKind::ExperienceScroll)
        );
        let experience_before = *session.shared_spells().spell_experience();
        let player_entity_index = session.state.entity_index;
        session
            .set_entity_position(player_entity_index, scroll.position)
            .expect("stage the real player at the real package scroll position");

        session.step_outer_turn(PlayerCommand::default(), 0);

        assert!(session.shared_spells().pickup_events().iter().any(|event| {
            matches!(
                event,
                SpellEvent::ExperienceScrollCollected {
                    source_slot,
                    player_entity_index: observed_player,
                } if *source_slot == scroll.source_entity_index
                    && *observed_player == player_entity_index
            )
        }));
        assert_ne!(
            session.shared_spells().spell_experience(),
            &experience_before,
            "the semantic item callback must reach the existing XP consumer"
        );
        let retained = session
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.source_entity_index == scroll.source_entity_index)
            .expect("collected scroll remains allocated through its callback pass");
        assert!(retained.active);
        assert!(!retained.drawing_enabled);
        assert_eq!(retained.phase, scroll.phase.wrapping_add(1));
        assert!(
            session
                .world_objects()
                .map_chains()
                .is_linked(scroll.source_entity_index)
        );

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            !session
                .world_objects()
                .authored_class14()
                .iter()
                .any(|source| source.source_entity_index == scroll.source_entity_index)
        );
        assert!(
            !session
                .world_objects()
                .map_chains()
                .is_linked(scroll.source_entity_index)
        );
        assert!(
            session
                .world_objects()
                .slots.free_slots
                .contains(&scroll.source_entity_index)
        );

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);

        let mut mismatch = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("real Level 2 descriptor reopens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        mismatch_session
            .consume_authored_group(0, 0, 5)
            .expect("real package group 5 materializes for the planted negative");
        let mismatch_scroll_slot = mismatch_session
            .world_objects()
            .authored_class14()
            .iter()
            .find(|source| source.authored_index == 248)
            .map(|source| source.source_entity_index)
            .expect("the real package scroll has a source slot");
        let mut mismatch_economy = mismatch_session.fixture_world_objects_mut();
        let source = mismatch_economy
            .authored_class14
            .iter_mut()
            .find(|source| source.source_entity_index == mismatch_scroll_slot)
            .expect("the semantic scroll carrier remains mutable in the shared arena");
        source.model = 3;
        source.action = 8;

        mismatch_session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(mismatch_session.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Error {
                    source_slot,
                    message,
                    ..
                } if *source_slot == mismatch_scroll_slot
                    && message.contains("semantic experience_scroll")
                    && message.contains("model 3 action 8")
            )
        }));
        assert!(!mismatch_session
            .shared_spells()
            .pickup_events()
            .iter()
            .any(|event| matches!(event, SpellEvent::ExperienceScrollCollected { source_slot, .. } if *source_slot == mismatch_scroll_slot)));

        let mut suppressed = CampaignSession::open(&package, CampaignSelection::LEVEL2).unwrap();
        suppressed.simulation_mut().install_initial_mission_rewards(
            crate::campaign::rewards::MissionRewards::Suppressed,
        ).unwrap();
        let suppressed_reset = suppressed.state_hash();
        assert_ne!(suppressed_reset, reset_hash);
        let session = suppressed.simulation_mut();
        session.consume_authored_group(0, 0, 5).unwrap();
        let scroll = *session.world_objects().authored_class14().iter()
            .find(|row| row.authored_index == 248).unwrap();
        let xp = *session.shared_spells().spell_experience();
        session.set_entity_position(session.state.entity_index, scroll.position).unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.shared_spells().spell_experience(), &xp);
        assert!(!session.shared_spells().pickup_events().iter().any(|event| matches!(
            event, SpellEvent::ExperienceScrollCollected { source_slot, .. }
                if *source_slot == scroll.source_entity_index
        )));
        let hidden = session.world_objects().authored_class14().iter()
            .find(|row| row.source_entity_index == scroll.source_entity_index).unwrap();
        assert!(hidden.active && !hidden.drawing_enabled);
        assert_eq!(hidden.control_flags & 1, 1);
        assert_eq!(hidden.position, scroll.position, "suppression runs before ground snapping");
        assert_eq!(hidden.phase, scroll.phase.wrapping_add(1));
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.world_objects().slots.free_slots.contains(&scroll.source_entity_index));
        assert!(session.install_initial_mission_rewards(crate::campaign::rewards::MissionRewards::Enabled).is_err());
        suppressed.reset();
        assert_eq!(suppressed.state_hash(), suppressed_reset);
        assert_eq!(suppressed.simulation().mission_rewards(), crate::campaign::rewards::MissionRewards::Suppressed);
    }

    #[test]
    fn semantic_objective_gate_activates_its_package_group_and_rejects_unbound_rows() {
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
            .expect("real Level 2 descriptor opens");
        let reset_hash = campaign.state_hash();
        let session = campaign.simulation_mut();
        let (gate_slot, gate_stage_index) = session
            .entities()
            .iter()
            .find(|entity| {
                entity.active
                    && entity.class == 11
                    && entity.model == 32
                    && entity.action == 32
                    && entity.source_id == 21
            })
            .map(|entity| {
                (
                    entity.index,
                    usize::try_from(entity.level_gate)
                        .expect("objective-gate stage index fits usize"),
                )
            })
            .expect("the real reset contains the group-21 objective gate");
        assert_eq!(
            session.switch_kind_for_source_slot(gate_slot),
            Some(SwitchKind::ObjectiveGate)
        );

        session.step_outer_turn(PlayerCommand::default(), 0);

        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated { group: 21, .. }
        )));
        assert!(!session.entities()[usize::from(gate_slot)].drawing_disabled());

        for objective_index in 0..session.session.state.live.core.runtime.objectives.len() {
            session
                .session
                .state
                .live
                .core
                .runtime
                .set_objective_stage_selector_for(objective_index, gate_stage_index, 2);
        }
        session.step_outer_turn(PlayerCommand::default(), 0);

        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated {
                source_slot,
                group: 21,
                authored_indices,
                ..
            } if *source_slot == gate_slot && authored_indices.as_ref() == [229, 230, 231]
        )));
        assert!(session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::Error { source_slot, .. } if *source_slot == gate_slot
        )));
        assert!(session.entities()[usize::from(gate_slot)].drawing_disabled());

        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(!session.entities()[usize::from(gate_slot)].active);
        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);

        let level_one = level_one_descriptor_fixture_path();
        let mut mismatch = CampaignSession::open(&level_one, CampaignSelection::LEVEL1)
            .expect("real Level 1 descriptor opens for the planted negative");
        let mismatch_session = mismatch.simulation_mut();
        mismatch_session
            .consume_authored_group(0, 0, 1)
            .expect("real package group 1 materializes its first objective gate");
        let gate = mismatch_session
            .world_objects()
            .authored_model32()
            .iter()
            .find(|source| source.authored_index == 99)
            .copied()
            .expect("package row 99 is a live objective gate");
        let mut mismatch_economy = mismatch_session.fixture_world_objects_mut();
        let source = mismatch_economy
            .authored_model32
            .iter_mut()
            .find(|source| source.source_entity_index == gate.source_entity_index)
            .expect("the objective gate remains in the shared arena");
        source.authored_index = u16::MAX;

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
                    } if *source_slot == gate.source_entity_index
                        && message.contains("objective-gate")
                        && message.contains("no package-authored semantic identity")
                ))
        );
    }

    #[test]
    fn cf14_level3_ballistic_death_spawns_then_reclaims_on_production_boundaries() {
        fn arm_lethal_contact(campaign: &mut CampaignSession) -> (u8, u16, u32, usize) {
            let live = &mut campaign.simulation_mut().session.state.live;
            let source = &mut live.arena.entities[245];
            assert_eq!((source.class, source.model, source.action), (2, 8, 21));
            let mut position = source.position;
            position.z = live.terrain.ground_height(position);
            source.set_position(position);
            source.set_control_flags(0);
            source.set_actual_speed(0);
            source.set_source_word_2c(0);
            source.set_life(50);
            source.set_source_upkeep_payload(100);
            source.record[102..104].copy_from_slice(&7_u16.to_le_bytes());
            (
                source.phase,
                source.entity_rng,
                live.arena.global_rng,
                live.arena.objects.model59_smoke_children().len(),
            )
        }

        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let reset_hash = campaign.state_hash();
        let (phase_before, entity_rng_before, global_rng_before, smoke_count_before) =
            arm_lethal_contact(&mut campaign);
        let next16 = |seed: u16| seed.wrapping_mul(9_377).wrapping_add(9_439);
        let next32 = |seed: u32| seed.wrapping_mul(9_377).wrapping_add(9_439);

        let first_evidence = campaign.step(PlayerCommand::default(), 0);
        let first_state_hash = campaign.state_hash();
        let first_events = campaign.events().to_vec();
        let source = &campaign.simulation().session.state.live.arena.entities[245];
        assert_eq!(source.life, -50);
        assert!(source.drawing_disabled());
        assert!(source.active, "hide is retained until the next prepass");
        assert_eq!(source.phase, phase_before.wrapping_add(1));
        assert_eq!(
            source.entity_rng,
            next16(next16(next16(entity_rng_before))),
            "grounded lethal contact consumes the exact three local draws"
        );
        assert_eq!(source.source_upkeep_word_62(), 0);
        assert_eq!(
            campaign.simulation().source_global_rng(),
            next32(next32(global_rng_before)),
            "UpdateEntities and the smoke constructor each consume one global draw"
        );
        let smoke_children = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .model59_smoke_children();
        assert_eq!(smoke_children.len(), smoke_count_before + 1);
        assert!(smoke_children.last().is_some_and(|child| child.active));

        let _ = campaign.step(PlayerCommand::default(), 0);
        let reclaimed = &campaign.simulation().session.state.live.arena.entities[245];
        assert!(!reclaimed.active);
        assert_eq!(reclaimed.class, 0);
        assert!(
            !campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .map_chains()
                .linked_entity_indices()
                .contains(&245)
        );

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);
        let _ = arm_lethal_contact(&mut campaign);
        let replay_evidence = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(replay_evidence, first_evidence);
        assert_eq!(campaign.events(), first_events.as_slice());
        assert_eq!(campaign.state_hash(), first_state_hash);

        // `SetParticleSmoke3B` advances the global stream before NewEvent.
        // When both allocation paths are exhausted, the source still hides,
        // phase-advances, and reclaims the ballistic row; only the child is
        // absent and the constructor draw remains observable.
        campaign.reset();
        let (phase_before, entity_rng_before, global_rng_before, smoke_count_before) =
            arm_lethal_contact(&mut campaign);
        {
            let economy = &mut campaign.simulation_mut().session.state.live.arena.objects;
            economy.slots.free_slots.clear();
            for _ in 0..1_000 {
                economy.decrement_replacement_cursor_after_player_contact();
            }
        }
        let _ = campaign.step(PlayerCommand::default(), 0);
        let live = &campaign.simulation().session.state.live;
        let source = &live.arena.entities[245];
        assert!(source.active && source.drawing_disabled());
        assert_eq!(source.phase, phase_before.wrapping_add(1));
        assert_eq!(source.entity_rng, next16(next16(next16(entity_rng_before))));
        assert_eq!(
            live.arena.objects.model59_smoke_children().len(),
            smoke_count_before
        );
        assert_eq!(
            live.arena.objects.global_rng,
            next32(next32(global_rng_before))
        );
        let _ = campaign.step(PlayerCommand::default(), 0);
        let source = &campaign.simulation().session.state.live.arena.entities[245];
        assert!(!source.active);
        assert_eq!(source.class, 0);
    }

    #[test]
    fn cf14_level3_countdown_fires_group_once_then_reclaims_on_production_boundary() {
        fn remove_blocking_roots(campaign: &mut CampaignSession) {
            let roots = campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .filter(|row| row.active && row.class == 5 && row.model == 3 && row.action == 31)
                .map(|row| row.index)
                .collect::<Vec<_>>();
            assert_eq!(roots.len(), 5);
            for slot in roots {
                campaign
                    .simulation_mut()
                    .session
                    .state
                    .live
                    .arena
                    .entities[usize::from(slot)]
                .disable_drawing();
            }
        }

        fn fire(campaign: &mut CampaignSession) {
            remove_blocking_roots(campaign);
            for _ in 0..17 {
                let _ = campaign.step(PlayerCommand::default(), 0);
            }
        }

        fn exhaust_source_allocator(campaign: &mut CampaignSession) {
            let session = campaign.simulation_mut();
            std::sync::Arc::make_mut(&mut session.session.baseline)
                .arena
                .objects
                .slots.free_slots
                .clear();
            let economy = &mut session.session.state.live.arena.objects;
            economy.slots.free_slots.clear();
            for row in &mut economy.castle_children {
                row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
            }
            macro_rules! make_nonreplaceable {
                ($rows:expr) => {
                    for row in &mut $rows {
                        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
                    }
                };
            }
            make_nonreplaceable!(economy.spheres);
            make_nonreplaceable!(economy.death_bursts);
            make_nonreplaceable!(economy.authored_model1);
            make_nonreplaceable!(economy.model59_smoke_children);
            make_nonreplaceable!(economy.authored_model5_water_splashes);
            make_nonreplaceable!(economy.authored_model13);
            make_nonreplaceable!(economy.authored_model6);
            make_nonreplaceable!(economy.model13_spawned_children);
            make_nonreplaceable!(economy.model17_spawned_children);
            make_nonreplaceable!(economy.model76_tail_spawns);
        }

        let package = level_three_descriptor_fixture_path();
        let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL3)
            .expect("qualified Level 3 descriptor opens");
        let reset_hash = campaign.state_hash();
        let phase_before = campaign.simulation().session.state.live.arena.entities[247].phase;
        fire(&mut campaign);

        let producer = &campaign.simulation().session.state.live.arena.entities[247];
        assert_eq!(
            producer.source_dword_10(),
            1,
            "countdown events after the fire window: {:#?}",
            campaign.events()
        );
        assert!(producer.drawing_disabled());
        assert!(producer.active);
        assert_eq!(producer.phase, phase_before.wrapping_add(17));
        let constructed = campaign
            .simulation()
            .session
            .state
            .live
            .arena
            .objects
            .authored_class14()
            .iter()
            .filter(|row| (247..=256).contains(&row.authored_index))
            .count();
        assert_eq!(constructed, 10);

        let effects = campaign
            .effects_after(
                crate::campaign::journal::EffectCursor {
                    generation: campaign.generation(),
                    next_sequence: 0,
                },
                16_384,
            )
            .expect("complete countdown journal page");
        let sound_sequence = effects
            .records
            .iter()
            .find_map(|record| match record.effect {
                crate::campaign::journal::CampaignEffect::Flight(
                    crate::FlightEvent::PrepareSound {
                        entity_index: 247,
                        player_index: -1,
                        sound_id: 41,
                        ..
                    },
                ) => Some(record.sequence),
                _ => None,
            })
            .expect("countdown sound 41");
        let activation_sequence = effects
            .records
            .iter()
            .find_map(|record| match &record.effect {
                crate::campaign::journal::CampaignEffect::Dispatch(
                    crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot: 247,
                        group: 11,
                        authored_indices,
                        ..
                    },
                ) if authored_indices.as_ref() == (247_u16..=256).collect::<Vec<_>>() => {
                    Some(record.sequence)
                }
                _ => None,
            })
            .expect("countdown group-11 activation");
        assert!(sound_sequence < activation_sequence);
        assert!(effects.records.iter().find(|record| record.sequence == sound_sequence)
            .is_some_and(|record| record.audio.is_some()),
            "the real countdown sound reaches prepared positional audio before group activation");

        let _ = campaign.step(PlayerCommand::default(), 0);
        let final_hash = campaign.state_hash();
        let final_effects = campaign
            .effects_after(
                crate::campaign::journal::EffectCursor {
                    generation: campaign.generation(),
                    next_sequence: 0,
                },
                16_384,
            )
            .expect("complete post-cleanup journal page")
            .records;
        let producer = &campaign.simulation().session.state.live.arena.entities[247];
        assert!(!producer.active);
        assert_eq!(producer.class, 0);
        assert_eq!(
            final_effects
                .iter()
                .filter(|record| matches!(
                    record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(
                        crate::FlightEvent::PrepareSound {
                            entity_index: 247,
                            sound_id: 41,
                            ..
                        }
                    )
                ))
                .count(),
            1
        );

        campaign.reset();
        assert_eq!(campaign.state_hash(), reset_hash);
        fire(&mut campaign);
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(campaign.state_hash(), final_hash);
        assert_eq!(
            campaign
                .effects_after(
                    crate::campaign::journal::EffectCursor {
                        generation: campaign.generation(),
                        next_sequence: 0,
                    },
                    16_384,
                )
                .expect("replayed countdown journal")
                .records,
            final_effects
        );

        // `sub_4A1E0(id, 1)` consumes every authored row even when NewEvent
        // cannot allocate it. Exhaust both the reconstructed reset pool and
        // the live pool after the five multipart roots have been reclaimed;
        // the countdown still sounds, journals all ten attempted rows, hides,
        // phase-advances, and reclaims on the next source boundary.
        campaign.reset();
        remove_blocking_roots(&mut campaign);
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert_eq!(
            campaign.simulation().session.state.live.arena.entities[247].source_dword_10(),
            16
        );
        {
            let live = &mut campaign.simulation_mut().session.state.live;
            for row in &mut live.arena.entities {
                if row.class == 5 && row.model == 3 {
                    row.reclaim_source_row();
                }
            }
            live.arena.entities[247].set_source_dword_10(1);
        }
        exhaust_source_allocator(&mut campaign);
        let _ = campaign.step(PlayerCommand::default(), 0);
        let producer = &campaign.simulation().session.state.live.arena.entities[247];
        assert!(producer.active && producer.drawing_disabled());
        assert_eq!(producer.phase, phase_before.wrapping_add(2));
        assert_eq!(
            campaign
                .simulation()
                .session
                .state
                .live
                .arena
                .objects
                .authored_class14()
                .iter()
                .filter(|row| (247..=256).contains(&row.authored_index))
                .count(),
            0
        );
        let exhausted_effects = campaign
            .effects_after(
                crate::campaign::journal::EffectCursor {
                    generation: campaign.generation(),
                    next_sequence: 0,
                },
                16_384,
            )
            .expect("exhausted countdown journal")
            .records;
        assert!(exhausted_effects.iter().any(|record| matches!(
            &record.effect,
            crate::campaign::journal::CampaignEffect::Dispatch(
                crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                    source_slot: 247,
                    group: 11,
                    authored_indices,
                    ..
                }
            ) if authored_indices.as_ref() == (247_u16..=256).collect::<Vec<_>>()
        )));
        let _ = campaign.step(PlayerCommand::default(), 0);
        assert!(!campaign.simulation().session.state.live.arena.entities[247].active);
    }

    #[test]
    fn level_two_imported_switch_publishes_authored_residents_into_numeric_cursor() {
        const TEST_GROUP: i16 = i16::MAX;
        let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level2-day-block32-campaign-v2");

        for (model, semantic_kind) in [
            (12_u8, crate::level_definition::CreatureKind::Builder),
            (13_u8, crate::level_definition::CreatureKind::Villager),
        ] {
            let mut campaign = CampaignSession::open(&package, CampaignSelection::LEVEL2)
                .expect("real Level 2 reset package opens");
            let session = campaign.simulation_mut();
            let player_position = session.state.position;
            let baseline_residents = session
                .world_objects()
                .house_residents()
                .iter()
                .map(|resident| resident.source_entity_index)
                .collect::<BTreeSet<_>>();
            let feature_index = session
                .session
                .state
                .live
                .mission
                .authored_features()
                .iter()
                .find(|feature| feature.index != 0 && feature.kind == 0)
                .map(|feature| feature.index)
                .expect("package retains a dormant authored table row for test data");
            assert!(
                session
                    .session
                    .state
                    .live
                    .mission
                    .authored_features()
                    .iter()
                    .all(|feature| feature.activation_group != TEST_GROUP),
                "test group is outside the source package's authored groups"
            );

            // This test row is source-language test data. The producer and
            // scheduler are the real imported class-11 model-0 switch and
            // ordinary UpdateEntities pass; this does not claim a vanilla
            // Level 2 later-group member for models 12 or 13.
            let producer_slot = {
                let live = &mut session.session.state.live;
                let producer_slot = live
                    .arena
                    .entities
                    .iter()
                    .filter(|entity| {
                        entity.active
                            && entity.class == 11
                            && entity.model == 0
                            && entity.action == 0
                            && !entity.drawing_disabled()
                    })
                    .map(|entity| entity.index)
                    .min()
                    .expect("real imported class-11/model-0 producer");

                let feature = live
                    .mission
                    .authored_features_mut()
                    .iter_mut()
                    .find(|feature| feature.index == feature_index)
                    .expect("selected dormant feature remains present");
                feature.kind = 5;
                feature.subtype = i16::from(model);
                feature.activation_group = TEST_GROUP;
                feature.tile_x = player_position.x >> 8;
                feature.tile_y = player_position.y >> 8;

                let switch = &mut live.arena.entities[usize::from(producer_slot)];
                switch.source_id = TEST_GROUP as u16;
                switch.record[30..32].copy_from_slice(&switch.source_id.to_le_bytes());
                switch.set_position(player_position);
                switch.set_source_overlap_half_extents(512, 512);
                switch.phase = 0;
                switch.record[66] = 0;
                producer_slot
            };

            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session.dispatch_events().iter().any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        pass: 0,
                        source_slot,
                        group,
                        authored_indices,
                    } if *source_slot == producer_slot
                        && *group == TEST_GROUP as u16
                        && authored_indices.as_ref() == [feature_index]
                )),
                "the numeric source switch must publish the test row"
            );

            let spawned = session
                .world_objects()
                .house_residents()
                .iter()
                .filter(|resident| {
                    !baseline_residents.contains(&resident.source_entity_index)
                        && resident.active
                        && resident.model == model
                })
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(spawned.len(), 1, "one ordinary settlement constructor");
            let resident = spawned[0];
            let resident_slot = resident.source_entity_index;
            assert!(
                resident_slot > producer_slot,
                "NewEvent birth must land in the unvisited numeric tail for this fixture"
            );
            assert_eq!(resident.semantic_kind, semantic_kind);
            let authored_max_life = u32::try_from(resident.max_life)
                .expect("constructed resident max life is positive");
            assert!(
                session.dispatch_events().iter().any(|event| matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        pass: 0,
                        source_slot,
                        kind: ArenaObjectKind::HouseResident,
                    } if *source_slot == resident_slot
                )),
                "the same UpdateEntities pass must run the new resident callback"
            );
            assert!(
                session
                    .session
                    .state
                    .live
                    .activation.consumed
                    .contains(&feature_index)
            );
            assert!(
                session
                    .session
                    .state
                    .live
                    .activation.class5
                    .contains(&feature_index)
            );

            let phase_before_following_pass = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|source| source.source_entity_index == resident_slot)
                .expect("resident remains live after its same-pass callback")
                .phase;
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session.dispatch_events().iter().any(|event| matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        source_slot,
                        kind: ArenaObjectKind::HouseResident,
                        ..
                    } if *source_slot == resident_slot
                )),
                "the following numeric pass consumes the live resident again"
            );
            let resident = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|source| source.source_entity_index == resident_slot)
                .expect("following pass retains the active resident");
            assert_eq!(resident.phase, phase_before_following_pass.wrapping_add(1));
            assert!(
                !session.dispatch_events().iter().any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        group,
                        ..
                    } if *group == TEST_GROUP as u16
                )),
                "the consumed source row cannot publish twice"
            );

            // The source keeps a free slot's generation stable. It advances
            // when NewEvent allocates that address again, not when cleanup
            // places it on the free stack.
            let generation_before_reclaim = session.world_objects().slot_generation(resident_slot);
            {
                let live = &mut session.session.state.live;
                let resident = live
                    .arena
                    .house_residents
                    .iter_mut()
                    .find(|source| source.source_entity_index == resident_slot)
                    .expect("resident source carrier");
                resident.drawing_enabled = false;
                live.arena.entities[usize::from(resident_slot)].disable_drawing();
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .world_objects()
                    .house_residents()
                    .iter()
                    .all(|source| source.source_entity_index != resident_slot),
                "the following-pass cleanup retires the hidden resident carrier"
            );
            assert_eq!(
                session.world_objects().slot_generation(resident_slot),
                generation_before_reclaim,
                "reclaim frees the address without advancing its generation"
            );

            // Probe reuse with a separate source-language test row. The
            // producer's original row stays consumed and is never republished.
            let mut reuse_feature = session
                .session
                .state
                .live
                .mission
                .authored_features()
                .iter()
                .find(|feature| feature.index != feature_index && feature.kind == 0)
                .copied()
                .expect("package retains a second dormant row for allocator reuse data");
            reuse_feature.kind = 5;
            reuse_feature.subtype = i16::from(model);
            reuse_feature.tile_x = player_position.x >> 8;
            reuse_feature.tile_y = player_position.y >> 8;
            let allocation_budget = session.world_objects().free_slot_count();
            let mut reused_slot = None;
            for _ in 0..allocation_budget {
                let live = &mut session.session.state.live;
                let slot = crate::campaign::authored_spawn::construct(
                    &mut live.arena,
                    &mut live.terrain,
                    &mut live.core.runtime,
                    reuse_feature,
                    authored_max_life,
                    None,
                )
                .expect("authored family constructor succeeds")
                .expect("ordinary source allocator has a free slot to reuse");
                if slot == resident_slot {
                    reused_slot = Some(slot);
                    break;
                }
            }
            assert_eq!(
                reused_slot,
                Some(resident_slot),
                "ordinary NewEvent allocation revisits the reclaimed address"
            );
            assert_eq!(
                session.world_objects().slot_generation(resident_slot),
                generation_before_reclaim.wrapping_add(1),
                "the generation advances on actual source-slot reuse"
            );
            assert!(
                session.world_objects().house_residents().iter().any(|resident| {
                    resident.active
                        && resident.source_entity_index == resident_slot
                        && resident.model == model
                        && resident.max_life == authored_max_life.cast_signed()
                }),
                "the reused address carries the newly constructed family resident"
            );
        }
    }

    #[test]
    fn campaign_world_sprite_admission_tracks_source_range_and_near_plane() {
        let package = super::super::tests::level_two_fixture_path();
        let mut session = NativeWorld::inspect_level2(package)
            .unwrap()
            .level2_reset_session()
            .unwrap();
        let sprite = session
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|row| row.logical_height > 0)
            .expect("real package sprite");
        let slot = sprite.entity_index;
        session.session.state.live.core.state.position.x = sprite.position.x;
        session.session.state.live.core.state.position.y = sprite.position.y.wrapping_add(1024);
        let baseline = session.campaign_state_hash();
        assert!(
            session
                .campaign_visible_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == slot),
            "nearby forward sprite is drawn"
        );
        assert_eq!(
            session.campaign_state_hash(),
            baseline,
            "polling is observational"
        );
        assert!(
            session
                .campaign_visible_entity_presentations(1024)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != slot),
            "the same sprite behind the camera is omitted"
        );
        session.session.state.live.core.state.position.y = sprite.position.y.wrapping_add(5120);
        assert!(
            session
                .campaign_visible_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != slot),
            "source cutoff equality rejects"
        );
        session.session.state.live.core.state.position.y = sprite.position.y.wrapping_add(5119);
        assert!(
            session
                .campaign_visible_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == slot),
            "just inside source cutoff is admitted"
        );
        session.session.state.live.core.state.position.y = sprite.position.y.wrapping_add(64);
        assert!(
            session
                .campaign_visible_entity_presentations(0)
                .unwrap()
                .iter()
                .all(|row| row.entity_index != slot),
            "near plane equality rejects"
        );
        assert!(
            session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == slot),
            "culling does not delete or hide the live entity"
        );
    }

    #[test]
    fn level_two_player_death_marker_failure_commits_contact_tail_and_retries_action2() {
        let package = super::super::tests::level_two_fixture_path();
        let mut session = NativeWorld::inspect_level2(package)
            .expect("qualified Level 2 package")
            .level2_reset_session()
            .expect("Level 2 marker-failure session");
        let initial_hud = session.day_hud().expect("living player's HUD");
        assert_ne!(initial_hud.left.holder_entity_index, 0);
        assert_ne!(initial_hud.right.holder_entity_index, 0);
        let player_entity_index = session.state.entity_index;
        let player_index = usize::from(player_entity_index);
        let parameter_relation = session.arena.entities[player_index]
            .parameter_relation
            .expect("player collision parameter");
        let collision_offset = i16::from_le_bytes(
            session.session.definition.presentation.entity_parameters
                [usize::from(parameter_relation)][12..14]
                .try_into()
                .unwrap(),
        );
        let mut position = session.state.position;
        position.z = session
            .terrain
            .ground_height(position)
            .wrapping_add(collision_offset);
        session.state.position = position;
        session
            .set_entity_position(player_entity_index, position)
            .expect("player map projection");
        session.arena.entities[player_index].set_source_action(2);
        session.arena.entities[player_index].set_source_word_2c(0);

        // Force both NewEvent paths to fail. The source tail is deliberately
        // not transactional: notification/holder/control writes commit and
        // action 2 retries on the next visit.
        std::sync::Arc::make_mut(&mut session.session.baseline)
            .arena
            .slots.free_slots
            .clear();
        session.arena.slots.free_slots.clear();
        session.arena.replacement_cursor_exclusions.clear();
        session.arena.castle_children.clear();
        session.arena.spheres.clear();
        session.arena.death_bursts.clear();
        session.arena.authored_model1.clear();
        session.arena.model59_smoke_children.clear();
        session.arena.authored_model5_water_splashes.clear();
        session.arena.authored_model13.clear();
        session.arena.authored_model6.clear();
        session.arena.model13_spawned_children.clear();
        session.arena.model17_spawned_children.clear();
        session.arena.model76_tail_spawns.clear();
        let sphere_relations = session
            .arena
            .spheres
            .iter()
            .map(|sphere| sphere.player_entity_index)
            .collect::<Vec<_>>();

        let burst_event_start = session.arena.events().len();
        let lists = area_damage::capture_effect_lists(&mut session.session.state.live.arena, None);
        session
            .step_player_dying_action(0, player_entity_index, position, lists.mana_chain())
            .unwrap();
        assert_eq!(session.arena.entities[player_index].action, 2);
        let released_hud = session.day_hud().expect("released holders remain readable");
        assert_eq!(released_hud.left.holder_entity_index, 0);
        assert_eq!(released_hud.right.holder_entity_index, 0);
        assert_eq!(released_hud.left.raw_spell_selector, -1);
        assert_eq!(released_hud.right.raw_spell_selector, -1);
        assert!(!released_hud.left.draw_admitted);
        assert!(!released_hud.right.draw_admitted);
        assert_ne!(
            session.arena.entities[player_index].control_flags & 0x20,
            0
        );
        assert!(session.arena.player_death_markers.is_empty());
        assert!(!session.arena.events()[burst_event_start..].iter().any(|event| matches!(event,
            EconomyEvent::DeathBurstSpawned { parent_entity_index, .. }
                if *parent_entity_index == player_entity_index)));
        let notice = session.player_lifecycle_notifications.entries()[usize::from(session.state.player_color_index)];
        assert_eq!((notice.kind, notice.source_owner, notice.state, notice.remaining_frames),
            (Some(creatures::player_lifecycle::notifications::PlayerLifeNoticeKind::Died), player_entity_index, 1, 100));
        assert_eq!(
            session
                .arena
                .spheres
                .iter()
                .map(|sphere| sphere.player_entity_index)
                .collect::<Vec<_>>(),
            sphere_relations
        );

        let lists = area_damage::capture_effect_lists(&mut session.session.state.live.arena, None);
        session
            .step_player_dying_action(0, player_entity_index, position, lists.mana_chain())
            .unwrap();
        assert_eq!(session.arena.entities[player_index].action, 2);
        assert!(session.arena.player_death_markers.is_empty());
        let notice = session.player_lifecycle_notifications.entries()[usize::from(session.state.player_color_index)];
        assert_eq!((notice.kind, notice.source_owner, notice.state, notice.remaining_frames),
            (Some(creatures::player_lifecycle::notifications::PlayerLifeNoticeKind::Died), player_entity_index, 1, 100));
    }
