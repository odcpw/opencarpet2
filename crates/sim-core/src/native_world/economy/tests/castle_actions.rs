use super::*;

#[test]
fn final_castle_loss_hook_precedes_link_and_root_cleanup() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("Level 2 package");
    let mut session = inspection.level2_reset_session().expect("Level 2 session");
    let owner = inspection.players()[0].entity_index;
    let root = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), owner)
        .unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(root).unwrap();
        castle.action = 6;
        castle.life = -1;
        castle.timer = 3;
        castle.source_word_2e = 7;
        castle.source_word_30 = 3;
    }
    let reset_free_slots = session
        .session
        .baseline
        .arena
        .objects
        .slots
        .free_slots
        .clone();
    let live = &mut session.session.state.live;
    let mut visited = false;
    assert!(live.arena.objects.step_castle_action_with_final_loss(
        root,
        &mut live.terrain,
        &reset_free_slots,
        &mut |economy, castle| {
            visited = true;
            assert_eq!(castle.level, 0);
            assert!(castle.active);
            assert_eq!((castle.action, castle.life, castle.max_life), (6, -1, CASTLE_STAGE_ONE_LIFE));
            assert_eq!((castle.timer, castle.source_word_2e, castle.source_word_30), (3, 7, 3));
            assert_eq!(economy.castle_for_owner(owner).unwrap().source_entity_index, root);
            assert!(economy.castle_at(root).is_some());
            assert!(!economy.events().iter().any(|event| matches!(event, EconomyEvent::CastleStageDestroyed { source_entity_index, .. } if *source_entity_index == root)));
        },
    ));
    assert!(visited);
    assert!(live.arena.objects.castle_for_owner(owner).is_none());
    assert!(live.arena.objects.castle_at(root).is_none());
    let retired = live.arena.objects.castle_entry(root).unwrap();
    assert_eq!(
        (retired.action, retired.life, retired.max_life),
        (4, -1, CASTLE_STAGE_ONE_LIFE)
    );
    assert_eq!(
        (
            retired.timer,
            retired.source_word_2e,
            retired.source_word_30
        ),
        (5, 0, 5)
    );
    assert!(live.arena.objects.events().iter().any(|event| matches!(event, EconomyEvent::CastleStageDestroyed { source_entity_index, next_level: 0, .. } if *source_entity_index == root)));
}

#[test]
fn castle_mana_credit_uses_source_player_relation_and_action4_timing() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("Level 2 package");
    let mut session = inspection.level2_reset_session().expect("Level 2 session");
    let owners = [
        inspection.players()[0].entity_index,
        inspection.players()[1].entity_index,
    ];
    let first = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), owners[0])
        .unwrap();
    let second = session
        .fixture_world_objects_mut()
        .build_castle(
            Position {
                x: 0x5000,
                y: 0x5000,
                z: 0,
            },
            owners[1],
        )
        .unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(first).unwrap();
        castle.mana = 1500;
        castle.action = 5;
        castle.build_state = 4;
        castle.player_entity_index = 0;
        let castle = economy.castle_at_mut(second).unwrap();
        castle.mana = 2400;
        castle.player_entity_index = owners[1];
        economy.refresh_owner_mana_rows();
    }
    let rows = session
        .world_objects()
        .owner_mana_rows
        .iter()
        .filter(|row| row.source_entity_index == first || row.source_entity_index == second)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .find(|row| row.source_entity_index == first)
            .unwrap()
            .player_entity_index,
        0
    );
    assert_eq!(
        rows.iter()
            .find(|row| row.source_entity_index == second)
            .unwrap()
            .player_entity_index,
        owners[1]
    );
    let projected = owner_max_mana_projection(&BTreeMap::new(), &rows);
    assert_eq!(projected.get(&owners[0]), None);
    assert_eq!(projected.get(&owners[1]), Some(&2400));
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(first).unwrap();
        castle.action = 4;
        castle.timer = 1;
        castle.control_flags |= 0x0010_0000;
        castle.position.z = 12345;
        castle.source_word_80 = owners[0];
        castle.source_word_7c = 10;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(first));
    let held = session.world_objects().castle_at(first).unwrap();
    assert_eq!((held.action, held.timer, held.position.z), (4, 1, 12345));
    assert_eq!((held.source_word_80, held.source_word_7c), (owners[0], 10));
    assert_eq!(held.player_entity_index, 0);
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(first).unwrap();
        castle.control_flags &= !0x0010_0000;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(first));
    let released = session.world_objects().castle_at(first).unwrap();
    assert_eq!(
        (
            released.action,
            released.timer,
            released.build_state,
            released.position.z
        ),
        (5, 0, 3, 12345)
    );
    assert_eq!(
        (released.source_word_80, released.source_word_7c),
        (owners[0], 10)
    );
    // A later ordinary action-4 visit performs the source mana relation write.
    session.fixture_world_objects_mut().castle_at_mut(first).unwrap().action = 4;
    assert!(session.fixture_world_objects_mut().step_castle_action(first));
    assert_eq!(
        session
            .world_objects()
            .castle_at(first)
            .unwrap()
            .player_entity_index,
        owners[0]
    );
    session.fixture_world_objects_mut().refresh_owner_mana_rows();
    let rows = session
        .world_objects()
        .owner_mana_rows
        .iter()
        .filter(|row| row.source_entity_index == first || row.source_entity_index == second)
        .copied()
        .collect::<Vec<_>>();
    let projected = owner_max_mana_projection(&BTreeMap::new(), &rows);
    assert_eq!(projected.get(&owners[0]), Some(&1500));
    assert_eq!(projected.get(&owners[1]), Some(&2400));
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(second).unwrap();
        castle.player_entity_index = 0;
        castle.life = -1;
        castle.action = 4;
        castle.timer = 0;
        castle.source_word_80 = owners[1];
        castle.source_word_7c = 10;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(second));
    let lethal = session.world_objects().castle_at(second).unwrap();
    assert_eq!(lethal.action, 6);
    assert_eq!(
        lethal.player_entity_index, owners[1],
        "lethal action-4 exit still writes the source relation"
    );
    assert_eq!(
        (lethal.source_word_80, lethal.source_word_7c),
        (owners[1], 10),
        "lethal damage precedes upgrade mailbox consumption"
    );
}

#[test]
fn ordinary_level_23_rival_last_castle_loss_removes_only_its_real_holder() {
    let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
        || castle_owner_package("creatures-20261104-integration/current-owner-package/level23"),
        PathBuf::from,
    );
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
    )
    .expect("ordinary Level 23 owner package");
    let owner = 425;
    let other_owner = 451;
    let root_slot = 450;
    let holder_slot = 428;
    let other_holder = 454;
    let players = &campaign.simulation().shared_spells().players;
    assert_eq!(
        players
            .iter()
            .find(|p| p.entity_index == owner)
            .unwrap()
            .enabled_spell_holders[2],
        holder_slot
    );
    assert_eq!(
        players
            .iter()
            .find(|p| p.entity_index == other_owner)
            .unwrap()
            .enabled_spell_holders[2],
        other_holder
    );
    let holder = campaign
        .simulation()
        .shared_spells()
        .pickup(holder_slot)
        .expect("real rival Castle holder");
    assert!(
        holder.active
            && holder.class == 15
            && holder.model == 2
            && holder.source_spell_parent_entity_index() == owner
    );
    let holder_generation = campaign.simulation().world_objects().slot_generation(holder_slot);
    assert_eq!(
        campaign
            .simulation()
            .world_objects()
            .castle_for_owner(owner)
            .unwrap()
            .source_entity_index,
        root_slot
    );
    let mut root_trace = Vec::new();
    for turn in 0..16 {
        let simulation = campaign.simulation();
        let root = simulation.world_objects().castle_at(root_slot).map(|root| {
            (
                root.action,
                root.build_state,
                root.source_word_2e,
                root.phase,
                root.control_flags,
                root.level,
                root.mana,
                root.construction_slot,
            )
        });
        let children = simulation
            .world_objects()
            .castle_children()
            .iter()
            .filter(|child| child.parent_entity_index == root_slot)
            .map(|child| {
                (
                    child.source_entity_index,
                    child.model,
                    child.action,
                    child.active,
                    child.control_flags,
                    child.life,
                )
            })
            .collect::<Vec<_>>();
        let receipts = simulation
            .dispatch_events()
            .iter()
            .filter(|event| {
                matches!(event,
                    Mc2DispatchEvent::Castle { source_slot, .. } if *source_slot == root_slot
                ) || matches!(event, Mc2DispatchEvent::Error { .. })
            })
            .cloned()
            .collect::<Vec<_>>();
        root_trace.push((
            turn,
            root,
            children,
            receipts,
            simulation.world_objects().free_slot_count(),
        ));
        if campaign
            .simulation()
            .world_objects()
            .castle_at(root_slot)
            .is_some_and(|root| root.action == 4)
        {
            break;
        }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert_eq!(
        campaign
            .simulation()
            .world_objects()
            .castle_at(root_slot)
            .unwrap()
            .action,
        4,
        "actual imported Castle must reach action4; source trace: {root_trace:#?}"
    );
    let defender = wait_for_real_castle_defender(&mut campaign, root_slot);
    assert!(
        campaign
            .simulation_mut()
            .fixture_world_objects_mut()
            .submit_damage(root_slot, i32::MAX, 424)
    );
    for _ in 0..16 {
        campaign.step(PlayerCommand::default(), 0);
        if campaign
            .simulation()
            .world_objects()
            .castle_for_owner(owner)
            .is_none()
        {
            break;
        }
    }
    let simulation = campaign.simulation();
    assert!(simulation.world_objects().castle_for_owner(owner).is_none());
    assert!(simulation.world_objects().castle_for_owner(other_owner).is_some());
    let players = &simulation.shared_spells().players;
    assert_eq!(
        players
            .iter()
            .find(|p| p.entity_index == owner)
            .unwrap()
            .enabled_spell_holders[2],
        0
    );
    assert_eq!(
        players
            .iter()
            .find(|p| p.entity_index == other_owner)
            .unwrap()
            .enabled_spell_holders[2],
        other_holder
    );
    assert!(simulation.shared_spells().pickup(holder_slot).is_none_or(
        |holder| !holder.active || holder.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
    ));
    assert!(simulation.shared_spells().pickup(other_holder).is_some_and(
        |holder| holder.active && holder.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
    ));
    assert_final_castle_defender_hidden(&campaign, root_slot, defender);
    campaign.step(PlayerCommand::default(), 0);
    let simulation = campaign.simulation();
    assert!(
        simulation
            .world_objects()
            .free_source_slots()
            .contains(&holder_slot)
            || simulation.world_objects().slot_generation(holder_slot) != holder_generation,
        "the hidden holder must cross the next source reclaim boundary"
    );
    assert!(
        simulation
            .world_objects()
            .free_source_slots()
            .contains(&defender.0)
            || simulation.world_objects().slot_generation(defender.0) != defender.1,
        "the hidden collector must cross its next source reclaim boundary"
    );

    // Check both the generation-bound relation and the AI's actual A4
    // carrier, whose family-2 entry is consumed by sub_146c0 decisions.
    // Keep the other rival as a positive control and run ordinary source
    // visits; no holder, Castle, target or AI outcome is injected.
    let live = &simulation.session.state.live;
    let owner_handle = live
        .arena
        .handle(owner)
        .expect("source22 rival remains live");
    let other_handle = live
        .arena
        .handle(other_owner)
        .expect("other rival remains live");
    let player = live
        .core
        .players
        .iter()
        .find(|player| player.entity_index == owner)
        .unwrap();
    let other_player = live
        .core
        .players
        .iter()
        .find(|player| player.entity_index == other_owner)
        .unwrap();
    assert!(
        live.rival_wizards
            .bound_live_holder(owner_handle, player, &live.arena, 2)
            .is_none(),
        "the affected rival's real family-2 lookup must reject the removed holder"
    );
    assert_eq!(
        live.rival_wizards
            .bound_live_holder(other_handle, other_player, &live.arena, 2)
            .map(|holder| holder.source_slot),
        Some(other_holder),
        "the unrelated rival retains its real family-2 lookup"
    );
    let owner_ai = live
        .rival_wizards
        .get(owner_handle)
        .unwrap()
        .common_upkeep(0);
    let other_ai = live
        .rival_wizards
        .get(other_handle)
        .unwrap()
        .common_upkeep(0);
    assert_eq!(
        (
            owner_ai.castle_entity_index,
            owner_ai.spell_holder_indices[2]
        ),
        (0, 0)
    );
    assert_eq!(
        (
            other_ai.castle_entity_index,
            other_ai.spell_holder_indices[2]
        ),
        (476, other_holder)
    );
    let mut saw_owner_visit = false;
    for _ in 0..8 {
        campaign.step(PlayerCommand::default(), 0);
        let simulation = campaign.simulation();
        assert!(
            simulation
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        for trace in simulation
            .nyphur_dispatch_traces()
            .iter()
            .filter(|trace| trace.source_slot == owner)
        {
            saw_owner_visit = true;
            assert_ne!(
                trace.state_byte, 3,
                "feature4 must not enter the no-Castle rebuild mode after removing the holder"
            );
            assert!(
                trace.calls.iter().any(|call| matches!(call,
                crate::native_world::creatures::rival_wizards::RivalWizardDispatchCall::Sub12e70)),
                "the ordinary AI visit must execute the decision tail"
            );
        }
        let live = &simulation.session.state.live;
        assert_eq!(live.arena.handle(owner), Some(owner_handle));
        let player = live
            .core
            .players
            .iter()
            .find(|player| player.entity_index == owner)
            .unwrap();
        assert_eq!(player.enabled_spell_holders[2], 0);
        assert!(
            live.rival_wizards
                .bound_live_holder(owner_handle, player, &live.arena, 2)
                .is_none()
        );
        assert!(live.arena.objects.castle_for_owner(owner).is_none());
        let owner_ai = live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .common_upkeep(0);
        assert_eq!(
            (
                owner_ai.castle_entity_index,
                owner_ai.spell_holder_indices[2]
            ),
            (0, 0),
            "ordinary AI visits must not reconstruct the lost Castle relation or holder"
        );
    }
    assert!(
        saw_owner_visit,
        "the affected real rival must reach its ordinary AI consumer"
    );
}

#[test]
fn ordinary_level_5_rival_last_castle_loss_preserves_holder_without_feature4() {
    let package =
        castle_owner_package("dragon-bee-20261105-integration/level5-owner-current/level5");
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::ordinary(5).unwrap(),
    )
    .expect("ordinary Level 5 owner package");
    let owner = 266;
    let root_slot = 271;
    let holder_slot = 269;
    let player = campaign
        .simulation()
        .shared_spells()
        .players
        .iter()
        .find(|p| p.entity_index == owner)
        .unwrap();
    assert_eq!(player.enabled_spell_holders[2], holder_slot);
    assert!(
        campaign
            .simulation()
            .shared_spells()
            .pickup(holder_slot)
            .is_some_and(|holder| holder.active
                && holder.model == 2
                && holder.source_spell_parent_entity_index() == owner)
    );
    assert_eq!(
        campaign
            .simulation()
            .world_objects()
            .castle_for_owner(owner)
            .unwrap()
            .source_entity_index,
        root_slot
    );
    for _ in 0..128 {
        if campaign
            .simulation()
            .world_objects()
            .castle_at(root_slot)
            .is_some_and(|root| root.action == 4)
        {
            break;
        }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert_eq!(
        campaign
            .simulation()
            .world_objects()
            .castle_at(root_slot)
            .unwrap()
            .action,
        4
    );
    let defender = wait_for_real_castle_defender(&mut campaign, root_slot);
    let old_root = campaign
        .simulation()
        .source_arena()
        .handle(root_slot)
        .expect("imported root generation");
    let controllers = campaign
        .simulation()
        .world_objects()
        .castle_at(root_slot)
        .unwrap()
        .controller_chain_slots
        .iter()
        .copied()
        .filter(|slot| *slot != 0)
        .map(|slot| (slot, campaign.simulation().world_objects().slot_generation(slot)))
        .collect::<Vec<_>>();
    eprintln!("real old Castle controller count: {}", controllers.len());
    let holder = campaign
        .simulation()
        .shared_spells()
        .pickup(holder_slot)
        .unwrap();
    assert!(holder.max_mana > 0);
    // Destruction reprices the retained holder from stage one to stage zero,
    // so a value just below the old price would not prove the later gate.
    let below_capacity = 0_i32;
    let owner_handle = campaign.simulation().source_arena().handle(owner).unwrap();
    {
        // This existing refusal control starts with an explicitly depleted
        // Castle as well as zero source base/current mana. Otherwise the
        // real destruction sphere retains its 5,000 owned mana and the new
        // source census correctly makes the 1,000-price holder affordable.
        let live = &mut campaign.simulation_mut().session.state.live;
        live.arena.objects.castle_at_mut(root_slot).unwrap().mana = 0;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(owner, below_capacity);
        let actor = &mut live.arena.entities[usize::from(owner)];
        actor.max_mana = below_capacity;
        actor.record[144..148].copy_from_slice(&below_capacity.to_le_bytes());
        actor.set_mana(0);
        actor.set_mana_regen(0);
        let actor = actor.clone();
        assert!(
            live.rival_wizards
                .get_mut(owner_handle)
                .unwrap()
                .sync_support_parent_resources(&actor, false)
        );
    }
    assert!(
        campaign
            .simulation_mut()
            .fixture_world_objects_mut()
            .submit_damage(root_slot, i32::MAX, 265)
    );
    for _ in 0..16 {
        campaign.step(PlayerCommand::default(), 0);
        if campaign
            .simulation()
            .world_objects()
            .castle_for_owner(owner)
            .is_none()
        {
            break;
        }
    }
    let simulation = campaign.simulation();
    assert!(simulation.world_objects().castle_for_owner(owner).is_none());
    assert_eq!(
        simulation
            .shared_spells()
            .players
            .iter()
            .find(|p| p.entity_index == owner)
            .unwrap()
            .enabled_spell_holders[2],
        holder_slot
    );
    assert!(simulation.shared_spells().pickup(holder_slot).is_some_and(
        |holder| holder.active && holder.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
    ));
    assert_final_castle_defender_hidden(&campaign, root_slot, defender);
    // The old generation must cross the normal following-pass reclaim before
    // the rival is allowed the resources to select a replacement site.
    campaign.step(PlayerCommand::default(), 0);
    assert_ne!(
        campaign.simulation().source_arena().handle(root_slot),
        Some(old_root),
        "the destroyed root must reach its next source reclaim boundary"
    );
    assert!(
        campaign
            .simulation()
            .world_objects()
            .free_source_slots()
            .contains(&defender.0)
            || campaign.simulation().world_objects().slot_generation(defender.0) != defender.1,
        "the old collector must be reclaimed before the normal rebuild"
    );
    for (slot, generation) in controllers {
        assert!(
            campaign
                .simulation()
                .world_objects()
                .free_source_slots()
                .contains(&slot)
                || campaign.simulation().world_objects().slot_generation(slot) != generation,
            "the retired controller must cross its source reclaim boundary"
        );
    }
    assert!(
        campaign
            .simulation()
            .world_objects()
            .castle_for_owner(owner)
            .is_none()
    );
    let mut saw_below_gate_visit = false;
    for _ in 0..8 {
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        for trace in sim
            .nyphur_dispatch_traces()
            .iter()
            .filter(|trace| trace.source_slot == owner)
        {
            saw_below_gate_visit = true;
            let live = &sim.session.state.live;
            let ai = live
                .rival_wizards
                .get(owner_handle)
                .unwrap()
                .common_upkeep(0);
            let actor = &live.arena.entities[usize::from(owner)];
            let current_holder = &live.arena.entities[usize::from(holder_slot)];
            assert_eq!(
                ai.max_mana, actor.max_mana,
                "the decision must use the same capacity as the real actor"
            );
            assert!(
                ai.max_mana < current_holder.max_mana,
                "below-capacity premise: AI {} vs current holder {}",
                ai.max_mana,
                current_holder.max_mana
            );
            assert_ne!(
                trace.state_byte, 3,
                "insufficient capacity cannot enter rebuild mode"
            );
            assert!(trace.calls.iter().any(|call| matches!(
                call,
                crate::native_world::creatures::rival_wizards::RivalWizardDispatchCall::Sub12e70
            )));
            assert_ne!(
                live.rival_wizards
                    .get(owner_handle)
                    .unwrap()
                    .state_byte(),
                3,
                "the actual selector must reject the retained holder below its capacity gate"
            );
        }
    }
    assert!(
        saw_below_gate_visit,
        "the owner must reach the actual below-capacity decision"
    );

    {
        // Declare learned tier two in the real player's source progression;
        // the retained physical holder remains at tier zero until mode3
        // invokes the ordinary source SetSpell path.
        let live = &mut campaign.simulation_mut().session.state.live;
        let player = live
            .shared_spells
            .players
            .iter_mut()
            .find(|player| player.entity_index == owner)
            .unwrap();
        let runtime =
            SPELL_TIER_THRESHOLDS[2][2].wrapping_sub(player.persistent_spell_experience[2]);
        player.runtime_spell_experience[2] = runtime;
        player.spell_unlocked_levels[2] = 2;
        player.record[172..176].copy_from_slice(&runtime.to_le_bytes());
        player.record[504] = 2;
        let player = player.clone();
        live.core
            .players
            .iter_mut()
            .find(|row| row.entity_index == owner)
            .unwrap()
            .sync_spell_progression_family_from(&player, 2);
        assert_eq!(
            live.arena.entities[usize::from(holder_slot)].level_gate,
            0
        );
    }
    {
        // Declared resource prerequisite, not earned mana: provide a normal
        // 20,000 capacity and balance so the actual holder's 1,000/4,000
        // source gates can run without inventing a decision or Castle.
        let live = &mut campaign.simulation_mut().session.state.live;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(owner, 20_000);
        let actor = &mut live.arena.entities[usize::from(owner)];
        actor.max_mana = 20_000;
        actor.record[144..148].copy_from_slice(&20_000_i32.to_le_bytes());
        actor.set_mana(20_000);
        actor.set_mana_regen(0);
        let actor = actor.clone();
        assert!(
            live.rival_wizards
                .get_mut(owner_handle)
                .unwrap()
                .sync_support_parent_resources(&actor, false)
        );
    }
    let mut saw_selection = false;
    for _ in 0..64 {
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let live = &sim.session.state.live;
        if live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .state_byte()
            == 3
        {
            let ai = live
                .rival_wizards
                .get(owner_handle)
                .unwrap()
                .common_upkeep(0);
            let player = live
                .core
                .players
                .iter()
                .find(|player| player.entity_index == owner)
                .unwrap();
            assert_eq!(
                (player.spell_unlocked_levels[2], ai.spell_levels[2]),
                (2, 2),
                "the real selector must retain declared player progression through the roster"
            );
            assert!(
                ai.mana >= 8_000 && ai.max_mana >= 8_000,
                "the tier2 no-Castle gate must have its actual owner mana and capacity"
            );
            saw_selection = true;
            break;
        }
    }
    assert!(
        saw_selection,
        "the real no-Castle selector must choose mode3 after its gate passes"
    );

    // Control the rival's travel to the AI-selected axis after, and only
    // after, the real selector chose it. The mode3 distance gate and seed
    // constructor still execute through ordinary scheduled visits.
    let selected = &campaign.simulation().entities()[usize::from(owner)].record;
    let x = u16::from_le_bytes([selected[158], selected[159]]);
    let y = u16::from_le_bytes([selected[160], selected[161]]);
    let site = Position {
        x,
        y,
        z: i16::from_le_bytes([selected[162], selected[163]]),
    };
    let (expected_root, expected_anchor) = {
        let live = &campaign.simulation().session.state.live;
        let footprint = live
            .arena
            .objects
            .castle_stage_footprints
            .get(&1)
            .expect("ordinary map has the source Castle footprint");
        castle_root_positions(&live.terrain, footprint, site)
    };
    let initial_holder_tier = campaign.simulation().entities()[usize::from(holder_slot)].level_gate;
    assert_eq!(
        campaign.simulation().entities()[usize::from(holder_slot)].active_value,
        0,
        "this control exercises cold SetSpell rather than the active queued-tier branch"
    );
    assert_eq!(
        &campaign.simulation().entities()[usize::from(holder_slot)].record[50..52],
        &[0, 0],
        "the real source word2E must also be cold before the next mode3 visit"
    );
    campaign
        .simulation_mut()
        .set_entity_position(owner, site)
        .unwrap();
    let mut saw_mode3 = false;
    let mut seed = None;
    let mut mana_before_seed = None;
    for _ in 0..32 {
        let before = campaign
            .simulation()
            .session
            .state
            .live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .common_upkeep(0)
            .mana;
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        saw_mode3 |= sim
            .nyphur_dispatch_traces()
            .iter()
            .any(|trace| trace.source_slot == owner && trace.state_byte == 3);
        if let Some(root) = sim.world_objects().castle_for_owner(owner) {
            seed = Some(*root);
            mana_before_seed = Some(before);
            break;
        }
    }
    let seed = seed.expect("the real mode3 decision must create its owned Castle seed");
    assert!(saw_mode3);
    assert_eq!(
        (
            seed.source_class,
            seed.source_model,
            seed.owner_entity_index
        ),
        (3, 2, owner)
    );
    assert_eq!(
        seed.position, expected_root,
        "the selected site uses source terrain placement"
    );
    assert_eq!(
        seed.anchor_position, expected_anchor,
        "construction uses the source perimeter anchor"
    );
    let sim = campaign.simulation();
    let live = &sim.session.state.live;
    let ai = live
        .rival_wizards
        .get(owner_handle)
        .unwrap()
        .common_upkeep(0);
    assert_eq!(
        ai.castle_entity_index, seed.source_entity_index,
        "the actual AI state must see the new root by its same-visit tail"
    );
    assert_eq!(
        ai.spell_enabled[2], 0,
        "the source no-Castle seed sets no spell cooldown"
    );
    assert_eq!(
        Some(ai.mana),
        mana_before_seed,
        "the source direct seed does not charge mana"
    );
    assert_eq!(
        live.core
            .players
            .iter()
            .find(|player| player.entity_index == owner)
            .unwrap()
            .enabled_spell_holders[2],
        holder_slot
    );
    let raw_holder = &live.arena.entities[usize::from(holder_slot)];
    let shared_holder = live.shared_spells.pickup(holder_slot).unwrap();
    let expected_profile = live
        .source_spell_profile(2, 2, owner)
        .expect("real owner tier2 profile for the current Castle stage");
    eprintln!(
        "real rival Castle holder tier: {initial_holder_tier} -> {}; AI learned tier {}, root level {} action {}",
        raw_holder.level_gate, ai.spell_levels[2], seed.level, seed.action
    );
    assert_eq!(
        (initial_holder_tier, raw_holder.level_gate),
        (0, 2),
        "mode3 must apply the real learned tier to the retained physical holder"
    );
    assert_eq!(
        raw_holder.level_gate, ai.spell_levels[2],
        "actual mode3 SetSpell applies the source-selected tier"
    );
    assert_eq!(
        (raw_holder.max_mana, raw_holder.mana, raw_holder.mana_regen),
        (
            expected_profile.max_mana,
            expected_profile.mana,
            expected_profile.mana_regen
        ),
        "the current physical tier must carry the current Castle-stage price"
    );
    assert_eq!(
        (
            shared_holder.level_gate,
            shared_holder.max_mana,
            shared_holder.mana,
            shared_holder.mana_regen
        ),
        (
            raw_holder.level_gate,
            raw_holder.max_mana,
            raw_holder.mana,
            raw_holder.mana_regen
        ),
        "the following Castle holder callback must consume the authoritative SetSpell profile"
    );
    assert_eq!(
        &shared_holder.record[48..54],
        &raw_holder.record[48..54],
        "queued tier, active word and activation duration must be published together"
    );
    assert_eq!(
        shared_holder.active_value, 0,
        "the direct seed does not activate the player Castle projectile holder"
    );
    let initial_holder_phase = shared_holder.phase;
    let seed_handle = live
        .arena
        .handle(seed.source_entity_index)
        .expect("new source root is live");
    let mut built = false;
    let mut saw_following_holder_visit = false;
    let mut construction_child = None;
    let mut before_completion = None;
    for _ in 0..2048 {
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        assert_eq!(
            sim.source_arena().handle(seed.source_entity_index),
            Some(seed_handle)
        );
        let live = &sim.session.state.live;
        let raw = &live.arena.entities[usize::from(holder_slot)];
        let shared = live.shared_spells.pickup(holder_slot).unwrap();
        assert_eq!(
            (
                raw.phase,
                raw.active_value,
                &raw.record[48..54],
                &raw.record[58..60]
            ),
            (
                shared.phase,
                shared.active_value,
                &shared.record[48..54],
                &shared.record[58..60]
            ),
            "following actual holder visits must preserve phase, active word, queued tier and timer"
        );
        saw_following_holder_visit |= shared.phase != initial_holder_phase;
        if let Some(root) = sim.world_objects().castle_for_owner(owner) {
            if root.level == 1 && root.action == 5 && before_completion.is_none() {
                before_completion = Some(campaign.clone());
            }
            if root.construction_slot != 0
                && construction_child.is_none()
                && let Some(child) = sim.world_objects().castle_children().iter().find(|child| {
                    child.source_entity_index == root.construction_slot && child.active
                })
            {
                assert_eq!(
                    (
                        child.model,
                        child.parent_entity_index,
                        child.owner_entity_index
                    ),
                    (42, root.source_entity_index, owner)
                );
                construction_child = sim.source_arena().handle(root.construction_slot);
            }
            if root.level >= 1 && root.action == 4 {
                built = true;
            }
        }
        if built && saw_following_holder_visit {
            break;
        }
    }
    assert!(
        built,
        "the actual seed must finish construction and reach Castle action4"
    );
    assert!(
        saw_following_holder_visit,
        "the retained holder must reach a following source visit"
    );
    let construction_child =
        construction_child.expect("the rebuilt Castle must create a real construction child");
    if campaign
        .simulation()
        .source_arena()
        .handle(construction_child.source_slot)
        == Some(construction_child)
    {
        eprintln!(
            "first-stage construction child before following reclaim: {:?}",
            campaign
                .simulation()
                .world_objects()
                .castle_children()
                .iter()
                .find(|row| row.source_entity_index == construction_child.source_slot)
                .map(|row| (
                    row.model,
                    row.action,
                    row.active,
                    row.control_flags,
                    row.source_byte_3e
                ))
        );
    }
    for _ in 0..16 {
        if campaign
            .simulation()
            .source_arena()
            .handle(construction_child.source_slot)
            != Some(construction_child)
        {
            break;
        }
        campaign.step(PlayerCommand::default(), 0);
        if campaign
            .simulation()
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
        {
            let sim = campaign.simulation();
            let arena = &sim.session.state.live.arena;
            let occupants = sim
                .world_objects()
                .castle_children()
                .iter()
                .filter(|child| child.active && (child.source_class, child.model) == (3, 3))
                .map(|child| {
                    let slot = child.source_entity_index;
                    let raw = &arena.entities[usize::from(slot)];
                    (
                        slot,
                        child.parent_entity_index,
                        child.owner_entity_index,
                        child.id_entity_index,
                        raw.active,
                        raw.class,
                        raw.model,
                        raw.action,
                        raw.source_id,
                        raw.control_flags,
                        arena.handle(slot),
                        arena.objects.live_arena_cursor_row(slot),
                    )
                })
                .collect::<Vec<_>>();
            eprintln!(
                "first-stage child failure: typed defender/current raw/arena occupants={occupants:?}"
            );
        }
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "first-stage child following-pass dispatch errors: {:?}",
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .filter(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
                .collect::<Vec<_>>()
        );
    }
    assert_ne!(
        campaign
            .simulation()
            .source_arena()
            .handle(construction_child.source_slot),
        Some(construction_child),
        "the real construction child must reach source reclamation"
    );

    // The pre-completion snapshot is a real campaign state. With the same
    // retained holder but insufficient owner capacity, actual scheduled
    // decisions must not select the existing-Castle upgrade mode.
    let mut low_capacity =
        before_completion.expect("the real first-stage construction was observed");
    {
        let live = &mut low_capacity.simulation_mut().session.state.live;
        live.arena.objects.owner_base_max_mana.insert(owner, 0);
        let actor = &mut live.arena.entities[usize::from(owner)];
        actor.max_mana = 0;
        actor.record[144..148].copy_from_slice(&0_i32.to_le_bytes());
        actor.set_mana(0);
        actor.set_mana_regen(0);
        let actor = actor.clone();
        assert!(
            live.rival_wizards
                .get_mut(owner_handle)
                .unwrap()
                .sync_support_parent_resources(&actor, false)
        );
    }
    let mut saw_low_capacity_visit = false;
    for _ in 0..256 {
        low_capacity.step(PlayerCommand::default(), 0);
        let sim = low_capacity.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        if sim
            .world_objects()
            .castle_for_owner(owner)
            .is_some_and(|root| root.action == 4 && root.level == 1)
        {
            let live = &sim.session.state.live;
            for trace in sim
                .nyphur_dispatch_traces()
                .iter()
                .filter(|trace| trace.source_slot == owner)
            {
                saw_low_capacity_visit = true;
                let ai = live
                    .rival_wizards
                    .get(owner_handle)
                    .unwrap()
                    .common_upkeep(0);
                let holder = &live.arena.entities[usize::from(holder_slot)];
                assert!(
                    ai.max_mana < holder.max_mana,
                    "the actual upgrade capacity gate must be below the holder price"
                );
                assert_ne!(
                    trace.state_byte, 1,
                    "insufficient capacity cannot enter the upgrade mode"
                );
                assert_ne!(
                    live.rival_wizards
                        .get(owner_handle)
                        .unwrap()
                        .state_byte(),
                    1,
                    "the source decision must not select an unaffordable upgrade"
                );
            }
            if saw_low_capacity_visit {
                break;
            }
        }
    }
    assert!(
        saw_low_capacity_visit,
        "the completed Castle must reach a real below-capacity AI decision"
    );

    // Controlled travel and aim bring the real rival close to its own
    // completed Castle. They do not set the AI mode, target, holder or flyer.
    let root = *campaign
        .simulation()
        .world_objects()
        .castle_for_owner(owner)
        .unwrap();
    let approach = Position {
        x: root.position.x.wrapping_sub(500),
        y: root.position.y,
        z: root.position.z.saturating_add(512),
    };
    campaign
        .simulation_mut()
        .set_entity_position(owner, approach)
        .unwrap();
    let yaw = i16::try_from(heading_for_positions(approach, root.position)).unwrap();
    {
        let live = &mut campaign.simulation_mut().session.state.live;
        let actor = &mut live.arena.entities[usize::from(owner)];
        actor.set_yaw(yaw);
        actor.set_source_roll(yaw);
    }
    let mut selected_upgrade = false;
    for _ in 0..256 {
        let sim = campaign.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let live = &sim.session.state.live;
        if live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .state_byte()
            == 1
        {
            let actor = &live.arena.entities[usize::from(owner)];
            assert_eq!(
                actor.source_word_96(),
                root.source_entity_index,
                "the real selector must bind the generation-owned Castle target"
            );
            selected_upgrade = true;
            break;
        }
        campaign.step(PlayerCommand::default(), 0);
    }
    if !selected_upgrade {
        let sim = campaign.simulation();
        let live = &sim.session.state.live;
        let ai = live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .common_upkeep(0);
        let current = sim.world_objects().castle_for_owner(owner).unwrap();
        let actor = &live.arena.entities[usize::from(owner)];
        let holder = sim.shared_spells().pickup(holder_slot).unwrap();
        let mut slots = live
            .arena
            .entities
            .iter()
            .filter(|row| row.active && row.class == 3 && row.life >= 0)
            .map(|row| row.index)
            .collect::<Vec<_>>();
        slots.extend(
            sim.world_objects()
                .live_castles()
                .map(|row| row.source_entity_index),
        );
        slots.sort_unstable();
        slots.dedup();
        let site = sim.world_objects().castle_upgrade_site_checks(
            current.source_entity_index,
            &live.terrain,
            &slots,
            &live.arena.entities,
        );
        let terrain_only = sim.world_objects().castle_upgrade_site_checks(
            current.source_entity_index,
            &live.terrain,
            &[],
            &live.arena.entities,
        );
        eprintln!(
            "upgrade selector diagnosis: site={site:?} terrain_only={terrain_only:?} root_slot={} position={:?} stage={} action={} timer={} shifts=({},{}) actor_position={:?} yaw={} roll={} W={} holder_price={} cooldown={} ai_mana={}/{} cadence={} mode={}",
            current.source_entity_index,
            current.position,
            current.level,
            current.action,
            current.source_word_30,
            current.shift_pitch,
            current.shift_roll,
            actor.position,
            actor.yaw,
            actor.source_roll(),
            actor.active_value,
            holder.max_mana,
            ai.spell_enabled[2],
            ai.mana,
            ai.max_mana,
            ai.cadence_eligible,
            live.rival_wizards
                .get(owner_handle)
                .unwrap()
                .state_byte()
        );
    }
    assert!(
        selected_upgrade,
        "the ordinary AI must actually select its valid existing Castle for upgrade"
    );

    // Selection uses capacity; its following activation uses current mana.
    // Test the actual latched consumer with current mana below the price.
    let mut low_mana = campaign.clone();
    {
        let live = &mut low_mana.simulation_mut().session.state.live;
        let actor = &mut live.arena.entities[usize::from(owner)];
        actor.set_mana(0);
        actor.set_mana_regen(0);
        let actor = actor.clone();
        assert!(
            live.rival_wizards
                .get_mut(owner_handle)
                .unwrap()
                .sync_support_parent_resources(&actor, false)
        );
    }
    let mut saw_denied_visit = false;
    for _ in 0..16 {
        low_mana.step(PlayerCommand::default(), 0);
        let sim = low_mana.simulation();
        if sim
            .nyphur_dispatch_traces()
            .iter()
            .any(|trace| trace.source_slot == owner && trace.state_byte == 1)
        {
            saw_denied_visit = true;
            assert!(
                sim.world_objects()
                    .castle_projectiles()
                    .iter()
                    .all(|flyer| !flyer.active || flyer.owner_entity_index != owner),
                "the real state1 consumer must refuse a flyer without current mana"
            );
            assert_eq!(
                sim.shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .active_value,
                0,
                "the refused activation must not arm the retained holder"
            );
            break;
        }
    }
    assert!(
        saw_denied_visit,
        "the unaffordable real state1 consumer must be visited"
    );

    let (starting_mana, previous_price) = {
        let sim = campaign.simulation();
        let ai = sim
            .session
            .state
            .live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .common_upkeep(0);
        let holder = sim.shared_spells().pickup(holder_slot).unwrap();
        (ai.mana, holder.max_mana)
    };
    assert!(
        previous_price > 1_000 && starting_mana >= previous_price,
        "the controlled owner must actually afford its physical Castle holder price"
    );
    let mut saw_state1 = false;
    let mut flyer = None;
    let mut paid = false;
    let mut upgraded = false;
    let mut upgrade_child = None;
    let mut upgrade_product = None;
    let mut saw_root_mailbox = false;
    let mut saw_queued_tier_zero = false;
    let mut saw_queued_tier_applied = false;
    let mut previous_holder_state = None;
    for _ in 0..2048 {
        let (before_stage, before_holder, before_parent_regen) = {
            let sim = campaign.simulation();
            (
                sim.world_objects().castle_for_owner(owner).unwrap().level,
                sim.shared_spells().pickup(holder_slot).unwrap().clone(),
                sim.session.state.live.arena.entities[usize::from(owner)].mana_regen,
            )
        };
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        assert!(
            sim.dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        saw_state1 |= sim
            .nyphur_dispatch_traces()
            .iter()
            .any(|trace| trace.source_slot == owner && trace.state_byte == 1);
        let live = &sim.session.state.live;
        let ai = live
            .rival_wizards
            .get(owner_handle)
            .unwrap()
            .common_upkeep(0);
        let holder = sim.shared_spells().pickup(holder_slot).unwrap();
        let holder_state = (
            holder.level_gate,
            holder.active_value > 0,
            holder.source_word_2c(),
        );
        if previous_holder_state != Some(holder_state) {
            eprintln!(
                "Castle holder transition tier/active/queued={holder_state:?}; owner mode={} cooldown={}",
                live.rival_wizards
                    .get(owner_handle)
                    .unwrap()
                    .state_byte(),
                ai.spell_enabled[2]
            );
            previous_holder_state = Some(holder_state);
        }
        // The holder can finish its active visit on the same turn it
        // receives the new tier. Observe the request on that transition.
        saw_queued_tier_zero |= before_holder.active_value > 0
            && before_holder.source_word_2c() == 0
            && holder.source_word_2c() == 1;
        if saw_queued_tier_zero
            && holder.active_value == 0
            && holder.source_word_2c() == 0
            && holder.level_gate == 0
        {
            let profile = live
                .source_spell_profile(2, 0, owner)
                .expect("the first released holder has a current-stage source profile");
            let raw = &live.arena.entities[usize::from(holder_slot)];
            assert_eq!(
                (holder.max_mana, holder.mana, holder.mana_regen),
                (profile.max_mana, profile.mana, profile.mana_regen)
            );
            assert_eq!(
                (raw.level_gate, raw.max_mana, raw.mana, raw.mana_regen),
                (
                    holder.level_gate,
                    holder.max_mana,
                    holder.mana,
                    holder.mana_regen
                ),
                "the original cast releases into its source-queued profile"
            );
            saw_queued_tier_applied = true;
        }
        if let Some(actual) = sim
            .world_objects()
            .castle_projectiles()
            .iter()
            .find(|projectile| {
                projectile.owner_entity_index == owner
                    && projectile.holder_entity_index == holder_slot
            })
        {
            if flyer.is_none() {
                // Source charges the physical price before allocating this
                // fresh holder's flyer; owner 266 precedes holder 269 in the
                // same source pass. Read the actual parent's resulting upkeep
                // on that allocation step, not any later unrelated charge.
                let raw_parent = &live.arena.entities[usize::from(owner)];
                let holder = sim.shared_spells().pickup(holder_slot).unwrap();
                let price = holder.max_mana;
                let current = sim.world_objects().castle_for_owner(owner).unwrap();
                eprintln!(
                    "first owned Castle flyer: before_stage={before_stage} before_holder=(tier={},price={},W={}) before_parent_regen={before_parent_regen} after_stage={} action={} holder=(tier={},price={},W={}) projectile=(subspell={},mana={}) parent_regen={} economy_events={:?}",
                    before_holder.level_gate,
                    before_holder.max_mana,
                    before_holder.active_value,
                    current.level,
                    current.action,
                    holder.level_gate,
                    price,
                    holder.active_value,
                    actual.source_subspell_index,
                    actual.source_mana,
                    raw_parent.mana_regen,
                    sim.dispatch_events()
                        .iter()
                        .filter(|event| matches!(event, Mc2DispatchEvent::Economy { .. }))
                        .collect::<Vec<_>>()
                );
                let selected_profile = live
                    .source_spell_profile(2, holder.level_gate as u8, owner)
                    .expect("actual selected-tier Castle profile for the owner's current stage");
                assert_eq!(
                    price, selected_profile.max_mana,
                    "the source-selected physical tier must carry its current stage price"
                );
                assert!(
                    starting_mana >= price,
                    "the selected physical price must be affordable"
                );
                assert!(
                    before_parent_regen >= 0,
                    "the pre-visit parent must not carry an unrelated negative charge"
                );
                assert_eq!(
                    raw_parent.mana_regen, -price,
                    "the fresh flyer visit must charge exactly the selected physical price"
                );
                assert_eq!(
                    ai.mana_regen, raw_parent.mana_regen,
                    "the source parent charge must reach the rival AI carrier"
                );
                paid = true;
            }
            if flyer.is_none() {
                // The controlled approach can make the real target-bound
                // flyer land and hide during its later same-pass visit,
                // before the frame observer runs. Its reserved slot still
                // carries this exact generation until
                // next prepass. Keep the independent model43, root-mailbox,
                // completed upgrade and following-reclaim assertions below.
                assert_eq!(actual.target_castle_slot, root.source_entity_index);
                assert_eq!((actual.source_byte_43, actual.source_byte_44), (10, 43));
                assert!(!actual.site_rejected);
                assert!(actual.active || actual.drawing_disabled);
                flyer = Some(crate::campaign::source_arena::SourceEntityHandle {
                    source_slot: actual.source_entity_index,
                    generation: sim.world_objects().slot_generation(actual.source_entity_index),
                });
            }
        }
        assert_eq!(
            sim.source_arena().handle(root.source_entity_index),
            Some(seed_handle),
            "the upgrade must keep the actual root generation"
        );
        let current = sim
            .world_objects()
            .castle_for_owner(owner)
            .expect("owner retains the same Castle");
        if upgrade_product.is_none()
            && let Some(product) = sim.world_objects().castle_children().iter().find(|child| {
                child.model == 43
                    && child.parent_entity_index == 0
                    && child.id_entity_index == owner
                    && child.owner_entity_index == owner
            })
        {
            upgrade_product = sim.source_arena().handle(product.source_entity_index);
        }
        saw_root_mailbox |= current.source_word_80 == owner
            || (current.source_word_7c == 10 && current.action == 5);
        if current.level >= 2
            && current.construction_slot != 0
            && upgrade_child.is_none()
            && let Some(child) = sim.world_objects().castle_children().iter().find(|child| {
                child.source_entity_index == current.construction_slot && child.active
            })
        {
            assert_eq!(
                (
                    child.model,
                    child.parent_entity_index,
                    child.owner_entity_index
                ),
                (42, root.source_entity_index, owner)
            );
            upgrade_child = sim.source_arena().handle(child.source_entity_index);
        }
        if current.level >= 2 && current.action == 4 {
            upgraded = true;
            break;
        }
    }
    assert!(saw_state1, "the actual scheduled source state1 must run");
    assert!(
        flyer.is_some(),
        "the real Castle holder must produce its paid source flyer"
    );
    assert!(paid, "the real Castle holder must charge its owner");
    assert!(
        upgrade_product.is_some(),
        "the real flyer must create its owned model43 upgrade product"
    );
    assert!(
        saw_root_mailbox,
        "the real model43 product must reach the same Castle root consumer"
    );
    assert!(
        upgraded,
        "the original owned Castle must finish a higher-stage construction"
    );
    let child = upgrade_child.expect("the upgrade must create its real linked construction child");
    let product = upgrade_product.unwrap();
    // A completed root can become observable in the same pass that hides a
    // child. UpdateEntities reclaims those rows in its following prepass.
    for _ in 0..16 {
        let sim = campaign.simulation();
        if sim.source_arena().handle(child.source_slot) != Some(child)
            && sim.source_arena().handle(product.source_slot) != Some(product)
        {
            break;
        }
        campaign.step(PlayerCommand::default(), 0);
        assert!(
            campaign
                .simulation()
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let sim = campaign.simulation();
        let holder = sim.shared_spells().pickup(holder_slot).unwrap();
        let actor = &sim.session.state.live.arena.entities[usize::from(owner)];
        let current_root = sim.world_objects().castle_for_owner(owner).unwrap();
        eprintln!(
            "upgrade following-reclaim visit: root=(action={},build={},timer={},word30={}) holder=(tier={},W={},duration={},queue={}) actor=(mana={},regen={}) mode={} flyers={:?}",
            current_root.action,
            current_root.build_state,
            current_root.timer,
            current_root.source_word_30,
            holder.level_gate,
            holder.active_value,
            holder.activation_value,
            holder.source_word_2c(),
            actor.mana,
            actor.mana_regen,
            sim.session
                .state
                .live
                .rival_wizards
                .get(owner_handle)
                .unwrap()
                .state_byte(),
            sim.world_objects()
                .castle_projectiles()
                .iter()
                .filter(|row| row.owner_entity_index == owner)
                .map(|row| (
                    row.source_entity_index,
                    sim.source_arena().handle(row.source_entity_index),
                    row.active,
                    row.holder_entity_index
                ))
                .collect::<Vec<_>>()
        );
    }
    assert_ne!(
        campaign
            .simulation()
            .source_arena()
            .handle(child.source_slot),
        Some(child),
        "the higher-stage construction child must cross source reclaim"
    );
    assert_ne!(
        campaign
            .simulation()
            .source_arena()
            .handle(product.source_slot),
        Some(product),
        "the actual upgrade product must cross source reclaim"
    );
    let final_sim = campaign.simulation();
    let final_root = final_sim.world_objects().castle_for_owner(owner).unwrap();
    assert!(
        final_sim
            .world_objects()
            .map_chains()
            .is_linked(final_root.source_entity_index),
        "the completed owned root must remain in the presentation map chain"
    );
    let final_holder = final_sim.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!(final_holder.source_spell_parent_entity_index(), owner);
    if final_holder.active_value != 0 {
        let actor = &final_sim.session.state.live.arena.entities[usize::from(owner)];
        eprintln!(
            "upgrade final active holder: root=(action={},build={},timer={},word30={}) tier={} W={} duration={} queue={} actor=(mana={},regen={}) flyers={:?}",
            final_root.action,
            final_root.build_state,
            final_root.timer,
            final_root.source_word_30,
            final_holder.level_gate,
            final_holder.active_value,
            final_holder.activation_value,
            final_holder.source_word_2c(),
            actor.mana,
            actor.mana_regen,
            final_sim
                .world_objects()
                .castle_projectiles()
                .iter()
                .filter(|row| row.owner_entity_index == owner)
                .map(|row| (
                    row.source_entity_index,
                    final_sim.source_arena().handle(row.source_entity_index),
                    row.active,
                    row.holder_entity_index
                ))
                .collect::<Vec<_>>()
        );
    }
    let final_live = &final_sim.session.state.live;
    let final_raw = &final_live.arena.entities[usize::from(holder_slot)];
    let final_profile = final_live
        .source_spell_profile(2, final_holder.level_gate as u8, owner)
        .expect("completed owner Castle has a physical holder profile");
    assert!(
        saw_queued_tier_zero && saw_queued_tier_applied,
        "the active holder must queue and later apply the actual source tier-zero request"
    );
    assert_eq!(
        final_holder.level_gate, 0,
        "the holder must retain the source-queued tier after its zero-W cleanup"
    );
    assert_eq!(
        (
            final_holder.max_mana,
            final_holder.mana,
            final_holder.mana_regen
        ),
        (
            final_profile.max_mana,
            final_profile.mana,
            final_profile.mana_regen
        ),
        "the completed Castle reprices the owner's actual holder for its current stage"
    );
    assert_eq!(
        (
            final_raw.level_gate,
            final_raw.max_mana,
            final_raw.mana,
            final_raw.mana_regen
        ),
        (
            final_holder.level_gate,
            final_holder.max_mana,
            final_holder.mana,
            final_holder.mana_regen
        ),
        "the source arena and shared holder agree after the upgrade"
    );
    if final_holder.active_value != 0 {
        // The now-correct census can let the still-scheduled rival cast
        // again while the first upgrade's child crosses the reclaim prepass.
        // Accept this only when the actual second flyer and its full current
        // physical price prove a new source activation, not a stale W.
        assert_eq!(
            final_holder.active_value,
            final_holder.activation_value as i16 - 1,
            "an active final holder must be the fresh source activation"
        );
        let first_flyer = flyer.expect("the first upgrade flyer retained its generation identity");
        let second = final_sim
            .world_objects()
            .castle_projectiles()
            .iter()
            .filter(|row| {
                row.active
                    && row.owner_entity_index == owner
                    && row.holder_entity_index == holder_slot
                    && row.target_castle_slot == root.source_entity_index
            })
            .filter_map(|row| final_sim.source_arena().handle(row.source_entity_index))
            .find(|handle| *handle != first_flyer)
            .expect("the active holder must have a different real owned Castle flyer generation");
        assert_ne!(second, first_flyer);
        assert_eq!(
            final_live.arena.entities[usize::from(owner)].mana_regen,
            -final_profile.max_mana,
            "the second source activation must queue its actual current-stage price"
        );
    }
}

#[test]
fn level_two_castles_keep_owner_links_separate_through_destruction_and_reuse() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 owner data");
    let owners = [
        inspection.players()[0].entity_index,
        inspection.players()[1].entity_index,
    ];
    let footprint = inspection
        .campaign_castle_stage_footprints
        .get(&1)
        .expect("owner BUILD stage one")
        .clone();
    let mut session = inspection.level2_reset_session().expect("Level 2 session");
    let baseline_hash = session.world_objects().reset_hash();
    let terrain = session.canonical_terrain().clone();
    let entities = inspection.entities();
    let mut sites = Vec::new();
    for y in (16_u16..240).step_by(16) {
        for x in (16_u16..240).step_by(16) {
            let mut site = Position {
                x: x * 256,
                y: y * 256,
                z: 0,
            };
            site.z = terrain.ground_height(site);
            if !session
                .world_objects()
                .castle_projectile_site_blocked(site, entities, &terrain)
                && sites.first().is_none_or(|first| {
                    wrapping_xy_distance(*first, site) > 0x3000_u32.pow(2)
                })
            {
                sites.push(site);
            }
            if sites.len() == 2 {
                break;
            }
        }
        if sites.len() == 2 {
            break;
        }
    }
    assert_eq!(
        sites.len(),
        2,
        "owner terrain supplies two valid Castle sites"
    );
    let mut flyers = Vec::new();
    for (owner, site) in owners.into_iter().zip(sites) {
        let mut launch = site;
        launch.z = launch.z.saturating_add(512);
        flyers.push(
            session
                .fixture_world_objects_mut()
                .spawn_castle_projectile_with_payload(
                    CastleProjectileLaunchPayload {
                        position: launch,
                        axis_position: site,
                        yaw: 0,
                        pitch: 0,
                        source_id_entity_index: owner,
                        source_subspell_index: 0,
                        source_mana: 0,
                        source_a4_byte_154: 0,
                    },
                    0,
                    0,
                )
                .expect("ordinary Castle flyer"),
        );
    }
    for _ in 0..32 {
        for &flyer in &flyers {
            session
                .fixture_world_objects_mut()
                .step_castle_projectile_slot(flyer, entities);
        }
        if session.world_objects().live_castles().count() == 2 {
            break;
        }
    }
    let first = session
        .world_objects()
        .live_castles()
        .find(|castle| castle.owner_entity_index == owners[0])
        .expect("first flyer produced a Castle seed")
        .source_entity_index;
    let second = session
        .world_objects()
        .live_castles()
        .find(|castle| castle.owner_entity_index == owners[1])
        .expect("second flyer produced a Castle seed")
        .source_entity_index;
    assert_ne!(first, second);
    assert!(session.world_objects().castle_for_owner(owners[0]).is_none());
    assert!(session.world_objects().castle_for_owner(owners[1]).is_none());
    assert!(session.fixture_world_objects_mut().step_castle_action(first));
    assert!(session.fixture_world_objects_mut().step_castle_action(second));
    assert_eq!(
        session
            .world_objects()
            .castle_for_owner(owners[0])
            .unwrap()
            .source_entity_index,
        first
    );
    assert_eq!(
        session
            .world_objects()
            .castle_for_owner(owners[1])
            .unwrap()
            .source_entity_index,
        second
    );
    assert_eq!(session.world_objects().player_castle_entity_index(), first);
    session.fixture_world_objects_mut().bind_local_castle_owner(0);
    assert!(session.world_objects().castle().is_none(), "an unbound session cannot select a rival Castle");
    session.fixture_world_objects_mut().bind_local_castle_owner(owners[0]);
    assert_eq!(session.world_objects().castle().unwrap().source_entity_index, first);
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    let destroyed_generation = session.world_objects().slot_generation(second);
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(second).unwrap();
        castle.action = 6;
        castle.level = 1;
        castle.life = -1;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(second));
    assert!(session.world_objects().castle_for_owner(owners[1]).is_none());
    assert_eq!(
        session
            .world_objects()
            .castle_for_owner(owners[0])
            .unwrap()
            .source_entity_index,
        first
    );
    session
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    let replacement = session
        .fixture_world_objects_mut()
        .build_castle_with_footprint(
            Position {
                x: 0x4400,
                y: 0x5600,
                z: 0,
            },
            owners[1],
            &footprint,
        )
        .expect("rival rebuild");
    assert_eq!(
        replacement, second,
        "rebuild reuses the reclaimed root slot"
    );
    assert_ne!(
        session.world_objects().slot_generation(replacement),
        destroyed_generation
    );
    assert!(session.world_objects().castle_for_owner(owners[1]).is_none());
    assert!(session.fixture_world_objects_mut().step_castle_action(replacement));
    assert_eq!(
        session
            .world_objects()
            .castle_for_owner(owners[1])
            .unwrap()
            .source_entity_index,
        replacement
    );
    let generation = session.world_objects().slot_generation(replacement);
    session
        .fixture_world_objects_mut()
        .slots
        .slot_generations
        .insert(replacement, generation.wrapping_add(1));
    assert!(
        session.world_objects().castle_for_owner(owners[1]).is_none(),
        "reused root slot cannot satisfy the old relation"
    );
    assert!(session.world_objects().castle_for_owner(owners[0]).is_some());
    session
        .fixture_world_objects_mut()
        .slots
        .slot_generations
        .insert(replacement, generation);
    let owner_generation = session.world_objects().slot_generation(owners[1]);
    session
        .fixture_world_objects_mut()
        .slots
        .slot_generations
        .insert(owners[1], owner_generation.wrapping_add(1));
    assert!(
        session.world_objects().castle_for_owner(owners[1]).is_none(),
        "reused owner slot cannot satisfy the old relation"
    );
    session.fixture_world_objects_mut().link_castle_owner(owners[1], replacement);
    assert!(
        session.world_objects().castle_for_owner(owners[1]).is_none(),
        "relinking a stale root must not transfer it to a reused owner slot"
    );
    {
        let mut economy = session.fixture_world_objects_mut();
        economy.bind_local_castle_owner(owners[1]);
        let retained = economy
            .castle
            .iter_mut()
            .find(|castle| castle.source_entity_index == replacement)
            .expect("retained rebuilt Castle root");
        retained.active = false;
        retained.level = 0;
    }
    assert!(
        session.world_objects().castle().is_none(),
        "local Castle fallback must reject an inactive level-zero root owned by a reused slot"
    );
    session
        .fixture_world_objects_mut()
        .slots
        .slot_generations
        .insert(owners[1], owner_generation);
    assert_eq!(
        session
            .world_objects()
            .castle()
            .expect("restored local owner generation")
            .source_entity_index,
        replacement,
        "retained root resolves when its owner's generation is restored"
    );
    session.fixture_world_objects_mut().reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
    assert_eq!(session.world_objects().live_castles().count(), 0);
}

#[test]
fn level_two_economy_conformance_castle_action_vectors_and_allocator_fallback() {
    // Pinned remc2 6806c72, Events.cpp:2937-2964 dispatches action 4/6
    // through the Castle helpers; EventsFunctions.cpp:61162-61278 binds
    // the construction state machine and sub_5FCA0's free-arena gate.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let footprint =
        CastleBuildFootprint::from_owner_cells(1, 8, 8, &[0xff; 128]).expect("source BUILD vector");
    let projectile = Position {
        x: 0x13_45,
        y: 0x56_78,
        z: 1_234,
    };
    let mut production = inspection
        .level2_reset_session()
        .expect("production Castle session");
    let castle_slot = production
        .fixture_world_objects_mut()
        .build_castle_with_footprint(projectile, 111, &footprint)
        .expect("production Castle allocation");
    let castle = production.world_objects().castle().expect("production Castle");
    assert_eq!((castle.position.x, castle.position.y), (0x14_00, 0x56_00));
    assert_eq!(
        (castle.anchor_position.x, castle.anchor_position.y),
        (0x14_00, 0x56_00)
    );
    production.fixture_world_objects_mut().begin_turn();
    assert!(production.fixture_world_objects_mut().step_castle_action(castle_slot));
    let construction = production
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 42)
        .expect("production construction child");
    assert_eq!(construction.position, castle.anchor_position);
    assert_eq!(
        production.world_objects().events()[0],
        EconomyEvent::CastleConstructionSound {
            source_entity_index: castle_slot,
            sound_id: 10,
        }
    );

    // The missing-child fallback scans only on phase multiples of 32, while
    // the source refreshes ground Z and advances phase on every visit.
    let mut waiting = inspection
        .level2_reset_session()
        .expect("waiting Castle session");
    let waiting_slot = waiting
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("waiting Castle");
    let ground = waiting
        .canonical_terrain()
        .ground_height(Position::default());
    {
        let mut economy = waiting.fixture_world_objects_mut();
        assert!(
            economy
                .castle_children()
                .iter()
                .all(|child| !child.active || child.model != 42)
        );
        let castle = economy.castle.first_mut().expect("waiting Castle");
        castle.action = 5;
        castle.build_state = 4;
        castle.phase = 30;
        castle.position.z = ground.wrapping_add(123);
    }
    for phase in [31, 32] {
        assert!(waiting.fixture_world_objects_mut().step_castle_action(waiting_slot));
        let castle = waiting.world_objects().castle().unwrap();
        assert_eq!(
            (castle.build_state, castle.phase, castle.position.z),
            (4, phase, ground)
        );
    }
    assert!(waiting.fixture_world_objects_mut().step_castle_action(waiting_slot));
    let castle = waiting.world_objects().castle().unwrap();
    assert_eq!((castle.build_state, castle.phase), (3, 33));

    // sub_5FF50/EndOfCastleProjectile's action-4 even-phase branch absorbs
    // an owned sphere before the source phase byte advances.
    let mut action4 = inspection
        .level2_reset_session()
        .expect("action-4 Castle session");
    let action4_slot = action4
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("action-4 Castle");
    let action4_position = action4.world_objects().castle().expect("Castle").position;
    let action4_sphere = action4
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, action4_position, 0, 0x7777, 100, 111)
        .expect("action-4 sphere");
    action4
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("action-4 Castle")
        .phase = 0;
    action4.fixture_world_objects_mut().begin_turn();
    assert!(action4.fixture_world_objects_mut().step_castle_action(action4_slot));
    assert_eq!(action4.world_objects().castle().expect("Castle").mana, 100);
    assert_eq!(action4.world_objects().castle().expect("Castle").phase, 1);
    let collected = action4
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == action4_sphere)
        .expect("action-4 sphere remains allocated through its callback");
    assert!(collected.active);
    assert!(collected.pending_delete);
    assert_ne!(collected.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(
        action4.world_objects().events(),
        &[EconomyEvent::ManaSphereCollected {
            sphere_id: action4_sphere,
            carrier_id: u32::from(action4_slot),
            mana: 100,
        }]
    );
    let collected_slot = collected.source_entity_index;
    action4
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    assert!(
        !action4
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == collected_slot)
    );
    assert!(!action4.world_objects().map_chains().is_linked(collected_slot));
    assert!(action4.world_objects().slots.free_slots.contains(&collected_slot));

    // With a free slot, sub_5FCA0 emits destruction sound before the
    // stage-destroyed and final Castle-destroyed events. This is a source
    // ordering vector, not just a final-state assertion.
    let mut teardown = inspection
        .level2_reset_session()
        .expect("action-6 Castle session");
    let teardown_slot = teardown
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("action-6 Castle");
    {
        let mut economy_view = teardown.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.action = 6;
        castle.level = 1;
        castle.life = -1;
        castle.max_life = 20_000;
    }
    teardown.fixture_world_objects_mut().begin_turn();
    assert!(teardown.fixture_world_objects_mut().step_castle_action(teardown_slot));
    assert_eq!(
        teardown.world_objects().events(),
        &[
            EconomyEvent::CastleDestructionSound {
                source_entity_index: teardown_slot,
                sound_id: 30,
            },
            EconomyEvent::CastleStageDestroyed {
                source_entity_index: teardown_slot,
                previous_level: 1,
                next_level: 0,
            },
            EconomyEvent::CastleDestroyed {
                source_entity_index: teardown_slot,
                killer_entity_index: 0,
            },
        ]
    );
    assert!(
        !teardown
            .world_objects()
            .castle()
            .expect("destroyed Castle")
            .active
    );

    // The source writes the dying source RNG/owner before allocation and
    // leaves no partial event when the source arena is exhausted.
    let mut exhausted = inspection
        .level2_reset_session()
        .expect("allocator fallback session");
    exhausted.fixture_world_objects_mut().slots.free_slots.clear();
    exhausted.fixture_world_objects_mut().begin_turn();
    assert!(
        exhausted
            .fixture_world_objects_mut()
            .spawn_mana_sphere_from_death(52, Position::default(), 0, 0x9876, 12, 111)
            .is_none()
    );
    assert_eq!(exhausted.world_objects().source_rng.get(&52), Some(&0x9876));
    assert_eq!(exhausted.world_objects().source_owner(52), 0);
    assert!(exhausted.world_objects().events().is_empty());

    // sub_5FCA0's no-free-slot branch resets action to 4 and does not
    // commit a destruction sound or stage transition.
    let mut blocked = inspection
        .level2_reset_session()
        .expect("blocked action-6 session");
    let blocked_slot = blocked
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("blocked Castle");
    {
        let mut economy = blocked.fixture_world_objects_mut();
        economy.slots.free_slots.clear();
        let castle = economy.castle.first_mut().expect("blocked Castle");
        castle.action = 6;
        castle.level = 1;
    }
    blocked.fixture_world_objects_mut().begin_turn();
    assert!(blocked.fixture_world_objects_mut().step_castle_action(blocked_slot));
    let blocked_castle = blocked.world_objects().castle().expect("blocked Castle");
    assert_eq!((blocked_castle.action, blocked_castle.level), (4, 1));
    assert!(blocked.world_objects().events().is_empty());
}

#[test]
fn level_two_castle_stage_controller_matches_source() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    assert_eq!(inspection.metadata().vga_resolution_selector, 1);
    assert_eq!(
        CASTLE_MODEL41_MSPRD_RECTS,
        [
            (0, 0),
            (16, 11),
            (16, 11),
            (16, 9),
            (16, 9),
            (16, 11),
            (1, 0),
            (1, 0)
        ]
    );
    let expected_dimensions = [
        (1, (8, 8)),
        (2, (21, 21)),
        (3, (21, 21)),
        (4, (35, 35)),
        (5, (35, 35)),
        (6, (48, 48)),
        (7, (48, 48)),
    ];
    assert_eq!(inspection.campaign_castle_stage_footprints.len(), 7);
    for (stage, (width, height)) in expected_dimensions {
        let footprint = inspection
            .campaign_castle_stage_footprints
            .get(&stage)
            .expect("every Castle stage footprint is installed");
        assert_eq!(
            (footprint.index, footprint.width, footprint.height),
            (stage, width, height)
        );
        assert_eq!(
            footprint.cells().len(),
            usize::from(width) * usize::from(height)
        );
    }

    // The stage controller is reached through the ordinary Level 2
    // source pass, using the footprint installed by the qualified cache.
    let stage_one = inspection
        .campaign_castle_stage_footprints
        .get(&1)
        .expect("stage-one footprint")
        .clone();
    let mut controller = inspection
        .level2_reset_session()
        .expect("cache-loaded controller session");
    controller.select_campaign_entry_stage();
    let castle_slot = controller
        .fixture_world_objects_mut()
        .build_castle_with_footprint(
            Position {
                x: 0x20_00,
                y: 0x30_00,
                z: 0,
            },
            111,
            &stage_one,
        )
        .expect("ordinary Castle allocation");
    controller.step_outer_turn(PlayerCommand::default(), 0);
    let castle = controller.world_objects().castle().expect("live Castle");
    assert_eq!(castle.source_entity_index, castle_slot);
    assert_eq!((castle.level, castle.controller_chain_count), (1, 1));
    let stage_controller_slot = controller
        .dispatch_events()
        .iter()
        .find_map(|event| match event {
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleController,
                ..
            } => Some(*source_slot),
            _ => None,
        })
        .expect("ordinary source-pass stage controller");
    assert_eq!(
        stage_controller_slot,
        controller
            .world_objects()
            .castle()
            .expect("Castle after controller dispatch")
            .controller_chain_slots[0]
    );
    let first_controller = controller
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == stage_controller_slot)
        .copied()
        .expect("live model-79 controller after first callback");
    assert_eq!(
        (first_controller.model, first_controller.action),
        (79, 0x56)
    );
    assert_eq!(
        (first_controller.life, first_controller.max_life),
        (100_000, 100_000)
    );
    assert_eq!(first_controller.cave_collision_cooldown, 1);
    assert_eq!(
        first_controller.source_byte_3e,
        (stage_controller_slot as u8).wrapping_add(1)
    );
    assert_eq!(
        first_controller.axis_position.x,
        first_controller.position.x
    );
    assert_eq!(
        first_controller.axis_position.y,
        first_controller.position.y
    );
    let ground = controller
        .canonical_terrain()
        .ground_height(first_controller.axis_position);
    let base_z = ground.saturating_add(384);
    assert_eq!(
        first_controller.position.z,
        if first_controller.axis_position.z < base_z {
            base_z
        } else if stage_controller_slot as u8 & 8 != 0 {
            first_controller.axis_position.z.saturating_add(6)
        } else {
            first_controller.axis_position.z.saturating_sub(6)
        }
    );
    assert!(
        controller
            .world_objects()
            .map_chains()
            .is_linked(stage_controller_slot)
    );
    assert!(
        !controller
            .world_objects()
            .slots
            .free_slots
            .contains(&stage_controller_slot)
    );
    let second_rng = first_controller
        .entity_rng
        .wrapping_mul(9_377)
        .wrapping_add(9_439);
    assert!(
        controller
            .fixture_world_objects_mut()
            .step_castle_child_terminal_slot(stage_controller_slot)
    );
    let second_controller = controller
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == stage_controller_slot)
        .copied()
        .expect("live model-79 controller after second callback");
    assert_eq!(second_controller.entity_rng, second_rng);
    assert_eq!(second_controller.cave_collision_cooldown, 2);
    assert_eq!(
        second_controller.source_dword_10,
        i32::from(second_rng % 0x30) + 15
    );
    assert_eq!(
        second_controller.source_byte_3e,
        first_controller.source_byte_3e.wrapping_add(1)
    );
    assert!(
        controller
            .world_objects()
            .map_chains()
            .is_linked(stage_controller_slot)
    );
    assert!(controller.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == castle_slot
        )
    }));

    // The even-phase maintenance call is exercised only by the ordinary
    // source route; no direct maintenance helper call is used here.
    let mut maintenance = inspection
        .level2_reset_session()
        .expect("cache-loaded maintenance session");
    maintenance.select_campaign_entry_stage();
    let maintenance_slot = maintenance
        .fixture_world_objects_mut()
        .build_castle_with_footprint(Position::default(), 111, &stage_one)
        .expect("maintenance Castle allocation");
    maintenance.step_outer_turn(PlayerCommand::default(), 0);
    assert!(maintenance.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                kind: ArenaObjectKind::CastleChild,
                ..
            }
        )
    }));
    assert_eq!(
        (
            maintenance.world_objects().castle().expect("Castle").action,
            maintenance.world_objects().castle().expect("Castle").build_state,
        ),
        (5, 4)
    );
    {
        let mut economy_view = maintenance.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.action = 4;
        castle.timer = 0;
        castle.phase &= !1;
    }
    maintenance.step_outer_turn(PlayerCommand::default(), 0);
    let maintenance_defender_slot = maintenance
        .world_objects()
        .castle()
        .expect("Castle")
        .defender_slots
        .iter()
        .take(usize::from(
            maintenance
                .world_objects()
                .castle()
                .expect("Castle")
                .defender_count,
        ))
        .copied()
        .find(|slot| *slot != 0)
        .expect("source defender relation");
    let defender = maintenance
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| {
            child.active
                && child.source_entity_index == maintenance_defender_slot
                && child.model == 3
                && child.action == 9
        })
        .expect("even-phase Castle defender maintenance");
    assert!(
        maintenance
            .world_objects()
            .map_chains()
            .is_linked(defender.source_entity_index)
    );
    assert!(maintenance.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == maintenance_slot
        )
    }));

    // Destruction indexes the loaded old-stage row, and reset restores
    // the cache-loaded arena, terrain authority, and campaign digest.
    let mut teardown = inspection
        .level2_reset_session()
        .expect("cache-loaded teardown session");
    teardown.select_campaign_entry_stage();
    let baseline_campaign_hash = teardown.campaign_state_hash();
    let baseline_terrain_hash = teardown.terrain_hash();
    let baseline_free_slots = teardown.world_objects().slots.free_slots.len();
    let teardown_slot = teardown
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("teardown Castle allocation");
    {
        let mut economy_view = teardown.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.action = 6;
        castle.level = 1;
        castle.life = -1;
    }
    teardown.step_outer_turn(PlayerCommand::default(), 0);
    assert!(teardown.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::CastleStageDestroyed {
                source_entity_index,
                previous_level: 1,
                next_level: 0,
            } if *source_entity_index == teardown_slot
        )
    }));
    assert!(!teardown.world_objects().map_chains().is_linked(teardown_slot));
    assert_ne!(teardown.terrain_hash(), baseline_terrain_hash);
    teardown.reset();
    assert_eq!(teardown.campaign_state_hash(), baseline_campaign_hash);
    assert_eq!(teardown.terrain_hash(), baseline_terrain_hash);
    assert_eq!(
        teardown.world_objects().slots.free_slots.len(),
        baseline_free_slots
    );
    assert_eq!(teardown.world_objects().castle_stage_footprints.len(), 7);

    // A binding mutation with its stale payload digest is rejected before
    // any gameplay rows can be installed.
    let tampered_root = std::env::temp_dir().join(format!(
        "mc-bvihb1-gameplay-manifest-tamper-{}",
        std::process::id()
    ));
    if tampered_root.exists() {
        fs::remove_dir_all(&tampered_root).expect("remove stale tamper cache");
    }
    fs::create_dir_all(&tampered_root).expect("create tamper cache");
    fs::copy(
        gameplay_cache.join("manifest.json"),
        tampered_root.join("manifest.json"),
    )
    .expect("copy gameplay manifest");
    let manifest_path = tampered_root.join("manifest.json");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(&manifest_path).expect("read gameplay manifest"))
            .expect("parse gameplay manifest");
    manifest["bindings"]["level_export_package_sha256"] = json!("0".repeat(64));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).expect("encode tampered manifest"),
    )
    .expect("write tampered manifest");
    assert!(NativeWorld::inspect_level2_with_owner_cache(&package, &tampered_root).is_err());
    let mut unsigned_manifest = manifest.clone();
    unsigned_manifest
        .as_object_mut()
        .expect("tampered manifest object")
        .remove("manifest_payload_sha256");
    let canonical_manifest = serde_json::to_string_pretty(&unsigned_manifest)
        .expect("encode tampered manifest canonically")
        + "\n";
    manifest["manifest_payload_sha256"] = json!(sha256_hex(canonical_manifest.as_bytes()));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).expect("encode binding-tampered manifest"),
    )
    .expect("write binding-tampered manifest");
    assert!(NativeWorld::inspect_level2_with_owner_cache(&package, &tampered_root).is_err());
    fs::remove_dir_all(tampered_root).expect("remove test tamper cache");

    // Refresh the DAT declaration, component content identity, and
    // canonical manifest payload after changing a consumed BUILD byte.
    // The immutable qualified BUILD-root pin must still reject it.
    let dat_tampered_root = std::env::temp_dir().join(format!(
        "mc-bvihb1-gameplay-dat-tamper-{}",
        std::process::id()
    ));
    if dat_tampered_root.exists() {
        fs::remove_dir_all(&dat_tampered_root).expect("remove stale DAT tamper cache");
    }
    fs::create_dir_all(dat_tampered_root.join("gameplay")).expect("create DAT tamper cache");
    fs::copy(
        gameplay_cache.join("manifest.json"),
        dat_tampered_root.join("manifest.json"),
    )
    .expect("copy DAT tamper manifest");
    fs::copy(
        gameplay_cache.join("gameplay/DATA_BUILD0-0.TAB.bin"),
        dat_tampered_root.join("gameplay/DATA_BUILD0-0.TAB.bin"),
    )
    .expect("copy DAT tamper TAB");
    let dat_path = dat_tampered_root.join("gameplay/DATA_BUILD0-0.DAT.bin");
    fs::copy(
        gameplay_cache.join("gameplay/DATA_BUILD0-0.DAT.bin"),
        &dat_path,
    )
    .expect("copy DAT tamper DAT");
    let mut dat = fs::read(&dat_path).expect("read DAT tamper DAT");
    assert_eq!(dat.first(), Some(&255));
    dat[0] = 254;
    fs::write(&dat_path, &dat).expect("write DAT tamper DAT");
    let dat_sha256 = sha256_hex(&dat);
    let dat_manifest_path = dat_tampered_root.join("manifest.json");
    let mut dat_manifest: Value =
        serde_json::from_slice(&fs::read(&dat_manifest_path).expect("read DAT tamper manifest"))
            .expect("parse DAT tamper manifest");
    let outputs = dat_manifest["outputs"]
        .as_array_mut()
        .expect("DAT tamper manifest outputs");
    let mut replaced_dat_declaration = false;
    for output in outputs {
        if output["path"] == json!("gameplay/DATA_BUILD0-0.DAT.bin") {
            output["sha256"] = json!(dat_sha256);
            replaced_dat_declaration = true;
        }
    }
    assert!(replaced_dat_declaration);
    let mut content_identity = String::new();
    {
        use std::fmt::Write as _;
        for output in dat_manifest["outputs"]
            .as_array()
            .expect("DAT tamper manifest outputs")
        {
            writeln!(
                &mut content_identity,
                "{}\0{}\0{}",
                output["path"].as_str().expect("DAT tamper output path"),
                output["sha256"].as_str().expect("DAT tamper output hash"),
                output["bytes"].as_u64().expect("DAT tamper output bytes")
            )
            .expect("write DAT tamper content identity");
        }
    }
    dat_manifest["cache_content_sha256"] = json!(sha256_hex(content_identity.as_bytes()));
    let mut unsigned_dat_manifest = dat_manifest.clone();
    unsigned_dat_manifest
        .as_object_mut()
        .expect("DAT tamper manifest object")
        .remove("manifest_payload_sha256");
    let canonical_dat_manifest = serde_json::to_string_pretty(&unsigned_dat_manifest)
        .expect("encode DAT tamper manifest canonically")
        + "\n";
    dat_manifest["manifest_payload_sha256"] = json!(sha256_hex(canonical_dat_manifest.as_bytes()));
    fs::write(
        &dat_manifest_path,
        serde_json::to_vec_pretty(&dat_manifest).expect("encode DAT tamper manifest"),
    )
    .expect("write DAT tamper manifest");
    assert!(NativeWorld::inspect_level2_with_owner_cache(&package, &dat_tampered_root).is_err());
    fs::remove_dir_all(dat_tampered_root).expect("remove DAT tamper cache");
}

#[test]
fn level_two_castle_controller_points_pin_stage_corner_vectors() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let vectors: &[(u8, &[(i8, i8)])] = &[
        (1, &[(0, 0)]),
        (2, &[(-7, -7), (7, -7), (-7, 7), (7, 7)]),
        (4, &[(-14, -14), (14, -14), (-14, 14), (14, 14)]),
        (
            6,
            &[
                (-21, -21),
                (0, -21),
                (21, -21),
                (-21, 0),
                (21, 0),
                (-21, 21),
                (0, 21),
                (21, 21),
            ],
        ),
    ];
    for &(level, expected_offsets) in vectors {
        let mut session = inspection
            .level2_reset_session()
            .expect("controller vector session");
        let root_position = Position {
            x: 0x20_00,
            y: 0x30_00,
            z: 0,
        };
        let castle_slot = session
            .fixture_world_objects_mut()
            .build_castle(root_position, 111)
            .expect("controller vector Castle");
        {
            let mut economy_view = session.fixture_world_objects_mut();
            let castle = economy_view
                .castle
                .first_mut()
                .expect("controller vector Castle");
            castle.action = 5;
            castle.build_state = 0;
            castle.level = level.saturating_sub(1);
        }
        assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
        let castle = session
            .world_objects()
            .castle()
            .expect("controller vector Castle");
        assert_eq!(
            castle.controller_chain_count as usize,
            expected_offsets.len()
        );
        let slots = &castle.controller_chain_slots[..expected_offsets.len()];
        for (ordinal, (&slot, &(offset_x, offset_y))) in
            slots.iter().zip(expected_offsets).enumerate()
        {
            let child = session
                .world_objects()
                .castle_children()
                .iter()
                .find(|child| child.source_entity_index == slot)
                .expect("controller child slot");
            let expected_x = root_position
                .x
                .wrapping_add_signed(i16::from(offset_x) * 256);
            let expected_y = root_position
                .y
                .wrapping_add_signed(i16::from(offset_y) * 256);
            assert_eq!(
                (child.position.x, child.position.y),
                (expected_x, expected_y)
            );
            assert_eq!(
                child.chain_previous_slot,
                if ordinal == 0 {
                    castle_slot
                } else {
                    slots[ordinal - 1]
                }
            );
            assert_eq!(
                child.chain_next_slot,
                slots.get(ordinal + 1).copied().unwrap_or_default()
            );
        }
    }
}

#[test]
fn level_two_castle_controller_coefficients_back_down_to_nonzero_stage() {
    assert_eq!(castle_shift_axes(1), (1_664, 1_664));
    assert_eq!(castle_shift_axes(2), (3_328, 3_328));
    assert_eq!(castle_shift_axes(4), (5_120, 5_120));
    assert_eq!(castle_shift_axes(6), (6_784, 6_784));
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("controller fallback session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("controller fallback Castle");
    {
        let mut economy = session.fixture_world_objects_mut();
        assert!(economy.set_castle_controller_coefficient(2, 0x2a));
        assert!(economy.set_castle_controller_coefficient(3, 0));
        let castle = economy
            .castle
            .first_mut()
            .expect("controller fallback Castle");
        castle.action = 5;
        castle.build_state = 0;
        castle.level = 2;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let castle = session
        .world_objects()
        .castle()
        .expect("controller fallback Castle");
    assert_eq!(castle.level, 3);
    assert_eq!(castle.controller_chain_count, 4);
    for &slot in &castle.controller_chain_slots[..4] {
        let child = session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == slot)
            .expect("fallback model-79 child");
        assert_eq!((child.source_byte_43, child.source_word_4a), (0x2a, 2));
    }
}

#[test]
fn level_two_castle_controller_selection_backs_down_zero_coefficients() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("controller coefficient session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("controller coefficient Castle");
    {
        let mut economy = session.fixture_world_objects_mut();
        assert!(economy.set_castle_controller_coefficient(1, 0x2a));
        assert!(economy.set_castle_controller_coefficient(2, 0));
        economy.slots.free_slots.truncate(1);
        let castle = economy
            .castle
            .first_mut()
            .expect("controller coefficient Castle");
        castle.action = 6;
        castle.level = 2;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let castle = session.world_objects().castle().expect("downgraded Castle");
    assert_eq!(castle.controller_chain_count, 1);
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 79)
        .expect("backed-down controller");
    assert_eq!((child.source_byte_43, child.source_word_4a), (0x2a, 1));

    let mut no_controller = inspection
        .level2_reset_session()
        .expect("zero coefficient session");
    let zero_slot = no_controller
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("zero coefficient Castle");
    {
        let mut economy = no_controller.fixture_world_objects_mut();
        for stage in 1..=7 {
            assert!(economy.set_castle_controller_coefficient(stage, 0));
        }
        let castle = economy.castle.first_mut().expect("zero coefficient Castle");
        castle.action = 6;
        castle.level = 2;
    }
    assert!(no_controller.fixture_world_objects_mut().step_castle_action(zero_slot));
    assert_eq!(
        no_controller
            .world_objects()
            .castle()
            .expect("zero coefficient Castle")
            .controller_chain_count,
        0
    );
}

#[test]
fn level_two_castle_stage_removal_uses_old_tab_and_sentinel_rng() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("stage removal session");
    let mut stage_two_payload = vec![0xff; 21 * 21 * 2];
    stage_two_payload[..2].copy_from_slice(&[0, 21]);
    let footprint = CastleBuildFootprint::from_owner_cells(2, 21, 21, &stage_two_payload)
        .expect("stage-two BUILD record");
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_stage_footprint(2, footprint)
    );
    session.session.rebase();
    session.reset();
    let baseline_hash = session.world_objects().reset_hash();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("stage removal Castle");
    let source_seed = session
        .world_objects()
        .source_rng
        .get(&castle_slot)
        .copied()
        .expect("live Castle source RNG");
    let sentinel_seed = session.world_objects().sentinel_rng;
    {
        session.canonical_terrain_mut().planes.ground_heights[terrain_index(246, 246)] = 100;
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("stage removal Castle");
        castle.action = 6;
        castle.level = 2;
    }
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == castle_slot
        )
    }));
    let source_after = session
        .world_objects()
        .source_rng
        .get(&castle_slot)
        .copied()
        .expect("updated Castle source RNG");
    assert_eq!(source_after, source_seed);
    let first_sentinel_draw = next_rng16(sentinel_seed);
    let expected_sentinel = if first_sentinel_draw % 50 <= 20 {
        first_sentinel_draw
    } else {
        next_rng16(first_sentinel_draw)
    };
    let sentinel_after = session.world_objects().sentinel_rng;
    assert_eq!(sentinel_after, expected_sentinel);
    assert_ne!(sentinel_after, sentinel_seed);
    let changed_hash = session.world_objects().reset_hash();
    let mut sentinel_unchanged = session.world_objects().clone();
    sentinel_unchanged.sentinel_rng = sentinel_seed;
    assert_ne!(
        changed_hash,
        sentinel_unchanged.reset_hash(),
        "stage-removal sentinel RNG is hash-bound"
    );
    assert_ne!(changed_hash, baseline_hash);
    assert_eq!(
        session.world_objects().castle().expect("downgraded Castle").level,
        1
    );
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
    assert_eq!(session.world_objects().sentinel_rng, sentinel_seed);
    assert!(!session.world_objects().source_rng.contains_key(&castle_slot));
}

#[test]
fn level_two_castle_outer_turn_sub5fd00_uses_source_share_and_one_draw_rng() {
    let package = level_two_fixture_path();
    let inspection = NativeWorld::inspect_level2(&package).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 reset session");
    let baseline_hash = session.world_objects().reset_hash();
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("sub_5FD00 Castle");
    let global_before = session.world_objects().global_rng;
    let source_rng_before = *session
        .world_objects()
        .source_rng
        .get(&castle_slot)
        .expect("Castle source RNG");
    let before_spheres = session.world_objects().spheres().len();
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.level = 1;
        castle.phase = 0;
        castle.mana = 7_500;
        castle.mana_capacity = 1_000;
    }

    // The ordinary Castle root route releases 6,500 excess mana. Source
    // sub_5FD00 uses six equal 1,083-unit shares and leaves the final two
    // excess units on the Castle; it does not top up the final sphere to
    // 1,085.
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let new_spheres = &session.world_objects().spheres()[before_spheres..];
    assert_eq!(new_spheres.len(), 6);
    assert!(new_spheres.iter().all(|sphere| sphere.mana == 1_083));
    assert_eq!(session.world_objects().castle().expect("Castle").mana, 1_002);
    assert_eq!(
        session
            .world_objects()
            .events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    EconomyEvent::ManaSphereSpawned {
                        source_entity_index,
                        mana: 1_083,
                        ..
                    } if *source_entity_index == castle_slot
                )
            })
            .count(),
        6
    );

    // NewEvent uses the post-pass global stream for every allocated slot;
    // sub_5FD00 advances each new sphere RNG exactly once and advances the
    // Castle RNG twice per sphere for radius then yaw.
    let global_after = next_rng32(global_before);
    for sphere in new_spheres {
        let seed = sphere.source_entity_index.wrapping_add(global_after as u16);
        let one_draw = next_rng16(seed);
        let two_draws = next_rng16(one_draw);
        assert_eq!(sphere.entity_rng, one_draw);
        assert_ne!(sphere.entity_rng, two_draws);
    }
    let mut expected_source_rng = source_rng_before;
    for _ in 0..12 {
        expected_source_rng = next_rng16(expected_source_rng);
    }
    assert_eq!(
        session.world_objects().source_rng.get(&castle_slot),
        Some(&expected_source_rng)
    );
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);

    // Insufficient mana does not enter the overflow allocator even though
    // the same qualified ordinary root route is visited.
    let mut no_overflow = inspection
        .level2_reset_session()
        .expect("qualified Level 2 reset session");
    let no_overflow_slot = no_overflow
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("no-overflow Castle");
    let no_overflow_before = no_overflow.world_objects().spheres().len();
    {
        let mut economy_view = no_overflow.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("no-overflow Castle");
        castle.level = 1;
        castle.phase = 0;
        castle.mana = 1_000;
        castle.mana_capacity = 1_000;
    }
    no_overflow.select_campaign_entry_stage();
    no_overflow.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        no_overflow.world_objects().spheres().len(),
        no_overflow_before,
        "sub_5FD00 does not allocate without excess mana"
    );
    assert_eq!(
        no_overflow
            .world_objects()
            .castle()
            .expect("no-overflow Castle")
            .mana,
        1_000
    );
    assert!(no_overflow.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Castle { source_slot, .. }
            if *source_slot == no_overflow_slot
    )));
}

#[test]
fn level_two_applyevents_terminal_reclaims_castle_children() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("ApplyEvents terminal-reclaim session");
    let baseline_hash = session.world_objects().reset_hash();
    // ApplyEvents terminally advances/reclaims class-10 models 43 and 79
    // through the same final matrix as models 41/42. Model 79/action
    // 0x56 is a live callback only when the action-table route dispatches
    // that specific action; this direct matrix test uses the terminal
    // action value and proves both source models are covered.
    let models = [41_u8, 42, 43, 79];
    let expected_count = models.len();
    let (slots, free_before) = {
        let mut economy = session.fixture_world_objects_mut();
        let mut slots = Vec::with_capacity(expected_count);
        for (ordinal, model) in models.iter().copied().enumerate() {
            let source_entity_index = economy
                .allocate_slot()
                .expect("ApplyEvents terminal child slot");
            let child = CastleChild {
                source_entity_index,
                entity_rng: economy.new_event_rng(source_entity_index),
                id_entity_index: 111,
                source_class: 10,
                parent_entity_index: 111,
                owner_entity_index: 111,
                player_entity_index: 111,
                position: Position {
                    x: 0x1000 + (ordinal as u16) * 0x100,
                    y: 0x2000,
                    z: 0,
                },
                axis_position: Position::default(),
                model,
                action: 0,
                mana: 0,
                max_mana: 0,
                life: CASTLE_CHILD_DEFAULT_MAX_LIFE,
                max_life: CASTLE_CHILD_DEFAULT_MAX_LIFE,
                speed: CASTLE_CHILD_DEFAULT_SPEED,
                target_sphere_slot: 0,
                pending_damage: 0,
                pending_attacker_entity_index: 0,
                damage_attacker_entity_index: 0,
                killer_entity_index: 0,
                source_byte_3e: source_entity_index as u8,
                source_byte_39: 0,
                source_byte_3b: 0,
                cave_collision_cooldown: 0,
                source_dword_10: 0,
                source_word_2e: 0,
                construction_target_height: 0,
                source_subspell_index: 0,
                yaw: 0,
                roll: 0,
                visual_index: 0,
                control_flags: 0,
                chain_previous_slot: 0,
                chain_next_slot: 0,
                source_byte_43: 0,
                source_word_4a: 0,
                active: true,
            };
            economy.sync_castle_child_map(child);
            slots.push(source_entity_index);
            economy.castle_children.push(child);
        }
        (slots, economy.slots.free_slots.len())
    };
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == slots[0])
        .expect("wrong class/model guard child")
        .model = 15;
    assert!(!session.fixture_world_objects_mut().step_castle_child_terminal_slot(slots[0]));
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == slots[0])
        .expect("restore class/model guard child")
        .model = models[0];
    for (index, slot) in slots.iter().enumerate() {
        let reclaimed = session
            .fixture_world_objects_mut()
            .applyevents_terminal_reclaim_castle_child(*slot)
            .expect("ApplyEvents no-callback row returns its source write");
        assert_eq!(
            reclaimed.source_byte_3e,
            (*slot as u8).wrapping_add(1),
            "ApplyEvents advances the admitted class-10 epilogue before reclaim"
        );
        assert!(
            session
                .world_objects()
                .castle_children()
                .iter()
                .all(|child| child.source_entity_index != *slot)
        );
        assert!(
            !session
                .world_objects()
                .map_chains()
                .linked_entity_indices()
                .contains(slot)
        );
        assert_eq!(
            session.world_objects().slots.free_slots.len(),
            free_before + index + 1
        );
    }
    assert!(!session.fixture_world_objects_mut().step_castle_child_terminal_slot(slots[0]));
    assert!(session.world_objects().castle_children().is_empty());
    for slot in slots.iter().rev() {
        assert_eq!(session.fixture_world_objects_mut().allocate_slot(), Some(*slot));
    }
    assert_eq!(session.world_objects().slots.free_slots.len(), free_before);
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}

#[test]
fn level_two_castle_outer_turn_sub5ff50_transforms_dead_excess_and_reclaims_following_pass() {
    let package = level_two_fixture_path();
    let inspection = NativeWorld::inspect_level2(&package).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 reset session");
    let baseline_hash = session.world_objects().reset_hash();
    let _castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("sub_5FF50 Castle");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.level = 1;
        castle.phase = 0;
        castle.mana = 0;
        castle.mana_capacity = 5_000;
    }
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let defender_slot = session.world_objects().castle().expect("Castle").defender_slots[0];
    assert_ne!(defender_slot, 0);
    let dead_position = Position {
        x: 4_096,
        y: 0,
        z: 0,
    };
    let dead_rng = {
        let mut economy = session.fixture_world_objects_mut();
        let defender = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("live Castle defender");
        defender.life = -1;
        defender.mana = 321;
        defender.position = dead_position;
        defender.target_sphere_slot = 0;
        defender.entity_rng
    };
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Castle")
        .phase = 0;
    let global_before_death = session.world_objects().global_rng;
    let free_before_death = session.world_objects().free_slot_count();

    // The root's ordinary action-4 callback reaches sub_5FF50. A valid
    // dead holder becomes one normal TransformEntityToManaSphere(false)
    // sphere, clears its raw relation, and remains hidden but allocated
    // for the rest of this source pass.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .copied()
        .expect("dead defender remains until following source boundary");
    assert!(hidden.active);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(hidden.player_entity_index, 0);
    assert_eq!(hidden.entity_rng, next_rng16(dead_rng));
    assert!(!session.world_objects().slots.free_slots.contains(&defender_slot));
    assert!(session.world_objects().map_chains().is_linked(defender_slot));
    assert_eq!(
        session.world_objects().free_slot_count(),
        free_before_death.saturating_sub(1),
        "the transformed sphere consumes one slot while the hidden holder remains allocated"
    );
    assert_eq!(session.world_objects().source_owner(defender_slot), 0);
    assert_eq!(
        session.world_objects().castle().expect("Castle").defender_slots[0],
        0
    );
    let transformed = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| {
            sphere.active
                && sphere.source_entity_index != defender_slot
                && sphere.owner_entity_index == 111
                && sphere.mana == 321
        })
        .copied()
        .expect("dead defender mana sphere");
    let global_after_death = next_rng32(global_before_death);
    let sphere_seed = transformed
        .source_entity_index
        .wrapping_add(global_after_death as u16);
    assert_eq!(
        transformed.entity_rng,
        next_rng16(next_rng16(sphere_seed)),
        "TransformEntityToManaSphere keeps its death-path two-draw sphere RNG"
    );
    assert!(session.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                source_entity_index,
                mana: 321,
                ..
            } if *source_entity_index == defender_slot
        )
    }));

    // Force the next ordinary root visit to the stage-0 target so the
    // following source-boundary reclaim is observed without immediately
    // allocating a replacement holder into the just-freed slot.
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("Castle")
        .level = 0;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .all(|child| child.source_entity_index != defender_slot)
    );
    assert!(session.world_objects().slots.free_slots.contains(&defender_slot));
    assert!(!session.world_objects().map_chains().is_linked(defender_slot));
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);

    // A zero-mana holder takes the same valid dead-holder branch, but the
    // pinned TransformEntityToManaSphere(false) returns before its raw
    // player relation write. The relation therefore remains nonzero for
    // the hidden interval; exact typed/owner/id identity, rather than a
    // cleared relation, drives the following source-boundary reclaim.
    let mut zero_mana = inspection
        .level2_reset_session()
        .expect("qualified zero-mana Level 2 reset session");
    let zero_castle_slot = zero_mana
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("zero-mana Castle");
    {
        let mut economy_view = zero_mana.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.level = 1;
        castle.phase = 0;
        castle.mana = 0;
        castle.mana_capacity = 5_000;
    }
    zero_mana.select_campaign_entry_stage();
    zero_mana.step_outer_turn(PlayerCommand::default(), 0);
    let zero_slot = zero_mana
        .world_objects()
        .castle()
        .expect("zero-mana Castle")
        .defender_slots[0];
    let (zero_rng, zero_player_relation, zero_free_slots, zero_event_count) = {
        let mut economy = zero_mana.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == zero_slot)
            .expect("zero-mana defender");
        child.life = -1;
        child.mana = 0;
        child.position = Position {
            x: 4_096,
            y: 0,
            z: 0,
        };
        child.target_sphere_slot = 0;
        (
            child.entity_rng,
            child.player_entity_index,
            economy.free_slot_count(),
            economy.events.len(),
        )
    };
    assert_ne!(zero_player_relation, 0);
    zero_mana
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("zero-mana Castle")
        .phase = 0;
    zero_mana.step_outer_turn(PlayerCommand::default(), 0);
    let hidden_zero = zero_mana
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == zero_slot)
        .copied()
        .expect("zero-mana holder remains hidden until following source boundary");
    assert!(hidden_zero.active);
    assert_ne!(hidden_zero.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(hidden_zero.player_entity_index, zero_player_relation);
    assert_eq!(hidden_zero.entity_rng, zero_rng);
    assert_eq!(zero_mana.world_objects().free_slot_count(), zero_free_slots);
    assert!(zero_mana.world_objects().map_chains().is_linked(zero_slot));
    assert_eq!(
        zero_mana
            .world_objects()
            .castle()
            .expect("zero-mana Castle")
            .defender_slots[0],
        0
    );
    assert!(
        zero_mana.world_objects().events()[zero_event_count..]
            .iter()
            .all(|event| {
                !matches!(
                    event,
                    EconomyEvent::ManaSphereSpawned {
                        source_entity_index,
                        ..
                    } if *source_entity_index == zero_slot
                )
            })
    );

    zero_mana
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("zero-mana Castle")
        .level = 0;
    zero_mana.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        zero_mana
            .world_objects()
            .castle_children()
            .iter()
            .all(|child| child.source_entity_index != zero_slot)
    );
    assert!(zero_mana.world_objects().slots.free_slots.contains(&zero_slot));
    assert!(!zero_mana.world_objects().map_chains().is_linked(zero_slot));
    assert!(zero_mana.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Castle { source_slot, .. }
            if *source_slot == zero_castle_slot
    )));

    // The unused relation tail takes the same valid-holder transform
    // branch. Build two source defenders through the ordinary root route,
    // then lower the stage so the second relation becomes excess.
    let mut excess = inspection
        .level2_reset_session()
        .expect("qualified Level 2 reset session");
    let excess_castle_slot = excess
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("excess-holder Castle");
    {
        let mut economy_view = excess.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("Castle");
        castle.level = 4;
        castle.phase = 0;
    }
    excess.select_campaign_entry_stage();
    excess.step_outer_turn(PlayerCommand::default(), 0);
    let (primary_excess_slot, excess_slot) = {
        let castle = excess.world_objects().castle().expect("excess-holder Castle");
        (castle.defender_slots[0], castle.defender_slots[1])
    };
    assert_ne!(primary_excess_slot, 0);
    assert_ne!(excess_slot, 0);
    {
        let mut economy = excess.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("excess-holder Castle");
        castle.level = 1;
        castle.phase = 0;
        let holder = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == excess_slot)
            .expect("valid excess holder");
        holder.mana = 222;
        holder.position = Position {
            x: 4_096,
            y: 0,
            z: 0,
        };
        holder.target_sphere_slot = 0;
    }
    excess.step_outer_turn(PlayerCommand::default(), 0);
    let hidden_excess = excess
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == excess_slot)
        .copied()
        .expect("excess holder remains until following source boundary");
    assert!(hidden_excess.active);
    assert_ne!(hidden_excess.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(hidden_excess.player_entity_index, 0);
    assert!(excess.world_objects().map_chains().is_linked(excess_slot));
    assert_eq!(
        excess
            .world_objects()
            .castle()
            .expect("excess-holder Castle")
            .defender_slots,
        [primary_excess_slot, 0, 0]
    );
    assert!(excess.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                source_entity_index,
                mana: 222,
                ..
            } if *source_entity_index == excess_slot
        )
    }));
    excess
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("excess-holder Castle")
        .level = 0;
    excess.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        excess
            .world_objects()
            .castle_children()
            .iter()
            .all(|child| child.source_entity_index != excess_slot)
    );
    assert!(excess.world_objects().slots.free_slots.contains(&excess_slot));
    assert!(excess.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Castle { source_slot, .. }
            if *source_slot == excess_castle_slot
    )));

    // A wrong relation must not release a live non-defender row. The
    // relation slot is authoritative for selection, but the class/model/
    // action predicate is authoritative for the Transform branch.
    let mut wrong = inspection
        .level2_reset_session()
        .expect("qualified Level 2 reset session");
    let wrong_castle_slot = wrong
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("wrong-relation Castle");
    wrong
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("wrong-relation Castle")
        .level = 1;
    wrong
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("wrong-relation Castle")
        .phase = 0;
    wrong.select_campaign_entry_stage();
    wrong.step_outer_turn(PlayerCommand::default(), 0);
    let wrong_slot = wrong
        .world_objects()
        .castle()
        .expect("wrong-relation Castle")
        .defender_slots[0];
    {
        let mut economy = wrong.fixture_world_objects_mut();
        let child = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == wrong_slot)
            .expect("wrong-relation holder");
        child.source_class = 10;
        child.model = 42;
        child.action = 44;
        economy
            .castle
            .first_mut()
            .expect("wrong-relation Castle")
            .phase = 0;
    }
    wrong.step_outer_turn(PlayerCommand::default(), 0);
    let wrong_child = wrong
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == wrong_slot)
        .copied()
        .expect("wrongly related live row is preserved");
    assert!(wrong_child.active);
    assert_eq!(
        (
            wrong_child.source_class,
            wrong_child.model,
            wrong_child.action
        ),
        (10, 42, 44)
    );
    assert_ne!(
        wrong
            .world_objects()
            .castle()
            .expect("wrong-relation Castle")
            .defender_slots[0],
        wrong_slot
    );
    assert!(!wrong.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                source_entity_index,
                ..
            } if *source_entity_index == wrong_slot
        )
    }));

    // A stale slot is cleared/replaced without dereferencing or freeing
    // an unrelated live row.
    wrong
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("stale-relation Castle")
        .defender_slots[0] = 0xdead;
    wrong
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("stale-relation Castle")
        .phase = 0;
    wrong.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !wrong
            .world_objects()
            .castle_children()
            .iter()
            .any(|child| child.source_entity_index == 0xdead)
    );
    assert!(
        wrong
            .world_objects()
            .castle_children()
            .iter()
            .any(|child| child.source_entity_index == wrong_slot && child.active)
    );
    assert!(wrong.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Castle { source_slot, .. }
            if *source_slot == wrong_castle_slot
    )));
}

#[test]
fn level_two_castle_teardown_without_free_arena_only_restores_action() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("no-free teardown session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("no-free teardown Castle");
    let before_sphere_count = session.world_objects().spheres().len();
    let before_linked_entities = session.world_objects().map_chains().linked_entity_indices();
    let before_ground = session.canonical_terrain().planes.ground_heights.clone();
    let before_rng = session
        .world_objects()
        .source_rng
        .get(&castle_slot)
        .copied()
        .expect("live Castle source RNG");
    {
        let mut economy = session.fixture_world_objects_mut();
        economy.slots.free_slots.clear();
        let castle = economy.castle.first_mut().expect("no-free teardown Castle");
        castle.action = 6;
        castle.level = 2;
    }
    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let castle = session.world_objects().castle().expect("gated Castle");
    assert_eq!((castle.action, castle.level), (4, 2));
    assert_eq!(
        session.world_objects().source_rng.get(&castle_slot).copied(),
        Some(before_rng)
    );
    assert_eq!(
        session.world_objects().spheres().len(),
        before_sphere_count,
        "no-free teardown cannot manufacture an overflow sphere"
    );
    assert_eq!(
        session.world_objects().map_chains().linked_entity_indices(),
        before_linked_entities,
        "no-free teardown cannot mutate the source map arena"
    );
    assert_eq!(
        session.canonical_terrain().planes.ground_heights,
        before_ground
    );
    assert!(
        !session
            .world_objects()
            .events()
            .iter()
            .any(|event| matches!(event, EconomyEvent::CastleStageDestroyed { .. }))
    );
}

#[test]
fn level_two_castle_teardown_and_allocator_failure_are_exact() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("no-free teardown session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("no-free teardown Castle");
    let before_ground = session.canonical_terrain().planes.ground_heights.clone();
    let before_rng = session
        .world_objects()
        .source_rng
        .get(&castle_slot)
        .copied()
        .expect("live Castle source RNG");
    let before_phase = session.world_objects().castle().expect("Castle").phase;
    {
        let mut economy = session.fixture_world_objects_mut();
        economy.slots.free_slots.clear();
        let castle = economy.castle.first_mut().expect("no-free teardown Castle");
        castle.action = 6;
        castle.level = 2;
    }
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == castle_slot
        )
    }));
    let castle = session.world_objects().castle().expect("gated Castle");
    assert_eq!((castle.action, castle.level), (4, 2));
    assert_eq!(castle.phase, before_phase.wrapping_add(1));
    assert_eq!(
        session.world_objects().source_rng.get(&castle_slot).copied(),
        Some(before_rng)
    );
    assert_eq!(
        session.canonical_terrain().planes.ground_heights,
        before_ground
    );
    assert!(!session.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::CastleDestructionSound { source_entity_index, .. }
                | EconomyEvent::CastleStageDestroyed { source_entity_index, .. }
                | EconomyEvent::CastleDestroyed { source_entity_index, .. }
                if *source_entity_index == castle_slot
        )
    }));

    // `sub_49F90` rebuilds the free arena when an inactive typed row was
    // omitted from the fast free stack.  The retry must reuse that row,
    // keep the live Castle distinct, and leave exactly one committed
    // overflow sphere rather than leaking or colliding with a slot.
    let mut rebuild = inspection
        .level2_reset_session()
        .expect("allocator-rebuild session");
    // Materialize one-time authored sources before restricting the free
    // arena. The callback under test must be the sole consumer of the row
    // reclaimed by the next UpdateEntities prologue.
    rebuild.select_campaign_entry_stage();
    rebuild.step_outer_turn(PlayerCommand::default(), 0);
    let rebuild_castle_slot = rebuild
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("allocator-rebuild Castle");
    let stale_slot = {
        let mut economy = rebuild.fixture_world_objects_mut();
        let stale_id = economy
            .spawn_mana_sphere_from_death(52, Position::default(), 0, 0x9876, 1, 111)
            .expect("stale typed sphere");
        let stale_slot = u16::try_from(stale_id).expect("stale sphere source slot");
        let stale = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == stale_slot)
            .expect("stale typed sphere row");
        stale.active = false;
        let stale_position = stale.position;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: stale_slot,
                active: false,
                x: stale_position.x,
                y: stale_position.y,
            })
            .expect("unlink stale typed sphere");
        stale_slot
    };
    // Controlled stale projection of the retired generation. The scheduled
    // Castle overflow constructor must own the reused address completely;
    // this packet is not a produced gameplay sphere or earned-mana proof.
    {
        let raw = &mut rebuild.session.state.live.arena.entities[usize::from(stale_slot)];
        raw.active = true;
        raw.class = 10;
        raw.model = 39;
        raw.next_relation = Some(rebuild_castle_slot);
    }
    {
        let mut economy = rebuild.fixture_world_objects_mut();
        economy.slots.free_slots.clear();
        let castle = economy
            .castle
            .first_mut()
            .expect("allocator-rebuild Castle");
        castle.mana = 2_000;
        castle.mana_capacity = 1_000;
        castle.action = 4;
        castle.phase = 0;
    }
    rebuild.step_outer_turn(PlayerCommand::default(), 0);
    assert!(rebuild.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == rebuild_castle_slot
        )
    }));
    assert_ne!(stale_slot, rebuild_castle_slot);
    let reused_raw = &rebuild.session.state.live.arena.entities[usize::from(stale_slot)];
    assert!(!reused_raw.active);
    assert_eq!(
        reused_raw.class, 0,
        "NewEvent retires the prior raw generation"
    );
    assert_eq!(
        reused_raw.next_relation, None,
        "NewEvent resets the old intrusive successor"
    );
    assert!(
        rebuild
            .world_objects()
            .spheres
            .iter()
            .any(|sphere| sphere.active && sphere.source_entity_index == stale_slot)
    );
    assert!(
        rebuild.world_objects().map_chains().is_linked(stale_slot),
        "sub_5FD00 CopyEntityPosition relinks a rebuilt overflow sphere"
    );
    assert!(!rebuild.world_objects().slots.free_slots.contains(&stale_slot));
    assert!(
        !rebuild
            .world_objects()
            .slots
            .free_slots
            .contains(&rebuild_castle_slot)
    );
    assert_eq!(
        rebuild
            .world_objects()
            .spheres
            .iter()
            .filter(|sphere| sphere.active && sphere.source_entity_index == stale_slot)
            .count(),
        1
    );

    // `sub_613D0` follows only the old controller successor chain.  A
    // planted defender and an auxiliary tail row with the same parent
    // must survive into the existing post-downgrade maintenance walk.
    let mut chain = inspection
        .level2_reset_session()
        .expect("controller-chain teardown session");
    chain.select_campaign_entry_stage();
    let castle_family_counts = |economy: &WorldObjectState| {
        (
            economy
                .castle_children()
                .iter()
                .filter(|child| child.active && child.model == 79)
                .count(),
            economy
                .castle_children()
                .iter()
                .filter(|child| child.active && child.model == 3 && child.action == 9)
                .count(),
            economy
                .castle_defenders()
                .iter()
                .filter(|child| child.active)
                .count(),
        )
    };
    let baseline_hash = chain.campaign_state_hash();
    let baseline_terrain_hash = chain.terrain_hash();
    let baseline_free_count = chain.world_objects().slots.free_slots.len();
    let baseline_family_counts = castle_family_counts(chain.world_objects());
    let starting_holder_slots =
        chain.shared_spells().local_player.enabled_spell_holders[..4].to_vec();
    assert_eq!(
        starting_holder_slots,
        vec![115, 116, 117, 118],
        "qualified direct-start materialization must retain source holder order"
    );
    assert!(
        starting_holder_slots
            .iter()
            .all(|slot| !chain.world_objects().slots.free_slots.contains(slot)),
        "shared-spell holder slots are baseline-owned and cannot re-enter the economy free stack"
    );
    let allocator_baseline = chain.world_objects().slots.free_slots.clone();
    let chain_castle_slot = chain
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("controller-chain Castle");
    assert_eq!(
        Some(chain_castle_slot),
        allocator_baseline.last().copied(),
        "Castle allocation must consume the lowest post-holder source slot"
    );
    assert!(
        chain
            .fixture_world_objects_mut()
            .start_castle_construction(chain_castle_slot)
    );
    assert!(chain.fixture_world_objects_mut().step_castle_action(chain_castle_slot));
    {
        let mut economy = chain.fixture_world_objects_mut();
        assert!(economy.set_castle_controller_coefficient(2, 0x2a));
        let castle = economy.castle.first_mut().expect("stage-two Castle");
        castle.action = 5;
        castle.build_state = 0;
        castle.level = 1;
        for child in &mut economy.castle_children {
            if child.parent_entity_index == chain_castle_slot && child.model == 42 {
                child.active = false;
            }
        }
    }
    assert!(chain.fixture_world_objects_mut().step_castle_action(chain_castle_slot));
    let old_controller_slots = {
        let castle = chain.world_objects().castle().expect("stage-two Castle");
        let count = usize::from(castle.controller_chain_count);
        assert_eq!(count, 4);
        castle.controller_chain_slots[..count].to_vec()
    };
    let old_controller_generations = old_controller_slots
        .iter()
        .map(|slot| (*slot, chain.world_objects().slot_generation(*slot)))
        .collect::<BTreeMap<_, _>>();
    assert!(
        old_controller_slots
            .iter()
            .all(|slot| allocator_baseline.contains(slot) && !starting_holder_slots.contains(slot)),
        "controller rows must come from the economy baseline, never from holder slots"
    );
    assert_eq!(
        chain
            .world_objects()
            .castle_children()
            .iter()
            .filter(|child| {
                child.active
                    && child.model == 79
                    && child.source_word_4a == 2
                    && old_controller_slots.contains(&child.source_entity_index)
            })
            .count(),
        4
    );
    chain.select_campaign_entry_stage();
    {
        let mut economy = chain.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("stage-two Castle");
        // Keep the real stage-two controller chain while selecting the
        // source maintenance tail that owns model-15 rows. This is only
        // branch setup; the production maintenance helper creates the
        // rows here, while teardown alone uses the ordinary Level 2
        // source cursor, which also observes terminal auxiliary cleanup.
        castle.level = 3;
        castle.action = 4;
        castle.timer = 0;
        castle.phase &= !1;
        castle.auxiliary_cooldown = 0;
        castle.mana = castle.mana_capacity + 1_000;
    }
    chain
        .fixture_world_objects_mut()
        .maintain_castle_defenders(chain_castle_slot);
    let (defender_slots, auxiliary_slots) = {
        let castle = chain.world_objects().castle().expect("stage-two Castle");
        let defender_count = usize::from(castle.defender_count);
        let auxiliary_count = usize::from(castle.auxiliary_count);
        (
            castle.defender_slots[..defender_count]
                .iter()
                .copied()
                .filter(|slot| *slot != 0)
                .collect::<Vec<_>>(),
            castle.auxiliary_slots[..auxiliary_count]
                .iter()
                .copied()
                .filter(|slot| *slot != 0)
                .collect::<Vec<_>>(),
        )
    };
    assert!(!defender_slots.is_empty());
    assert!(!auxiliary_slots.is_empty());
    let auxiliary_generations = auxiliary_slots
        .iter()
        .map(|slot| (*slot, chain.world_objects().slot_generation(*slot)))
        .collect::<BTreeMap<_, _>>();
    let auxiliary_source_bytes = auxiliary_slots
        .iter()
        .map(|slot| {
            (
                *slot,
                chain
                    .world_objects()
                    .castle_defenders()
                    .iter()
                    .find(|child| child.source_entity_index == *slot)
                    .expect("live auxiliary before teardown")
                    .source_byte_3e,
            )
        })
        .collect::<BTreeMap<_, _>>();
    for slot in defender_slots.iter().chain(auxiliary_slots.iter()) {
        assert!(chain.world_objects().map_chains().is_linked(*slot));
    }
    {
        let mut economy_view = chain.fixture_world_objects_mut();
        let castle = economy_view.castle.first_mut().expect("stage-two Castle");
        castle.action = 6;
        castle.level = 2;
        castle.life = -1;
    }
    chain.step_outer_turn(PlayerCommand::default(), 0);
    let castle = chain.world_objects().castle().expect("downgraded Castle");
    assert_eq!(castle.level, 1);
    assert!(
        chain
            .world_objects()
            .castle_children
            .iter()
            .all(|child| { !(child.active && child.model == 79 && child.source_word_4a == 2) })
    );
    assert!(defender_slots.iter().all(|slot| {
        chain
            .world_objects()
            .castle_children()
            .iter()
            .any(|child| child.active && child.source_entity_index == *slot)
            && chain.world_objects().map_chains().is_linked(*slot)
    }));
    for slot in &auxiliary_slots {
        assert!(chain.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::DynamicArena {
                    source_slot,
                    kind: ArenaObjectKind::CastleAuxiliary,
                    ..
                } if *source_slot == *slot
            )
        }));
        let auxiliary = chain
            .world_objects()
            .castle_defenders()
            .iter()
            .find(|child| child.active && child.source_entity_index == *slot)
            .expect("UpdateEntities retains and dispatches model-15 auxiliary");
        assert_eq!(
            chain.world_objects().slot_generation(*slot),
            auxiliary_generations
                .get(slot)
                .copied()
                .expect("auxiliary generation")
        );
        assert_eq!(
            auxiliary.source_byte_3e,
            auxiliary_source_bytes
                .get(slot)
                .copied()
                .expect("auxiliary source byte")
                .wrapping_add(1)
        );
        assert!(chain.world_objects().map_chains().is_linked(*slot));
        assert!(!chain.world_objects().slots.free_slots.contains(slot));
    }
    let live_rows = chain.world_objects().live_arena_cursor_rows();
    let old_slot_states = old_controller_slots
        .iter()
        .map(|slot| {
            (
                *slot,
                old_controller_generations
                    .get(slot)
                    .copied()
                    .expect("old controller generation"),
                live_rows
                    .iter()
                    .find(|row| row.source_slot == *slot)
                    .map(|row| (row.generation, row.kind)),
                chain.world_objects().slots.free_slots.contains(slot),
                chain.world_objects().map_chains().is_linked(*slot),
            )
        })
        .collect::<Vec<_>>();
    assert!(
        old_slot_states
            .iter()
            .all(|(_, old_generation, live, free, linked)| match live {
                None => *free && !*linked,
                Some((generation, kind)) => {
                    *generation != *old_generation
                        && !*free
                        && (*linked || matches!(kind, ArenaObjectKind::CastleChild))
                }
            }),
        "retired controller slots must be free or source-reused with a new generation: {old_slot_states:?}"
    );
    assert_ne!(chain.campaign_state_hash(), baseline_hash);
    assert_ne!(chain.world_objects().slots.free_slots.len(), baseline_free_count);
    assert_ne!(
        castle_family_counts(chain.world_objects()),
        baseline_family_counts
    );
    chain.reset();
    assert_eq!(chain.campaign_state_hash(), baseline_hash);
    assert_eq!(chain.terrain_hash(), baseline_terrain_hash);
    assert_eq!(chain.world_objects().slots.free_slots.len(), baseline_free_count);
    assert_eq!(
        castle_family_counts(chain.world_objects()),
        baseline_family_counts
    );

    // Exhaust every ordinary arena row while retaining two flagged rows.
    // All constructors use the global `NewEvent_4A050` chokepoint; the
    // generic death-burst producer is the discriminating consumer here.
    chain.select_campaign_entry_stage();
    let retry_castle_slot = chain
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("retry allocator Castle");
    {
        let mut economy = chain.fixture_world_objects_mut();
        let castle = economy.castle.first_mut().expect("retry allocator Castle");
        castle.level = 3;
        castle.action = 4;
        castle.phase &= !1;
        castle.auxiliary_cooldown = 0;
    }
    chain
        .fixture_world_objects_mut()
        .maintain_castle_defenders(retry_castle_slot);
    let retry_slot = chain
        .world_objects()
        .castle()
        .expect("retry allocator Castle")
        .auxiliary_slots[0];
    assert_ne!(retry_slot, 0);
    assert!(chain.world_objects().castle_defenders().iter().any(|child| {
        child.active
            && child.source_entity_index == retry_slot
            && child.control_flags & SOURCE_REPLACEABLE_FLAG != 0
            && child.origin == creatures::creature_15::DefenderOrigin::Castle(retry_castle_slot)
            && (
                child.target_view().class,
                child.target_view().model,
                child.target_view().parent,
            ) == (5, 15, 0)
    }));
    let preexisting_death_burst_slot = chain
        .fixture_world_objects_mut()
        .spawn_death_burst_from_death_with_id(retry_castle_slot, 111, Position::default())
        .expect("second flagged retry row");
    assert!(retry_slot < preexisting_death_burst_slot);
    assert_eq!(
        chain
            .world_objects()
            .castle_defenders()
            .iter()
            .filter(|child| { child.active && child.control_flags & SOURCE_REPLACEABLE_FLAG != 0 })
            .map(|child| child.source_entity_index)
            .chain(
                chain
                    .world_objects()
                    .death_bursts()
                    .iter()
                    .filter(|burst| {
                        burst.active && burst.control_flags & SOURCE_REPLACEABLE_FLAG != 0
                    })
                    .map(|burst| burst.source_entity_index),
            )
            .collect::<Vec<_>>(),
        vec![retry_slot, preexisting_death_burst_slot]
    );
    let ordinary_slots = chain.world_objects().slots.free_slots.len();
    let filled_rows = {
        let mut economy = chain.fixture_world_objects_mut();
        for _ in 0..ordinary_slots {
            assert!(
                economy
                    .spawn_mana_sphere_from_death(52, Position::default(), 0, 0x9876, 1, 111)
                    .is_some()
            );
        }
        ordinary_slots
    };
    assert_eq!(filled_rows, ordinary_slots);
    assert_eq!(filled_rows + 4, baseline_free_count);
    assert!(chain.world_objects().slots.free_slots.is_empty());
    let death_burst_count = chain.world_objects().death_bursts().len();
    let retry_generation_before = chain.world_objects().slot_generation(retry_slot);
    let retry_global_rng = chain.world_objects().global_rng;
    let consumed_slot = chain
        .fixture_world_objects_mut()
        .spawn_death_burst_from_death_with_id(retry_castle_slot, 111, Position::default())
        .expect("global retry allocator consumes Castle model-15 row");
    assert_eq!(consumed_slot, retry_slot);
    assert_eq!(chain.world_objects().death_bursts().len(), death_burst_count + 1);
    let replacement_burst = chain
        .world_objects()
        .death_bursts()
        .iter()
        .find(|burst| burst.active && burst.source_entity_index == retry_slot)
        .expect("replacement death burst");
    assert_eq!(
        replacement_burst.entity_rng,
        retry_slot.wrapping_add(retry_global_rng as u16)
    );
    assert_ne!(
        chain.world_objects().slot_generation(retry_slot),
        retry_generation_before
    );
    assert!(!chain.world_objects().slots.values.contains_key(&retry_slot));
    assert!(
        !chain
            .world_objects()
            .castle_defenders()
            .iter()
            .any(|child| { child.active && child.source_entity_index == retry_slot })
    );
    assert_eq!(
        chain
            .world_objects()
            .castle()
            .expect("retry allocator Castle")
            .auxiliary_slots[0],
        retry_slot
    );
    assert!(chain.world_objects().map_chains().is_linked(retry_slot));
    assert!(chain.world_objects().slots.free_slots.is_empty());

    // `sub_5FF50` owns the stale Castle relation cleanup; allocation must
    // leave it visible until that production maintenance walk runs.
    chain
        .fixture_world_objects_mut()
        .maintain_castle_defenders(retry_castle_slot);
    assert_eq!(
        chain
            .world_objects()
            .castle()
            .expect("retry allocator Castle")
            .auxiliary_slots[0],
        0
    );

    chain.reset();
    assert_eq!(chain.campaign_state_hash(), baseline_hash);
    assert_eq!(chain.terrain_hash(), baseline_terrain_hash);
    assert_eq!(chain.world_objects().slots.free_slots.len(), baseline_free_count);
    assert_eq!(
        castle_family_counts(chain.world_objects()),
        baseline_family_counts
    );

    // Source `sub_49F90` orders every flagged live row by arena slot, not
    // by producer family. A lower authored model-6 row must therefore
    // beat the later Castle model-15 auxiliary when the generic death
    // burst constructor reaches the shared NewEvent fallback.
    chain.select_campaign_entry_stage();
    let lower_model6 = chain
        .fixture_world_objects_mut()
        .allocate_authored_model6(361, Position::default())
        .expect("lower flagged authored model-6 row");
    let lower_model6_slot = lower_model6.source_entity_index;
    let lower_model6_rng = chain
        .world_objects()
        .source_rng
        .get(&lower_model6_slot)
        .copied()
        .expect("authored model-6 source RNG");
    assert_eq!(
        chain.world_objects().source_rng.get(&lower_model6_slot),
        Some(&lower_model6_rng)
    );
    let lower_model6_generation = chain.world_objects().slot_generation(lower_model6_slot);
    let lower_castle_slot = chain
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("lower-slot discriminator Castle");
    {
        let mut economy = chain.fixture_world_objects_mut();
        let castle = economy
            .castle
            .first_mut()
            .expect("lower-slot discriminator Castle");
        castle.level = 3;
        castle.action = 4;
        castle.phase &= !1;
        castle.auxiliary_cooldown = 0;
    }
    chain
        .fixture_world_objects_mut()
        .maintain_castle_defenders(lower_castle_slot);
    let lower_case_auxiliary_slot = chain
        .world_objects()
        .castle()
        .expect("lower-slot discriminator Castle")
        .auxiliary_slots[0];
    assert_ne!(lower_case_auxiliary_slot, 0);
    assert!(lower_model6_slot < lower_case_auxiliary_slot);
    assert_eq!(
        chain
            .world_objects()
            .authored_model6
            .iter()
            .filter(|source| {
                source.active
                    && source.source_entity_index == lower_model6_slot
                    && source.control_flags & SOURCE_REPLACEABLE_FLAG != 0
            })
            .count(),
        1
    );
    assert!(chain.world_objects().castle_defenders().iter().any(|child| {
        child.active
            && child.source_entity_index == lower_case_auxiliary_slot
            && child.control_flags & SOURCE_REPLACEABLE_FLAG != 0
    }));
    chain.fixture_world_objects_mut().slots.free_slots.clear();
    let replacement_global_rng = chain.world_objects().global_rng;
    let consumed_slot = chain
        .fixture_world_objects_mut()
        .spawn_death_burst_from_death_with_id(lower_castle_slot, 111, Position::default())
        .expect("global fallback consumes lower authored model-6 row");
    assert_eq!(consumed_slot, lower_model6_slot);
    assert_eq!(
        chain
            .world_objects()
            .authored_model6
            .iter()
            .filter(|source| source.source_entity_index == lower_model6_slot)
            .count(),
        0,
        "typed authored model-6 row was evicted in place"
    );
    assert!(
        chain.world_objects().castle_defenders().iter().any(|child| {
            child.active && child.source_entity_index == lower_case_auxiliary_slot
        })
    );
    let replacement_burst = chain
        .world_objects()
        .death_bursts()
        .iter()
        .find(|burst| burst.active && burst.source_entity_index == lower_model6_slot)
        .expect("replacement death burst at authored model-6 slot");
    assert_eq!(
        replacement_burst.entity_rng,
        lower_model6_slot.wrapping_add(replacement_global_rng as u16)
    );
    assert_eq!(
        chain.world_objects().source_rng.get(&lower_model6_slot),
        None,
        "eviction clears the old authored model-6 source RNG"
    );
    assert_eq!(
        chain.world_objects().slots.values.get(&lower_model6_slot),
        None,
        "eviction clears the old slot RNG"
    );
    assert_ne!(
        chain.world_objects().slot_generation(lower_model6_slot),
        lower_model6_generation
    );
    assert!(chain.world_objects().map_chains().is_linked(lower_model6_slot));
    assert_eq!(
        chain
            .world_objects()
            .castle()
            .expect("lower-slot discriminator Castle")
            .auxiliary_slots[0],
        lower_case_auxiliary_slot,
        "Castle auxiliary relation remains until sub_5FF50 maintenance"
    );
    chain
        .fixture_world_objects_mut()
        .maintain_castle_defenders(lower_castle_slot);
    assert_eq!(
        chain
            .world_objects()
            .castle()
            .expect("lower-slot discriminator Castle")
            .auxiliary_slots[0],
        lower_case_auxiliary_slot,
        "maintenance preserves the still-live higher Castle auxiliary"
    );
    chain.reset();
    assert_eq!(chain.campaign_state_hash(), baseline_hash);
    assert_eq!(chain.terrain_hash(), baseline_terrain_hash);
    assert_eq!(chain.world_objects().slots.free_slots.len(), baseline_free_count);
    assert_eq!(
        castle_family_counts(chain.world_objects()),
        baseline_family_counts
    );
}
