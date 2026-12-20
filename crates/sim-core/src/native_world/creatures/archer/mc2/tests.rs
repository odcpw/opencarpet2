use crate::native_world::tests::level_two_fixture_path;
use super::*;
use crate::native_world::{
    EconomyEvent, NativeWorld, heading_for_positions, next_rng32,
};

fn archer_position() -> Position {
    Position {
        x: 0x2800,
        y: 0x3100,
        z: 0,
    }
}

#[test]
fn relation_census_reads_the_first_live_occupant_again_after_each_callback() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let slot = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap()
        .source_entity_index;
    let actors = &mut session.arena.objects.authored_class5;
    let first = actors
        .iter()
        .position(|row| row.source_entity_index == slot)
        .unwrap();
    let mut replacement = actors[first].clone();
    replacement.life = 137;
    actors[first].life = 261;
    actors.push(replacement);
    for life in [261, 137] {
        let arena = session.source_arena();
        let relations = relations_in_arena(arena);
        assert!(relations.windows(2).all(|w| w[0].slot < w[1].slot));
        for row in &relations {
            assert_eq!(Some(row.target), target_in_arena(arena, row.slot));
        }
        let row = relations.iter().find(|row| row.slot == slot).unwrap();
        assert_eq!(row.target.life, life);
        session.arena.objects.authored_class5[first].active = false;
    }
}

#[test]
fn projectile_collision_tracks_archer_particle_pose() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let source = session.fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position()).unwrap();
    let mut objects = session.fixture_world_objects_mut();
    let target = objects.fireball_collision_targets(&[]).into_iter()
        .find(|target| target.source_slot == source.source_entity_index).unwrap();
    assert_eq!((target.half_width, target.vertical_offset, target.half_height), (128, 125, 256));
    objects.authored_class5.iter_mut()
        .find(|row| row.source_entity_index == source.source_entity_index).unwrap()
        .particle_index = 206;
    let target = objects.fireball_collision_targets(&[]).into_iter()
        .find(|target| target.source_slot == source.source_entity_index).unwrap();
    assert_eq!((target.half_width, target.vertical_offset, target.half_height), (128, 120, 256));
}

fn empty_context(terrain: &SessionTerrain) -> ArcherActionContext<'_> {
    ArcherActionContext {
        terrain,
        visuals: MC2_ARCHER_ASSETS.visuals,
        control_flags: 4,
        pending_damage: 0,
        linked_head: 0,
        linked: &[],
        target: None,
        entities: &[],
        fallback_entities: &[],
        peers: &[],
        relations: &[],
        stage: ArcherStageState::default(),
        stage_runtime: None,
    }
}

#[test]
fn model_relation_rearm_respects_active_count_and_preserves_other_bytes() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut baseline = session.runtime().clone();
    // Configured source12870 bounds control: sentinel, holes, direct
    // pointers and dormant rows retain their exact state and encoding.
    let rows = [
        (4, 7),
        (4, 7),
        (7, 7),
        (3, 3),
        (5, 6),
        (9, 0xa7),
        (8, 4),
        (8, 6),
        (1, 7),
        (0, 7),
        (4, 6),
    ];
    for (index, (kind, flags)) in rows.into_iter().enumerate() {
        baseline.stage_variables[index].kind = kind;
        baseline.stage_variables[index].flags = flags as i8;
        baseline.bytes[392 + index * 12] = kind as u8;
        baseline.bytes[392 + index * 12 + 1] = flags;
    }
    for (count, changed) in [
        (0, &[][..]),
        (1, &[1][..]),
        (4, &[1, 4][..]),
        (5, &[1, 4, 5][..]),
        (10, &[1, 4, 5, 7, 10][..]),
    ] {
        let mut runtime = baseline.clone();
        assert!(runtime.set_active_stage_variable_count(count));
        let mut expected = runtime.clone();
        for &index in changed {
            expected.stage_variables[index].flags = match index {
                1 => 3,
                5 => 0xa3_u8 as i8,
                _ => 2,
            };
            expected.bytes[392 + index * 12 + 1] = expected.stage_variables[index].flags as u8;
        }
        runtime.rearm_model_relations();
        assert_eq!(runtime, expected, "source12870 active end {count}");
    }
}

#[test]
fn real_level_one_archers_attack_die_and_advance_their_absence_switch() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::native_world::Mc2DispatchEvent;
    use crate::PlayerCommand;
    use std::collections::BTreeMap;

    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night"),
        std::path::PathBuf::from,
    );
    let mut session = CampaignSession::open(&package, CampaignSelection::LEVEL1)
        .expect("the whole Level 1 owner campaign").simulation().clone();
    let player = session.state.entity_index;
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    // Declared player resources and progression; the original group,
    // targeting, damage, death and switch visits use the source scheduler.
    {
        let live = &mut session.session.state.live;
        live.arena.objects.owner_base_max_mana.insert(player, 50_000);
        live.arena.objects.rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        let health = live.shared_spells.player_entity.max_life;
        live.player_life = health;
        live.shared_spells.set_player_entity_life(health);
        live.shared_spells.set_local_player_mana_for_test(50_000);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_life(health);
        parent.set_mana(50_000);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        let parent = parent.clone();
        live.shared_spells.sync_player_entity_from_authority(&parent);
        live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = 50_000; }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 { break; }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    session.activate_authored_group_prerequisite_for_test(3).unwrap();
    let rows = [101_u16, 102, 103, 106];
    let roots = rows.map(|authored| {
        let root = session.world_objects().authored_class5().iter().find(|root|
            root.active && root.model == 4 && root.authored_index == authored)
            .expect("actual group3 Archer");
        let handle = session.source_arena().handle(root.source_entity_index).unwrap();
        let presentation = session.campaign_entity_presentations(0).unwrap().into_iter()
            .find(|view| view.entity_index == handle.source_slot).expect("Archer presentation");
        assert_eq!(presentation.render_parameter_index, root.particle_index);
        (handle, root.life)
    });
    let switch = session.world_objects().authored_switch_producers().iter()
        .find(|row| row.authored_index == 109 && row.active).copied()
        .expect("actual group3 Archer-absence switch");
    assert_eq!((switch.source_class, switch.model, switch.action, switch.stage_tag), (11, 17, 17, 11));
    let switch_handle = session.source_arena().handle(switch.source_entity_index).unwrap();
    let first = session.world_objects().authored_class5().iter().find(|row|
        row.source_entity_index == roots[0].0.source_slot).copied().unwrap();
    let mut encounter = first.position;
    crate::move_entity(&mut encounter, first.yaw, 0, 1536);
    encounter.z = encounter.z.max(session.canonical_terrain().ground_height(encounter).wrapping_add(256));
    session.set_entity_position(player, encounter).unwrap();
    let life_before = session.canonical_player_life_for_test();
    let player_handle = session.source_arena().handle(player).unwrap();
    let _ = session.take_archer_child_damage_receipts();
    let _ = take_archer_arrow_launch_receipts();
    let mut arrows = BTreeMap::<(u16, u32), u16>::new();
    let mut launches = BTreeMap::new();
    let mut accepted_arrow = None;
    let mut fallback = false;
    let mut player_hit = false;
    let mut reflection_audio = false;
    for turn in 0..180 {
        if turn >= 48 && !fallback && !player_hit
            && let Some(arrow) = session.world_objects().authored_class5_archer_children().iter().find(|arrow|
                arrow.active && arrow.drawing_enabled && arrow.word_0x96 == player
                    && arrows.contains_key(&(arrow.source_entity_index, arrow.slot_generation))).copied()
        {
            // Declared player-only interception of an already observed real arrow.
            let mut position = arrow.position;
            crate::move_entity(&mut position, arrow.yaw, arrow.pitch, arrow.actual_speed);
            session.set_entity_position(player, position).unwrap();
            fallback = true;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Archer attack dispatch turn={turn}: {:?}", session.dispatch_events());
        for arrow in session.world_objects().authored_class5_archer_children().iter().filter(|arrow|
            arrow.active && roots.iter().any(|(handle, _)| handle.source_slot == arrow.parent_entity_index))
        {
            assert_eq!((arrow.source_class, arrow.model, arrow.subspell_index, arrow.particle_index), (9, 13, 250, 195));
            if arrow.drawing_enabled && arrow.control_flags & 0x421 == 0 {
                let views = session.campaign_entity_presentations(0).unwrap();
                let mut sprites = views.iter().filter(|row| row.entity_index == arrow.source_entity_index);
                let view = sprites.next().expect("live arrow must be published");
                assert_eq!((view.source_id, view.position, view.yaw), (arrow.entity_id, arrow.position, arrow.yaw));
                assert_eq!((view.render_parameter_index, view.base_tmap, view.render_mode), (195, 105, 19));
                assert!(sprites.next().is_none(), "one sprite per arrow");
            }
            arrows.insert((arrow.source_entity_index, arrow.slot_generation), arrow.entity_id);
        }
        for (parent, child) in take_archer_arrow_launch_receipts() {
            launches.insert((child.source_slot, child.generation), parent);
        }
        let real_damage_receipts = session.take_archer_child_damage_receipts();
        if !reflection_audio {
            if let Some(arrow) = session.world_objects().authored_class5_archer_children().iter().find(|arrow|
                arrow.active && arrow.drawing_enabled && arrow.word_0x96 == player
                    && arrows.contains_key(&(arrow.source_entity_index, arrow.slot_generation))).copied()
            {
                // Preserve the actual source-launched arrow and use a
                // separate controlled protection/interception branch.
                let mut reflected = session.clone();
                for _ in 0..4 {
                    let Some(current) = reflected.world_objects().authored_class5_archer_children().iter()
                        .find(|row| row.active && row.source_entity_index == arrow.source_entity_index
                            && row.slot_generation == arrow.slot_generation).copied() else { break };
                    // Arrow collision tests the current position, not the
                    // predicted position used by its later movement.
                    let player_height_offset = reflected.entities()[usize::from(player)].array_yaw();
                    let mut position = current.position;
                    position.z = position.z.wrapping_add(current.collision_vertical_offset)
                        .wrapping_sub(player_height_offset);
                    reflected.set_entity_position(player, position).unwrap();
                    {
                        let live = &mut reflected.session.state.live;
                        let raw = &mut live.arena.entities[usize::from(player)];
                        raw.set_control_flags(raw.control_flags | 0x10);
                        let shared = &mut live.shared_spells.player_entity;
                        shared.set_control_flags(shared.control_flags | 0x10);
                        for row in &mut live.shared_spells.player_entities {
                            if row.index == player { row.set_control_flags(row.control_flags | 0x10); }
                        }
                    }
                    let audio_cursor = reflected.effect_journal().cursor(0).next_sequence;
                    reflected.step_outer_turn(PlayerCommand::default(), 0);
                    let records = reflected.effect_journal().records().iter()
                        .filter(|record| record.sequence >= audio_cursor).cloned().collect::<Vec<_>>();
                    let call = records.iter().any(|record| matches!(record.effect,
                        crate::campaign::journal::CampaignEffect::Dispatch(Mc2DispatchEvent::Economy {
                            event: EconomyEvent::PreparedSound { source_entity_index, entity_index,
                                player_index: -1, sound_id: 28 }, ..
                        }) if source_entity_index == arrow.source_entity_index && entity_index == player));
                    if call {
                        crate::campaign::journal::assert_unmuted_economy_sound_bridge_for(&records, 28, Some(player));
                        reflection_audio = true;
                        break;
                    }
                }
                // These test-only traces are thread-local; do not let a
                // cloned control furnish the real encounter's receipts.
                let _ = reflected.take_archer_child_damage_receipts();
                let _ = take_archer_arrow_launch_receipts();
            }
        }
        for receipt in real_damage_receipts {
            let key = (receipt.child.source_slot, receipt.child.generation);
            let expected_payload = if receipt.mailbox_before.1 == 0 { 250 }
                else { receipt.mailbox_before.0.wrapping_add(250) };
            if roots.iter().any(|(handle, _)| Some(*handle) == receipt.parent)
                && receipt.target == player_handle && receipt.payload == 250
                && launches.get(&key) == receipt.parent.as_ref()
                && arrows.get(&key) == Some(&receipt.attacker)
                && receipt.mailbox_after == (expected_payload, receipt.attacker)
            {
                accepted_arrow = Some(receipt);
            }
        }
        player_hit |= accepted_arrow.is_some_and(|receipt|
            session.world_objects().events().get(receipt.event_cursor..).is_some_and(|events|
                events.iter().any(|event| matches!(event,
                    EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage: 250, .. }
                        if *target_entity_index == player && receipt.attacker == *attacker_entity_index))));
        if player_hit { break; }
        if session.canonical_player_life_for_test() < 0 { break; }
    }
    assert!(reflection_audio, "a real source-launched Archer arrow must produce prepared reflection sound28");
    assert!(player_hit && session.canonical_player_life_for_test() < life_before,
        "ordinary Archer arrow must damage the player: arrows={arrows:?} launches={launches:?} accepted={accepted_arrow:?} fallback={fallback} life={}->{}",
        life_before, session.canonical_player_life_for_test());

    let holder = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 0).unwrap() as i8;
    let credit_before = session.world_objects().authored_bee_kill_census(player);
    let mut paid = 0;
    let mut damaged = [false; 4];
    let mut player_killer = [false; 4];
    let mut spheres = [false; 4];
    let mut bursts = [false; 4];
    let mut hidden = [false; 4];
    let mut reclaimed = [false; 4];
    let mut switch_hidden = false;
    let mut switch_reclaimed = false;
    let mut published = false;
    let mut timers = Vec::new();
    let mut trace = Vec::new();
    for turn in 0..1200 {
        let target = roots.iter().find_map(|(handle, _)| {
            if session.source_arena().handle(handle.source_slot) != Some(*handle) { return None; }
            session.world_objects().authored_class5().iter().find(|row|
                row.active && row.drawing_enabled && row.source_entity_index == handle.source_slot && row.life >= 0).copied()
        });
        let ready = session.shared_spells().pickup(holder).is_some_and(|row|
            row.active_value == 0 && session.shared_spells().player_entity().mana >= row.max_mana);
        let mut command = PlayerCommand::default();
        if let Some(target) = target.filter(|_| ready) {
            let yaw = 1024_i16;
            let mut launch = target.position;
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 384);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw.wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity) & 0x07ff;
            let hand = if parent.control_flags & 0x0100 != 0 { Some(parent_yaw.wrapping_sub(512)) }
                else if parent.control_flags & 0x0200 != 0 { Some(parent_yaw.wrapping_add(512)) } else { None };
            if let Some(hand) = hand { crate::move_entity(&mut position, hand.wrapping_add(1024), 0, 256); }
            let view = crate::native_world::source_target::read(session.source_arena(),
                crate::native_world::source_target::Context { collision_shapes: session.session.definition.collision_shapes(), ..Default::default() },
                target.source_entity_index).unwrap().expect("current Archer target");
            let centre = target.position.z.wrapping_add(view.collision.expect("Archer collision axes").vertical_offset);
            position.z = centre.wrapping_sub(parent.array_fov())
                .max(session.canonical_terrain().ground_height(position).wrapping_add(256))
                .max(session.canonical_terrain().ground_height(launch).wrapping_add(256));
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(launch,
                Position { z: centre, ..target.position });
            session.set_entity_position(player, position).unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand { opcode: 6, argument_1: fire_ui, flags: 0x40, ..PlayerCommand::default() };
        } else if let Some(target) = target {
            let mut position = target.position;
            crate::move_entity(&mut position, 0, 0, 4096);
            position.z = position.z.max(session.canonical_terrain().ground_height(position).wrapping_add(256));
            session.set_entity_position(player, position).unwrap();
        }
        let mana_before = session.shared_spells().player_entity().mana;
        let cost = session.shared_spells().pickup(holder).unwrap().max_mana;
        let event_start = session.world_objects().events().len();
        session.step_outer_turn(command, 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Archer absence dispatch turn={turn}: {:?}", session.dispatch_events());
        if mana_before.saturating_sub(session.shared_spells().player_entity().mana) >= cost { paid += 1; }
        for (index, (handle, initial_life)) in roots.iter().enumerate() {
            if session.source_arena().handle(handle.source_slot) != Some(*handle) {
                reclaimed[index] = true;
            } else if let Some(row) = session.world_objects().authored_class5().iter().find(|row|
                row.active && row.source_entity_index == handle.source_slot) {
                damaged[index] |= row.life < *initial_life && row.word_0x26 == player;
                player_killer[index] |= row.life < 0 && row.word_0x24 == player;
                hidden[index] |= !row.drawing_enabled;
                for event in &session.world_objects().events()[event_start..] {
                    spheres[index] |= matches!(event, EconomyEvent::ManaSphereSpawned {
                        source_entity_index, mana: 500, .. } if *source_entity_index == handle.source_slot);
                    bursts[index] |= matches!(event, EconomyEvent::DeathBurstSpawned {
                        parent_entity_index, .. } if *parent_entity_index == handle.source_slot);
                }
            }
        }
        published |= session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 11, authored_indices, .. }
                if *source_slot == switch.source_entity_index && authored_indices.as_ref() == [100]));
        if session.source_arena().handle(switch.source_entity_index) != Some(switch_handle) {
            switch_reclaimed = true;
        } else if let Some(row) = session.world_objects().authored_switch_producers().iter()
            .find(|row| row.source_entity_index == switch.source_entity_index) {
            switch_hidden |= !row.drawing_enabled;
            if row.dword_0x10 != 0 && timers.last() != Some(&row.dword_0x10) { timers.push(row.dword_0x10); }
            if target.is_some() { assert_eq!(row.dword_0x10, 0, "living Archer must freeze absence countdown"); }
        }
        if trace.len() < 32 && paid > 0 {
            trace.push((turn, paid, target.map(|row| (row.source_entity_index, row.life, row.action)),
                session.canonical_player_life_for_test(), timers.last().copied(), published));
        }
        if published && switch_reclaimed && reclaimed.iter().all(|value| *value) { break; }
        if session.canonical_player_life_for_test() < 0 { break; }
    }
    assert!(paid > 0 && damaged.iter().all(|value| *value) && hidden.iter().all(|value| *value)
        && player_killer.iter().all(|value| *value)
        && reclaimed.iter().all(|value| *value) && switch_hidden && switch_reclaimed && published
        && timers == (1..=16).rev().collect::<Vec<_>>()
        && spheres.iter().all(|value| *value) && bursts.iter().all(|value| *value)
        && session.world_objects().authored_bee_kill_census(player) == credit_before + 4
        && session.shared_spells().authored_pickup_slots().contains_key(&100),
        "actual Archer deaths must publish group11: paid={paid} damaged={damaged:?} player_killer={player_killer:?} hidden={hidden:?} reclaimed={reclaimed:?} switch_hidden={switch_hidden} switch_reclaimed={switch_reclaimed} published={published} timers={timers:?} spheres={spheres:?} bursts={bursts:?} credit={}->{} life={} trace={trace:?}",
        credit_before, session.world_objects().authored_bee_kill_census(player), session.canonical_player_life_for_test());
}

#[test]
fn real_level_one_house_demolition_produces_an_attacking_archer() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::house::HouseStepEvent;
    use crate::native_world::Mc2DispatchEvent;
    use crate::PlayerCommand;
    use std::collections::BTreeMap;

    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq8-level1-collision-v5-night"),
        std::path::PathBuf::from,
    );
    let mut session = CampaignSession::open(&package, CampaignSelection::LEVEL1)
        .expect("the whole Level 1 owner campaign").simulation().clone();
    let player = session.state.entity_index;
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    // Only player resources are staged; House occupancy, life, source
    // visits, allocation, Archer behavior and damage are ordinary.
    {
        let live = &mut session.session.state.live;
        live.arena.objects.owner_base_max_mana.insert(player, 200_000);
        live.arena.objects.rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        let health = live.shared_spells.player_entity.max_life;
        live.player_life = health;
        live.shared_spells.set_player_entity_life(health);
        live.shared_spells.set_local_player_mana_for_test(200_000);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_life(health);
        parent.set_mana(200_000);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        let parent = parent.clone();
        live.shared_spells.sync_player_entity_from_authority(&parent);
        live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = 200_000; }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 { break; }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    let house = session.ordinary().houses().iter().find(|house| house.entity_index == 12)
        .copied().expect("original resident-producing House 12");
    assert_eq!((house.action, house.occupants, house.life, house.building_index), (52, 2, 20_000, 26));
    assert!(house.parameter.produces_villagers());
    let holder = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 0).unwrap() as i8;
    let mut paid = 0;
    let mut damaged = false;
    let mut demolished = false;
    let mut product = None;
    let mut trace = Vec::new();
    let _ = take_archer_arrow_launch_receipts();
    for turn in 0..2400 {
        let ready = session.shared_spells().pickup(holder).is_some_and(|row|
            row.active_value == 0 && session.shared_spells().player_entity().mana >= row.max_mana);
        let mut command = PlayerCommand::default();
        if ready && !demolished {
            let yaw = 1024_i16;
            let mut launch = house.position;
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 2304);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw.wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity) & 0x07ff;
            let hand = if parent.control_flags & 0x0100 != 0 { Some(parent_yaw.wrapping_sub(512)) }
                else if parent.control_flags & 0x0200 != 0 { Some(parent_yaw.wrapping_add(512)) } else { None };
            if let Some(hand) = hand { crate::move_entity(&mut position, hand.wrapping_add(1024), 0, 256); }
            let centre = house.position.z.wrapping_add(house.collision_vertical_offset);
            position.z = centre.wrapping_sub(parent.array_fov())
                .max(session.canonical_terrain().ground_height(position).wrapping_add(256))
                .max(session.canonical_terrain().ground_height(launch).wrapping_add(256));
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(launch,
                Position { z: centre, ..house.position });
            session.set_entity_position(player, position).unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand { opcode: 6, argument_1: fire_ui, flags: 0x40, ..PlayerCommand::default() };
        }
        let mana_before = session.shared_spells().player_entity().mana;
        let cost = session.shared_spells().pickup(holder).unwrap().max_mana;
        session.step_outer_turn(command, 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "House demolition dispatch turn={turn}: {:?}", session.dispatch_events());
        if mana_before.saturating_sub(session.shared_spells().player_entity().mana) >= cost { paid += 1; }
        for event in session.dispatch_events() {
            if let Mc2DispatchEvent::House { events, .. } = event {
                for event in events {
                    damaged |= matches!(event, HouseStepEvent::Damaged { entity_index: 12, attacker_entity_index, life }
                        if *attacker_entity_index == player && *life < house.life);
                    demolished |= matches!(event, HouseStepEvent::RemoveFootprint { entity_index: 12, attacker_entity_index, occupants: 2, .. }
                        if *attacker_entity_index == player);
                }
            }
        }
        product = session.world_objects().authored_class5_archer().iter().find(|row|
            row.origin == ArcherOrigin::HouseSpawn(12)).map(|row|
                crate::campaign::source_arena::SourceEntityHandle {
                    source_slot: row.source_entity_index, generation: row.slot_generation,
                });
        if trace.len() < 24 && turn % 50 == 0 {
            trace.push((turn, paid, session.ordinary().houses().iter()
                .find(|row| row.entity_index == 12).map(|row| (row.life, row.action, row.occupants)),
                session.canonical_player_life_for_test()));
        }
        if turn == 100 {
            assert!(paid > 0 && damaged,
                "public Fireball must reach the real House before continuing: paid={paid} damaged={damaged} trace={trace:?}");
        }
        if product.is_some() || session.canonical_player_life_for_test() < 0 { break; }
    }
    let archer = product.expect(&format!("real House must allocate an Archer: paid={paid} damaged={damaged} demolished={demolished} trace={trace:?}"));
    assert!(paid > 0 && damaged && demolished, "the real player shot and House demolition must precede the product");
    assert_eq!(session.source_arena().handle(archer.source_slot), Some(archer));
    let mut arrows = BTreeMap::new();
    let mut launches = BTreeMap::new();
    for (parent, child) in take_archer_arrow_launch_receipts() {
        launches.insert((child.source_slot, child.generation), parent);
    }
    let life_before = session.canonical_player_life_for_test();
    let player_handle = session.source_arena().handle(player).unwrap();
    let _ = session.take_archer_child_damage_receipts();
    let mut accepted_arrow = None;
    let mut intercepted = false;
    let mut hit = false;
    for turn in 0..200 {
        if turn >= 48 && !intercepted
            && let Some(arrow) = session.world_objects().authored_class5_archer_children().iter().find(|arrow|
                arrow.active && arrow.parent_entity_index == archer.source_slot && arrow.word_0x96 == player).copied()
        {
            let mut position = arrow.position;
            crate::move_entity(&mut position, arrow.yaw, arrow.pitch, arrow.actual_speed);
            session.set_entity_position(player, position).unwrap();
            intercepted = true;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        for arrow in session.world_objects().authored_class5_archer_children().iter().filter(|arrow|
            arrow.active && arrow.parent_entity_index == archer.source_slot)
        {
            assert_eq!((arrow.source_class, arrow.model, arrow.subspell_index, arrow.particle_index), (9, 13, 250, 195));
            arrows.insert((arrow.source_entity_index, arrow.slot_generation), arrow.entity_id);
        }
        for (parent, child) in take_archer_arrow_launch_receipts() {
            launches.insert((child.source_slot, child.generation), parent);
        }
        for receipt in session.take_archer_child_damage_receipts() {
            let key = (receipt.child.source_slot, receipt.child.generation);
            let expected_payload = if receipt.mailbox_before.1 == 0 { 250 }
                else { receipt.mailbox_before.0.wrapping_add(250) };
            if receipt.parent == Some(archer) && receipt.target == player_handle
                && launches.get(&key) == Some(&archer)
                && receipt.payload == 250 && arrows.get(&key) == Some(&receipt.attacker)
                && receipt.mailbox_after == (expected_payload, receipt.attacker)
            {
                accepted_arrow = Some(receipt);
            }
        }
        hit |= accepted_arrow.is_some_and(|receipt|
            session.world_objects().events().get(receipt.event_cursor..).is_some_and(|events|
                events.iter().any(|event| matches!(event,
                    EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage: 250, .. }
                        if *target_entity_index == player && receipt.attacker == *attacker_entity_index))));
        if hit || session.canonical_player_life_for_test() < 0 { break; }
    }
    assert!(hit && session.canonical_player_life_for_test() < life_before,
        "House Archer must shoot and damage the real attacker: archer={archer:?} arrows={arrows:?} launches={launches:?} accepted={accepted_arrow:?} intercepted={intercepted} life={life_before}->{}", session.canonical_player_life_for_test());
}

#[test]
fn jaleen_waypoints_publish_spell_and_actual_ordinary_exit() {
    use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
    use crate::game_session::{GameCompletionStatus, GameSession};
    use crate::level_definition::{ObjectiveCondition, TilePosition};
    use crate::native_world::Mc2DispatchEvent;
    use crate::native_world::player_lifecycle_tests::{
        RivalTestGame, rival_test_sim as sim, rival_test_sim_mut as sim_mut,
        rival_test_step as step,
    };

    #[derive(Default)]
    struct Receipts {
        group46: usize,
        group25: usize,
        pickup: Option<(u16, crate::Position)>,
        trigger: Option<(u16, crate::Position)>,
        portal: Option<u16>,
        acquired: bool,
    }
    fn visit(game: &mut RivalTestGame, receipts: &mut Receipts) {
        step(game);
        let state = sim(game);
        for event in state.dispatch_events() {
            match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 46, authored_indices, .. }
                    if authored_indices.contains(&296) => {
                    receipts.group46 += 1;
                    let producer = &state.entities()[usize::from(*source_slot)];
                    assert_eq!((producer.class, producer.model, producer.source_id, producer.level_gate),
                        (11, 32, 46, 0), "objective0 source switch266");
                    let pickup = state.world_objects().spell_pickups().iter()
                        .find(|row| row.authored_index == 296 && row.family == 16)
                        .expect("actual group46 spell16 row296");
                    receipts.pickup = Some((pickup.source_entity_index, pickup.position));
                }
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 25, authored_indices, .. }
                    if authored_indices.contains(&331) && authored_indices.contains(&341) => {
                    receipts.group25 += 1;
                    let producer = &state.entities()[usize::from(*source_slot)];
                    assert_eq!((producer.class, producer.model, producer.source_id), (11, 4, 25),
                        "level-end source switch330");
                    let trigger = state.world_objects().authored_switch_producers().iter()
                        .find(|row| row.authored_index == 331 && (row.model, row.action) == (12, 12))
                        .expect("actual group25 exit331");
                    let portal = state.world_objects().authored_class14().iter()
                        .find(|row| row.authored_index == 341 && row.model == 3)
                        .expect("actual group25 portal341");
                    receipts.trigger = Some((trigger.source_entity_index, trigger.position));
                    receipts.portal = Some(portal.source_entity_index);
                }
                Mc2DispatchEvent::SpellAcquisition { source_slot, family: 16, result: Some(_), .. }
                    if receipts.pickup.is_some_and(|pickup| pickup.0 == *source_slot) => {
                    receipts.acquired = true;
                }
                _ => {}
            }
        }
    }
    fn place(game: &mut RivalTestGame, player: u16, x: u16, y: u16) {
        let mut position = crate::Position { x, y, z: 0 };
        let terrain = sim(game).canonical_terrain();
        let floor = terrain.ground_height(position);
        let ceiling = terrain.ceiling_height(position).expect("Jaleen cave ceiling");
        assert!(i32::from(ceiling) > i32::from(floor), "open cave at {x},{y}");
        position.z = ((i32::from(floor) + i32::from(ceiling)) / 2) as i16;
        sim_mut(game).set_entity_position(player, position).unwrap();
    }

    let generated = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let package = std::env::var_os("MC_ARCHER_LEVEL12_PACKAGE").map(std::path::PathBuf::from)
        .unwrap_or_else(|| generated.join("archer-20261105-integration/level12-owner-current/level12"));
    let cache = std::env::var_os("MC_LEVEL12_OWNER_CACHE").map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::campaign::test_fixtures::installed_owner_cache(11));
    let definition = load_mc2_campaign(&package, &crate::game_definition::default_catalog().unwrap()).unwrap();
    let objectives = definition.level_definition().unwrap().objectives();
    assert_eq!(objectives.len(), 2);
    assert_eq!(objectives[0].condition(), ObjectiveCondition::ReachLocation(TilePosition { x: 137, y: 171 }));
    assert_eq!(objectives[1].condition(), ObjectiveCondition::ReachLocation(TilePosition { x: 139, y: 177 }));
    let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition), 2212,
        Mc2CampaignInputs::with_owner_cache(&package, &cache)).unwrap();
    let player = sim(&game).state.entity_index;
    let owner = usize::from(sim(&game).state.player_color_index);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [1, 1]);
    let mut receipts = Receipts::default();
    // Visiting the later point first cannot bypass the current objective.
    place(&mut game, player, 139 << 8, 177 << 8);
    visit(&mut game, &mut receipts);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [1, 1]);
    place(&mut game, player, 137 << 8, 171 << 8);
    for _ in 0..128 {
        visit(&mut game, &mut receipts);
        if sim(&game).runtime().objectives[owner].stage_selectors[0] == 2 { break; }
    }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [2, 1]);
    for _ in 0..64 {
        if receipts.pickup.is_some() { break; }
        visit(&mut game, &mut receipts);
    }
    assert_eq!(receipts.group46, 1, "objective-done switch publishes group46 once");
    assert_eq!(receipts.group25, 0, "level-end group stays blocked after one waypoint");
    let pickup = receipts.pickup.expect("actual spell pickup");
    sim_mut(&mut game).set_entity_position(player, pickup.1).unwrap();
    for _ in 0..128 {
        visit(&mut game, &mut receipts);
        if receipts.acquired && sim(&game).runtime().objectives[owner].stage_selectors[1] == 2
            && receipts.trigger.is_some() { break; }
    }
    assert!(receipts.acquired, "real family16 pickup must reach its acquisition consumer");
    assert_ne!(sim(&game).shared_spells().local_player().enabled_spell_holders[16], 0);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [2, 2]);
    assert_eq!(sim(&game).runtime().objectives[owner].is_level_end, 1);
    assert_eq!(receipts.group25, 1, "actual level-end switch publishes group25 once");
    let (trigger, position) = receipts.trigger.expect("actual exit331");
    let portal = receipts.portal.expect("actual portal341");
    sim_mut(&mut game).set_entity_position(player, position).unwrap();
    for _ in 0..700 {
        if matches!(game.completion_status(game.identity().guard()).unwrap().value,
            GameCompletionStatus::Completed { .. }) { break; }
        visit(&mut game, &mut receipts);
    }
    assert!(matches!(game.completion_status(game.identity().guard()).unwrap().value,
        GameCompletionStatus::Completed { .. }));
    let exit = sim(&game).level_exit_sequence();
    assert_eq!((exit.trigger_entity_index, exit.portal_entity_index), (trigger, portal));
    assert_eq!(sim(&game).source_exit_result_byte(), 0x0a);
}

#[test]
fn level_twelve_authored_archer_stage_guard_targets_and_shoots_player() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::native_world::Mc2DispatchEvent;
    use crate::PlayerCommand;
    use std::collections::{BTreeMap, BTreeSet};

    let package = std::env::var_os("MC_ARCHER_LEVEL12_PACKAGE").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/archer-20261105-integration/level12-owner-current/level12"),
        std::path::PathBuf::from,
    );
    let mut session = CampaignSession::open(&package, CampaignSelection::ordinary(12).unwrap())
        .expect("the whole Level 12 owner campaign").simulation().clone();
    let player = session.state.entity_index;
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 { break; }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    let stage = &session.runtime().stage_variables[2];
    assert_eq!((stage.kind, stage.flags), (2, 1));
    assert_eq!(stage.relation, crate::native_world::RuntimeRelation::AxisScalar((91_u32 << 24) | (130_u32 << 8)));
    session.activate_authored_group_prerequisite_for_test(6).unwrap();
    let guards = session.world_objects().authored_class5_archer().iter().filter_map(|state| {
        let source = session.world_objects().authored_class5().iter().find(|row|
            row.active && row.model == 4 && row.source_entity_index == state.source_entity_index)?;
        (state.stage.index == 2 && state.stage.mode == 2).then_some((
            (state.source_entity_index, state.slot_generation), source.authored_index,
        ))
    }).collect::<BTreeMap<_, _>>();
    assert!(!guards.is_empty(), "real group6 Archers must bind StageVar2");
    let first = session.world_objects().authored_class5().iter().find(|row|
        row.authored_index == 93 && guards.keys().any(|(slot, _)| *slot == row.source_entity_index))
        .copied().expect("actual Archer exemplar93 binds guard StageVar2");
    // The player approaches the real guard; its cone, scan cadence,
    // StageVar relation and projectile remain source-controlled.
    let mut encounter = first.position;
    crate::move_entity(&mut encounter, first.yaw, 0, 1536);
    encounter.z = encounter.z.max(session.canonical_terrain().ground_height(encounter).wrapping_add(256));
    session.set_entity_position(player, encounter).unwrap();
    let player_handle = session.source_arena().handle(player).unwrap();
    let initial_life = session.canonical_player_life_for_test();
    let _ = take_archer_arrow_launch_receipts();
    let _ = session.take_archer_child_damage_receipts();
    let mut targeted = BTreeSet::new();
    let mut launches = BTreeMap::new();
    let mut arrows = BTreeMap::new();
    let mut accepted = None;
    let mut hit = false;
    let mut intercepted = false;
    let mut trace = Vec::new();
    for turn in 0..240 {
        if turn >= 48 && !intercepted
            && let Some(arrow) = session.world_objects().authored_class5_archer_children().iter().find(|arrow|
                arrow.active && arrow.drawing_enabled && arrow.word_0x96 == player
                    && launches.contains_key(&(arrow.source_entity_index, arrow.slot_generation))).copied()
        {
            let mut position = arrow.position;
            crate::move_entity(&mut position, arrow.yaw, arrow.pitch, arrow.actual_speed);
            session.set_entity_position(player, position).unwrap();
            intercepted = true;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "actual StageVar guard dispatch turn={turn}: {:?}", session.dispatch_events());
        for state in session.world_objects().authored_class5_archer() {
            let key = (state.source_entity_index, state.slot_generation);
            if guards.contains_key(&key) && state.stage.index == 2 && state.stage.mode == 10
                && session.source_arena().handle(key.0).is_some_and(|handle| handle.generation == key.1)
                && session.world_objects().authored_class5().iter().any(|row|
                    row.active && row.source_entity_index == key.0 && row.action == 34 && row.word_0x96_150 == player)
            { targeted.insert(key); }
        }
        for (parent, child) in take_archer_arrow_launch_receipts() {
            launches.insert((child.source_slot, child.generation), parent);
        }
        for arrow in session.world_objects().authored_class5_archer_children().iter().filter(|arrow| arrow.active) {
            if launches.get(&(arrow.source_entity_index, arrow.slot_generation)).is_some_and(|parent|
                targeted.contains(&(parent.source_slot, parent.generation)))
            {
                assert_eq!((arrow.source_class, arrow.model, arrow.subspell_index, arrow.particle_index), (9, 13, 250, 195));
                arrows.insert((arrow.source_entity_index, arrow.slot_generation), arrow.entity_id);
            }
        }
        for receipt in session.take_archer_child_damage_receipts() {
            let key = (receipt.child.source_slot, receipt.child.generation);
            let expected_payload = if receipt.mailbox_before.1 == 0 { 250 }
                else { receipt.mailbox_before.0.wrapping_add(250) };
            if receipt.parent.is_some_and(|parent| targeted.contains(&(parent.source_slot, parent.generation)))
                && launches.get(&key) == receipt.parent.as_ref() && receipt.target == player_handle
                && receipt.payload == 250 && arrows.get(&key) == Some(&receipt.attacker)
                && receipt.mailbox_after == (expected_payload, receipt.attacker)
            { accepted = Some(receipt); }
        }
        hit |= accepted.is_some_and(|receipt|
            session.world_objects().events().get(receipt.event_cursor..).is_some_and(|events|
                events.iter().any(|event| matches!(event,
                    EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage: 250, .. }
                        if *target_entity_index == player && receipt.attacker == *attacker_entity_index))));
        if trace.len() < 12 && turn % 20 == 0 {
            trace.push((turn, targeted.len(), launches.len(), arrows.len(), session.canonical_player_life_for_test()));
        }
        if hit || session.canonical_player_life_for_test() < 0 { break; }
    }
    assert!(hit && session.canonical_player_life_for_test() < initial_life,
        "real StageVar guard must target and damage player: guards={guards:?} targeted={targeted:?} launches={launches:?} arrows={arrows:?} accepted={accepted:?} intercepted={intercepted} trace={trace:?}");
}

#[test]
fn level_three_skeleton_naturally_converts_and_reclaims_authored_archer() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::level_definition::CreatureKind;
    use crate::native_world::{Mc2DispatchEvent, simulation::Model9ConversionOutcome};
    use crate::PlayerCommand;
    use std::collections::BTreeSet;

    let package = std::env::var_os("MC_CAMPAIGN_PACKAGE_LEVEL3_V1").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf14-campaign-package-v1-a/qualified-level3"),
        std::path::PathBuf::from,
    );
    let mut session = CampaignSession::open(&package, CampaignSelection::LEVEL3)
        .expect("the whole Level 3 owner campaign").simulation().clone();
    let player = session.state.entity_index;
    // This is the existing progression boundary. All actors, scans, RNG
    // and conversion writes remain under the source scheduler.
    session.activate_authored_group_prerequisite_for_test(5).unwrap();
    let roots = session.world_objects().authored_class5().iter()
        .filter(|row| row.active && row.model == 4 && (177..=194).contains(&row.authored_index))
        .map(|row| {
            let handle = session.source_arena().handle(row.source_entity_index).unwrap();
            (handle.source_slot, handle.generation)
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(roots.len(), 18, "the original group 5 Archer generation");
    let first = session.world_objects().authored_class5().iter()
        .find(|row| row.model == 4 && row.authored_index == 193).unwrap();
    // Player-only encounter positioning puts this real pair in proximity
    // without moving either creature or assigning its target or timing.
    let mut player_position = first.position;
    player_position.x = player_position.x.wrapping_sub(3_000);
    player_position.z = session.canonical_terrain().ground_height(player_position).wrapping_add(3_000);
    session.set_entity_position(player, player_position).unwrap();
    let _ = session.take_model9_conversion_receipts();
    let mut diagnostics = Vec::new();
    let mut converted = None;
    for turn in 0..1200 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "natural Skeleton/Archer dispatch at turn {turn}: {:?}", session.dispatch_events());
        for receipt in session.take_model9_conversion_receipts() {
            if let Model9ConversionOutcome::Published { child } = receipt.outcome
                && roots.contains(&(receipt.prey.source_slot, receipt.prey.generation))
            {
                converted = Some((receipt.producer, receipt.prey, child));
                break;
            }
        }
        if diagnostics.len() < 12 && turn % 100 == 0 {
            let pair = session.world_objects().authored_class5().iter()
                .find(|row| row.authored_index == 193).map(|row|
                    (row.source_entity_index, row.position, row.action, row.life, row.source_byte_39));
            let skeleton = session.entities().get(250).map(|row|
                (row.position, row.action, row.life, row.phase));
            diagnostics.push((turn, pair, skeleton, session.canonical_player_life_for_test()));
        }
        if converted.is_some() || session.canonical_player_life_for_test() < 0 { break; }
    }
    let (producer, prey, child) = converted.expect(&format!(
        "real Skeleton must convert an original group5 Archer: diagnostics={diagnostics:?}"
    ));
    eprintln!("actual Archer conversion: prey={prey:?} producer={producer:?} child={child:?}");
    assert_ne!(producer, child);
    assert_eq!(session.source_arena().handle(producer.source_slot), Some(producer));
    let predator = &session.entities()[usize::from(producer.source_slot)];
    assert_eq!((predator.class, predator.model), (5, 9));
    assert_eq!(session.source_arena().handle(prey.source_slot), Some(prey));
    let root = session.creature_identity_for_source_slot(prey.source_slot).expect("same-pass Archer root");
    assert_eq!(root.handle, prey);
    assert_eq!(root.kind, CreatureKind::Archer);
    assert!(!root.living, "conversion immediately removes the living Archer root");
    let child_identity = session.creature_identity_for_source_slot(child.source_slot).expect("actual Skeleton child");
    assert_eq!((child_identity.handle, child_identity.kind), (child, CreatureKind::Skeleton));
    assert!(child_identity.living);
    assert!(!session.creature_runtime_census().roots_of_kind(CreatureKind::Archer)
        .any(|identity| identity.handle == prey && identity.living));
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    assert_ne!(session.source_arena().handle(prey.source_slot), Some(prey),
        "the hidden original Archer generation must be reclaimed on the following pass");
}

#[test]
fn scheduled_alliance_archer_follows_current_parent_record_and_expires_when_dead() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let parent_slot = session.state.entity_index;
    // The package starts with real Goats. Alliance targets model4 only,
    // so this differently typed target is not taken over by the impact.
    let (target, position) = session.goats().iter()
        .find(|goat| goat.active && goat.life > 0)
        .map(|goat| (goat.entity_index, goat.position))
        .expect("package's live reset Goat target");
    session.set_entity_position(parent_slot, position).unwrap();
    let parent = session.source_arena().handle(parent_slot).unwrap();
    let (slot, effect) = {
        let live = &mut session.session.state.live;
        let archer = construct_campaign_archer(
            &mut live.arena, &mut live.terrain, 232, position, ARCHER_MAX_LIFE,
        ).expect("ordinary authored Archer constructor");
        let effect = crate::native_world::alliance_spell::construct_impact(
            &mut live.arena, &mut live.terrain,
        ).expect("Alliance terminal allocation");
        let row = &mut live.arena.entities[usize::from(effect)];
        row.source_id = parent_slot;
        row.record[30..32].copy_from_slice(&parent_slot.to_le_bytes());
        row.record[74] = 32;
        row.subspell_index = 40;
        row.record[154..156].copy_from_slice(&archer.source_entity_index.to_le_bytes());
        (archer.source_entity_index, effect)
    };
    let child = session.source_arena().handle(slot).unwrap();
    let effect_handle = session.source_arena().handle(effect).unwrap();
    let original_id = session.source_arena().authored_class5_archer().iter()
        .find(|state| state.source_entity_index == slot).unwrap().entity_id;
    session.step_level2_source_pass(0);
    assert!(!session.dispatch_events().iter().any(|event|
        matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })));
    let state = session.source_arena().authored_class5_archer().iter()
        .find(|state| state.source_entity_index == slot).unwrap();
    assert_eq!(state.entity_id, original_id);
    assert_eq!((state.stage.mode, state.stage.parent, state.stage.duration), (14, parent_slot, 40));
    assert!((1..=40).contains(&state.stage.remaining));
    assert_eq!(session.source_arena().creature_parent_binding(child), Some(parent));
    assert!(session.source_arena().resolve(effect_handle).is_some());
    assert!(session.source_arena().entities[usize::from(effect)].drawing_disabled());
    session.step_level2_source_pass(1);
    assert!(session.source_arena().resolve(effect_handle).is_none());

    // The allied Archer inherits its owner's current target and awards
    // Alliance XP when it chooses to attack. Check the scheduled producer
    // and both player projections at that same boundary.
    let mut reward = session.clone();
    {
        let live = &mut reward.session.state.live;
        live.arena.entities[usize::from(parent_slot)].record[154..156]
            .copy_from_slice(&target.to_le_bytes());
    }
    let before = reward.shared_spells().players().iter()
        .find(|player| player.entity_index == parent_slot).unwrap()
        .runtime_spell_experience[24];
    reward.step_level2_source_pass(0);
    assert!(!reward.dispatch_events().iter().any(|event|
        matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })));
    let archer = reward.source_arena().authored_class5().iter()
        .find(|row| row.source_entity_index == slot).unwrap();
    assert_eq!((archer.word_0x96_150, archer.action), (target, ARCHER_ACTION_ATTACK));
    let expected = before.wrapping_add(1);
    let shared = reward.shared_spells().players().iter()
        .find(|player| player.entity_index == parent_slot).unwrap();
    let core = reward.players().iter()
        .find(|player| player.entity_index == parent_slot).unwrap();
    assert_eq!(shared.runtime_spell_experience[24], expected);
    assert_eq!(core.runtime_spell_experience[24], expected);
    assert_eq!(core.spell_unlocked_levels[24], shared.spell_unlocked_levels[24]);
    if let Some(fire) = reward.session.state.live.core.context.spell_fire.as_ref()
        && fire.caster.entity_index == parent_slot
    {
        assert_eq!(fire.spell_experience[24], expected);
        assert_eq!(fire.spell_levels[24], shared.spell_unlocked_levels[24]);
    }

    for parent_case in ["live", "free", "reused", "dead"] {
        let mut control = session.clone();
        if matches!(parent_case, "free" | "reused") {
            let live = &mut control.session.state.live;
            live.arena.entities[usize::from(parent_slot)].reclaim_source_row();
            live.arena.objects.release_slot(parent_slot, None);
            if parent_case == "reused" {
                assert_eq!(live.arena.allocate_source_slot_with_terrain(&mut live.terrain), Some(parent_slot));
                let mut replacement = crate::native_world::cave_features::new_event(parent_slot, 5, position);
                replacement.class = 3;
                replacement.model = 0;
                replacement.record[67] = 3;
                replacement.set_life(1_000);
                live.arena.entities[usize::from(parent_slot)] = replacement;
                assert_ne!(live.arena.handle(parent_slot), Some(parent));
            }
        } else if parent_case == "dead" {
            let live = &mut control.session.state.live;
            // Source player upkeep permits life==0 regeneration before
            // this later source slot. Negative life remains dead.
            live.player_life = -1;
            live.shared_spells.player_entity.set_life(-1);
            live.arena.entities[usize::from(parent_slot)].set_life(-1);
            // Action34/sub_1ED30 defers the parent-life test. Exercise
            // that callback before the action39/sub_1E9C0 expiry visit.
            live.arena.objects.authored_class5.iter_mut()
                .find(|row| row.source_entity_index == slot).unwrap().action = ARCHER_ACTION_ATTACK;
            control.step_level2_source_pass(0);
            let state = control.source_arena().authored_class5_archer().iter()
                .find(|state| state.source_entity_index == slot).unwrap();
            assert_eq!((state.stage.mode, state.stage.parent), (14, parent_slot),
                "action34 defers expiry; parent life={}", control.source_arena().entities[usize::from(parent_slot)].life);
        }
        // These controls exercise the source stage callback explicitly;
        // a prior visit can have selected the separate attack callback.
        control.session.state.live.arena.objects.authored_class5.iter_mut()
            .find(|row| row.source_entity_index == slot).unwrap().action = ARCHER_ACTION_IDLE_VISUAL;
        control.step_level2_source_pass(0);
        assert!(!control.dispatch_events().iter().any(|event|
            matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })));
        let state = control.source_arena().authored_class5_archer().iter()
            .find(|state| state.source_entity_index == slot).unwrap();
        assert_eq!(state.entity_id, original_id);
        if parent_case == "dead" {
            assert_eq!((state.stage.mode, state.stage.parent, state.stage.index), (10, 0, 0),
                "action39 must expire; parent life={}", control.source_arena().entities[usize::from(parent_slot)].life);
        } else {
            assert_eq!((state.stage.mode, state.stage.parent), (14, parent_slot), "{parent_case}");
        }
    }
}

#[test]
fn allied_archer_reads_typed_creature_current_parent_before_selecting_attack() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let runtime = session.session.state.live.core.runtime.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent = session.state.entity_index;
    let position = session.state.position;
    let archer = construct_campaign_archer(&mut arena, &mut terrain, 232, position, ARCHER_MAX_LIFE)
        .expect("ordinary authored Archer");
    let firefly = arena.objects.allocate_authored_firefly_unbound(0, position, 1_000, &terrain)
        .expect("ordinary unbound Firefly");
    crate::world::effects::sync_position(
        &mut arena, &mut terrain, firefly.source_entity_index, firefly.position, true, false,
    ).unwrap();
    let bee = crate::native_world::creatures::bee::mc2::allocate_authored(
        &mut arena, &mut terrain, 149, position, 1_000,
    ).expect("ordinary authored Bee on Day terrain");
    let tile = ((position.x >> 8) as u8, (position.y >> 8) as u8);
    let order = arena.objects.map_chains.entity_chain(tile.0, tile.1);
    assert!(order.contains(&archer.source_entity_index));
    assert!(order.contains(&firefly.source_entity_index));
    assert!(order.contains(&bee.source_entity_index));
    for target in [archer.source_entity_index, firefly.source_entity_index, bee.source_entity_index] {
        let effect = crate::native_world::alliance_spell::construct_impact(&mut arena, &mut terrain)
            .expect("Alliance terminal");
        let row = &mut arena.entities[usize::from(effect)];
        row.source_id = parent;
        row.record[30..32].copy_from_slice(&parent.to_le_bytes());
        row.record[74] = 1;
        row.subspell_index = 40;
        row.record[154..156].copy_from_slice(&target.to_le_bytes());
        let impact = crate::native_world::alliance_spell::step_impact(&mut arena, effect, &order)
            .expect("source Alliance impact");
        assert!(impact.affected_entities.contains(&target));
    }
    for (target, is_bee, same_parent) in [
        (firefly.source_entity_index, false, true),
        (firefly.source_entity_index, false, false),
        (bee.source_entity_index, true, true),
        (bee.source_entity_index, true, false),
    ] {
        let mut control = arena.clone();
        let mut world = terrain.clone();
        let mut control_runtime = runtime.clone();
        control.entities[usize::from(parent)].record[154..156]
            .copy_from_slice(&target.to_le_bytes());
        if !same_parent {
            if is_bee {
                control.objects.bee_creatures.iter_mut()
                    .find(|state| state.source_entity_index == target)
                    .unwrap().parent_entity_index = 0;
            } else {
                control.objects.authored_fireflies.iter_mut()
                    .find(|state| state.source_entity_index == target)
                    .unwrap().parent_entity_index = 0;
            }
        }
        let relation = relations_in_arena(&control).into_iter()
            .find(|row| row.slot == target).unwrap();
        assert_eq!(relation.stage_mode, 14);
        assert_eq!(relation.parent, if same_parent { parent } else { 0 });
        let families = control.rebuilt_class5_model_slots();
        step_source_runtime(&mut control, &mut control_runtime, &mut world, particles,
            archer.source_entity_index, &families, &[parent], &[]).unwrap();
        let root = control.authored_class5().iter()
            .find(|row| row.source_entity_index == archer.source_entity_index).unwrap();
        if same_parent {
            assert_eq!(root.word_0x96_150, 0, "same-parent allied creature is not attacked");
            assert_eq!(root.action, ARCHER_ACTION_IDLE_VISUAL);
        } else {
            assert_eq!(root.word_0x96_150, target);
            assert_eq!(root.action, ARCHER_ACTION_ATTACK,
                "the near-identical different-parent creature remains a real target");
            for _ in 0..=ARCHER_DESCRIPTOR_CADENCE {
                let families = control.rebuilt_class5_model_slots();
                step_source_runtime(&mut control, &mut control_runtime, &mut world, particles,
                    archer.source_entity_index, &families, &[parent], &[]).unwrap();
                if control.authored_class5_archer_children().iter().any(|child|
                    child.active && child.parent_entity_index == archer.source_entity_index)
                {
                    break;
                }
            }
            let arrow = control.authored_class5_archer_children().iter().find(|child|
                child.active && child.parent_entity_index == archer.source_entity_index)
                .expect("the ordinary attack callback allocates its real arrow");
            assert_eq!((arrow.source_class, arrow.model, arrow.xtype, arrow.xsubtype),
                (9, 13, 5, if is_bee { 2 } else { 19 }));
        }
    }
}

#[test]
fn archer_constructors_use_frozen_arena_replacement_and_publish_old_cell() {
    for arrow in [false, true] {
        let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
        let session = inspection.level2_reset_session().unwrap();
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        for row in &mut arena.entities {
            row.set_control_flags(
                row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
            );
        }
        let parent = construct_campaign_archer(
            &mut arena,
            &mut terrain,
            232,
            archer_position(),
            ARCHER_MAX_LIFE,
        )
        .unwrap();
        let old_tile = (0..=u16::MAX)
            .find(|tile| arena.objects.map_chains.tile_head(*tile) == 0)
            .unwrap();
        let old_position = Position {
            x: ((old_tile & 255) << 8) + 128,
            y: (old_tile & 0xff00) + 128,
            z: 128,
        };
        let replaced = crate::world::effects::allocate(
            &mut arena,
            &mut terrain,
            sim_definition::adapter::mc2_effect_definition(
                crate::level_definition::EffectKind::Impact,
            ),
            old_position,
            &inspection.presentation().particles,
        )
        .unwrap()
        .unwrap();
        let generation = arena.slot_generation(replaced);
        arena.objects.exhaust_new_event_capacity_for_test();
        arena.rebuild_source_free_arena();
        // Retain exactly the eligible raw effect captured by 49F90.
        // This is an allocator regression, not a live gameplay capture.
        let request = ArcherChildRequest {
            parent_entity_index: parent.source_entity_index,
            parent_entity_id: parent.source_entity_index,
            parent_word_0x96: session.state.entity_index,
            parent_roll: parent.roll,
            parent_position: parent.position,
            parent_fov: parent.shift_rot_y,
            target_entity_index: session.state.entity_index,
            target_class: 3,
            target_model: 0,
            target_position: session.state.position,
        };
        let slot = if arrow {
            construct_archer_arrow(&mut arena, &mut terrain, request)
                .unwrap()
                .source_entity_index
        } else {
            construct_campaign_archer(&mut arena, &mut terrain, 233, archer_position(), 1234)
                .unwrap()
                .source_entity_index
        };
        assert_eq!(slot, replaced);
        assert_eq!(arena.slot_generation(slot), generation.wrapping_add(1));
        assert_eq!(arena.objects.map_chains.tile_head(old_tile), 0);
        assert_eq!(terrain.planes().entity_indices[usize::from(old_tile)], 0);
        let new_tile = arena.objects.map_chains.tile_of(slot);
        assert_eq!(
            terrain.planes().entity_indices[usize::from(new_tile)] as u16,
            arena.objects.map_chains.tile_head(new_tile)
        );
        let before = (
            arena.global_rng,
            arena.class5_model4_constructor_phase,
            arena.authored_class5_archer_children().len(),
            arena.authored_class5().len(),
        );
        assert!(construct_archer_arrow(&mut arena, &mut terrain, request).is_none());
        assert!(
            construct_campaign_archer(&mut arena, &mut terrain, 234, archer_position(), 1000)
                .is_none()
        );
        assert_eq!(
            (
                arena.global_rng,
                arena.class5_model4_constructor_phase,
                arena.authored_class5_archer_children().len(),
                arena.authored_class5().len()
            ),
            before
        );
    }
    for capacity in 0..=2 {
        let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
        let session = inspection.level2_reset_session().unwrap();
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let mut runtime = session.runtime.clone();
        for row in &mut arena.entities {
            row.set_control_flags(
                row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
            );
        }
        let old_tile = (0..=u16::MAX)
            .find(|tile| arena.objects.map_chains.tile_head(*tile) == 0)
            .unwrap();
        let old_position = Position {
            x: ((old_tile & 255) << 8) + 128,
            y: (old_tile & 0xff00) + 128,
            z: 128,
        };
        // Capture lower addresses before the root exists. Their death
        // products must wait for the following ascending source scan.
        let mut replaced = Vec::new();
        for _ in 0..capacity {
            let victim = crate::world::effects::allocate(
                &mut arena,
                &mut terrain,
                sim_definition::adapter::mc2_effect_definition(
                    crate::level_definition::EffectKind::Impact,
                ),
                old_position,
                &inspection.presentation().particles,
            )
            .unwrap()
            .unwrap();
            replaced.push((victim, arena.slot_generation(victim)));
        }
        let parent = construct_campaign_archer(
            &mut arena,
            &mut terrain,
            232,
            archer_position(),
            ARCHER_MAX_LIFE,
        )
        .unwrap();
        let slot = parent.source_entity_index;
        let old = arena.handle(slot).unwrap();
        let root = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        root.action = ARCHER_ACTION_KILL;
        root.source_byte_3e = 0;
        root.phase = 0;
        root.mana = 321;
        let initial_rng = root.entity_rng;
        arena
            .objects
            .source_owner
            .insert(slot, session.state.entity_index);
        arena.objects.exhaust_new_event_capacity_for_test();
        arena.rebuild_source_free_arena();
        assert_eq!(arena.objects.free_slot_count(), 0);
        let families = arena.rebuilt_class5_model_slots();
        step_source_runtime(
            &mut arena,
            &mut runtime,
            &mut terrain,
            &inspection.presentation().particles,
            slot,
            &families,
            &[],
            &[],
        )
        .unwrap();
        assert!(arena.resolve(old).is_some());
        let root = arena
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert!(!root.drawing_enabled);
        assert_eq!(root.source_byte_3e, 1);
        assert_eq!(root.entity_rng, next_rng16(initial_rng));
        assert_eq!(arena.objects.source_owner(slot), 0);
        if capacity > 0 {
            let (child, generation) = replaced[0];
            assert!(child < slot);
            let sphere = arena
                .spheres()
                .iter()
                .find(|row| row.source_entity_index == child)
                .unwrap();
            assert_eq!(sphere.position, parent.position);
            assert_eq!(sphere.mana, 321);
            assert_eq!(sphere.player_entity_index, session.state.entity_index);
            assert!(sphere.active && !sphere.pending_delete);
            assert_eq!(sphere.phase, child as u8);
            // 500C0 colors the default neutral 512 packet before 36BA0
            // copies this Archer's mana and owner. Those copies do not
            // execute 36920 or change the retained collision axes.
            assert_eq!(
                (
                    sphere.particle_index,
                    sphere.collision_yaw,
                    sphere.collision_pitch,
                    sphere.collision_roll,
                    sphere.collision_fov,
                ),
                (53, 28, 28, 28, 28)
            );
            assert_eq!(arena.slot_generation(child), generation.wrapping_add(1));
        }
        if capacity == 2 {
            let (child, generation) = replaced[1];
            let burst = &arena.entities[usize::from(child)];
            assert_eq!((burst.class, burst.model, burst.action), (10, 1, 1));
            assert_eq!(burst.position, parent.position);
            assert_eq!(burst.source_id, slot);
            assert!(!burst.drawing_disabled());
            assert_eq!(arena.slot_generation(child), generation.wrapping_add(1));
        }
        assert_eq!(arena.objects.map_chains.tile_head(old_tile), 0);
        assert_eq!(terrain.planes().entity_indices[usize::from(old_tile)], 0);
        assert!(
            arena
                .allocate_source_slot_with_terrain(&mut terrain)
                .is_none()
        );
        arena.reclaim_hidden_archer_rows_at_source_boundary();
        arena
            .rebuild_source_arena_with_terrain(&mut terrain, &[])
            .unwrap();
        assert!(arena.resolve(old).is_none());
        if capacity > 0 {
            let child = replaced[0].0;
            // The palette resolver is an explicit callback input here;
            // actual player-color lookup belongs to the root adapter.
            let (economy, entities) = (&mut arena.objects, &mut arena.entities);
            assert!(
                economy.step_mana_sphere_slot(child, &terrain, entities, |owner| {
                    assert_eq!(owner, session.state.entity_index);
                    105
                },)
            );
            let sphere = arena
                .spheres()
                .iter()
                .find(|row| row.source_entity_index == child)
                .unwrap();
            assert_eq!(
                (
                    sphere.particle_index,
                    sphere.collision_yaw,
                    sphere.collision_pitch,
                    sphere.collision_roll,
                    sphere.collision_fov,
                ),
                (106, 28, 28, 28, 28)
            );
            assert_eq!(sphere.phase, (child as u8).wrapping_add(1));
        }
    }
}

#[test]
fn archer_free_stack_reuse_retires_raw_packet_through_hidden_reclaim() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let mut runtime = session.runtime.clone();
    let position = archer_position();
    let slot = crate::world::effects::allocate(
        &mut arena,
        &mut terrain,
        sim_definition::adapter::mc2_effect_definition(
            crate::level_definition::EffectKind::DarkSmoke,
        ),
        position,
        &inspection.presentation().particles,
    )
    .unwrap()
    .unwrap();
    let raw_handle = arena.handle(slot).unwrap();
    let raw_rng = arena.entities[usize::from(slot)].entity_rng;
    // Reproduce the actual raw/pool boundary seen in A1's 3aa trace.
    // The pool owns the address; an old raw packet still has class10/14.
    crate::world::effects::sync_position(
        &mut arena,
        &mut terrain,
        slot,
        position,
        false,
        false,
    )
    .unwrap();
    arena.objects.release_slot(slot, Some(raw_rng));
    assert!(arena.entities[usize::from(slot)].active);
    let parent =
        construct_campaign_archer(&mut arena, &mut terrain, 232, position, ARCHER_MAX_LIFE)
            .unwrap();
    assert_eq!(parent.source_entity_index, slot);
    assert!(!arena.entities[usize::from(slot)].active);
    assert_eq!(arena.entities[usize::from(slot)].class, 0);
    assert!(arena.resolve(raw_handle).is_none());
    let root_handle = arena.handle(slot).unwrap();
    assert_eq!(
        root_handle.generation,
        raw_handle.generation.wrapping_add(1)
    );
    for row in &mut arena.entities {
        row.set_control_flags(
            row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
        );
    }
    arena.objects.exhaust_new_event_capacity_for_test();
    arena.rebuild_source_free_arena();
    let root = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    root.action = ARCHER_ACTION_KILL;
    root.source_byte_3e = 0;
    root.phase = 0;
    root.mana = 0;
    let families = arena.rebuilt_class5_model_slots();
    step_source_runtime(
        &mut arena,
        &mut runtime,
        &mut terrain,
        &inspection.presentation().particles,
        slot,
        &families,
        &[],
        &[],
    )
    .unwrap();
    assert!(arena.resolve(root_handle).is_some());
    assert!(
        !arena
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .drawing_enabled
    );
    assert_eq!(arena.objects.free_slot_count(), 0);
    // The real following-pass owner sequence unlinks, then releases.
    crate::world::effects::sync_position(
        &mut arena,
        &mut terrain,
        slot,
        position,
        false,
        false,
    )
    .unwrap();
    arena.reclaim_hidden_archer_rows_at_source_boundary();
    assert!(arena.handle(slot).is_none());
    assert!(arena.resolve(root_handle).is_none());
    assert_eq!(arena.objects.free_slot_count(), 1);
    arena.reclaim_hidden_archer_rows_at_source_boundary();
    assert_eq!(arena.objects.free_slot_count(), 1);
    let replacement =
        construct_campaign_archer(&mut arena, &mut terrain, 233, position, ARCHER_MAX_LIFE)
            .unwrap();
    assert_eq!(replacement.source_entity_index, slot);
    assert_eq!(
        arena.handle(slot).unwrap().generation,
        root_handle.generation.wrapping_add(1)
    );
}

#[test]
fn archer_follow_helpers_compare_source_identity_and_live_collision_width() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let mut root = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap();
    root.actual_speed = 0;
    // Common cadence of sub_1C310 (4/30), sub_1C560 (30), and 1D8C0 (8).
    root.source_byte_3e = 120;
    root.shift_rot_x = 256;
    let mut target = target_in_arena(
        &session.session.state.live.arena,
        root.source_entity_index,
    )
    .unwrap();
    target.entity_index = 777;
    target.position.x = root.position.x.wrapping_add(1000);
    let mut peer = target;
    peer.entity_index = 778;
    // Outside the old hard-coded 128, inside the retained collision width.
    peer.position.x = root.position.x.wrapping_add(192);
    // An earlier callback can kill/hide a member of the frozen peer list.
    // The attack helper still uses that member's geometry this pass.
    peer.life = -1;
    peer.control_flags |= ENTITY_DRAW_DISABLED_BIT;
    let relation = |target: ArcherTarget, source_id| ArcherRelation {
        slot: target.entity_index,
        target,
        source_id,
        parent: 0,
        stage_index: 0,
        stage_mode: 0,
        stage_relation: 0,
        attacker: 0,
        yaw: 0,
        roll: 0,
        half_width: 0,
        frozen_class5_member: true,
    };
    let self_target = ArcherTarget {
        entity_index: root.source_entity_index,
        position: root.position,
        ..target
    };
    for same_identity in [true, false] {
        let relations = [
            relation(self_target, 42),
            relation(target, 43),
            relation(peer, if same_identity { 42 } else { 44 }),
        ];
        let expected_roll = if same_identity {
            heading_for_positions(root.position, target.position)
        } else {
            heading_for_positions(peer.position, root.position)
        } as i16;
        for action in [
            ARCHER_ACTION_ATTACK,
            ARCHER_ACTION_LINK,
            ARCHER_ACTION_IDLE_VISUAL,
        ] {
            let mut source = root;
            source.action = action;
            source.word_0x96_150 = target.entity_index;
            let mut word_0x32 = target.entity_index;
            let mut runtime = session.runtime.clone();
            runtime.stage_variables[1].kind = 5;
            runtime.stage_variables[1].flags = 0;
            runtime.stage_variables[1].relation =
                RuntimeRelation::LiveEntity(target.entity_index);
            let mut context = empty_context(&terrain);
            context.target = Some(target);
            context.peers = std::slice::from_ref(&peer);
            context.relations = &relations;
            context.stage = ArcherStageState {
                index: 1,
                mode: 5,
                ..ArcherStageState::default()
            };
            context.stage_runtime = Some(&mut runtime);
            match action {
                ARCHER_ACTION_ATTACK => {
                    step_archer_action34(&mut source, &mut context);
                }
                ARCHER_ACTION_LINK => {
                    step_archer_action35(&mut source, &mut word_0x32, &mut context);
                }
                _ => {
                    step_archer_action39(&mut source, &mut context);
                }
            }
            assert_eq!(
                source.roll, expected_roll,
                "action {action}, shared id {same_identity}"
            );
        }
    }
}

#[test]
fn archer_guard_scan_preserves_source_axis_promotion_at_world_boundary() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let root = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap();
    for seam_on_x in [true, false] {
        let mut source = root;
        source.position.x = 16;
        source.position.y = 16;
        source.position.z = terrain.ground_height(source.position);
        source.actual_speed = 0;
        source.action = ARCHER_ACTION_IDLE_VISUAL;
        source.source_byte_3e = ARCHER_DESCRIPTOR_CADENCE;
        source.source_byte_39 = 1;
        let mut target = target_in_arena(
            &session.session.state.live.arena,
            session.state.entity_index,
        )
        .unwrap();
        target.control_flags &= !0x20;
        target.position = source.position;
        if seam_on_x {
            target.position.x = u16::MAX - 15;
        } else {
            target.position.y = u16::MAX - 15;
        }
        source.yaw = heading_for_positions(source.position, target.position) as i16;
        let mut runtime = session.runtime.clone();
        runtime.stage_variables[1].relation = RuntimeRelation::AxisScalar(
            u32::from(source.position.x) | (u32::from(source.position.y) << 16),
        );
        let mut context = empty_context(&terrain);
        context.entities = std::slice::from_ref(&target);
        context.stage = ArcherStageState {
            index: 1,
            mode: 2,
            ..ArcherStageState::default()
        };
        context.stage_runtime = Some(&mut runtime);
        step_archer_action39(&mut source, &mut context);
        assert_eq!(
            source.action,
            if seam_on_x {
                ARCHER_ACTION_IDLE_VISUAL
            } else {
                ARCHER_ACTION_ATTACK
            }
        );
        assert_eq!(context.stage.mode, if seam_on_x { 2 } else { 10 });
    }
}

#[test]
fn archer_death_and_arrow_reflection_read_the_retained_family_identity() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let root = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap();
    let mut economy = session.world_objects().clone();
    let state = economy
        .authored_class5_archer
        .iter_mut()
        .find(|state| state.source_entity_index == root.source_entity_index)
        .unwrap();
    assert_eq!(state.control_flags, 0x0c, "NewEvent and AddEventToMap retain both source flags");
    state.entity_id = 42;
    state.control_flags |= 0x10;
    assert_eq!(
        economy.archer_arrow_target_properties(root.source_entity_index, &[]),
        Some((5, 4, 0x1c, ARCHER_MANA))
    );
    let parent = economy
        .allocate_authored_archer(
            233,
            Position {
                x: root.position.x.wrapping_add(1000),
                ..root.position
            },
            &terrain,
        )
        .unwrap();
    let arrow = economy
        .allocate_archer_child_packet(ArcherChildRequest {
            parent_entity_index: parent.source_entity_index,
            parent_entity_id: parent.source_entity_index,
            parent_word_0x96: root.source_entity_index,
            parent_roll: parent.roll,
            parent_position: parent.position,
            parent_fov: parent.shift_rot_y,
            target_entity_index: root.source_entity_index,
            target_class: 5,
            target_model: ARCHER_MODEL,
            target_position: root.position,
        })
        .unwrap();
    // The next projectile callback begins at the target's collision centre.
    economy
        .authored_class5_archer_children
        .last_mut()
        .unwrap()
        .position = Position {
        z: root
            .position
            .z
            .wrapping_add(ARCHER_COLLISION_VERTICAL_OFFSET),
        ..root.position
    };
    let (_, damage, reflection) = economy.step_authored_class5_archer_child_slot(
        arrow.source_entity_index,
        &terrain,
        &[],
    );
    assert!(damage.is_none());
    assert_eq!(reflection, Some(root.source_entity_index));
    let reflected = economy.authored_class5_archer_children.last().unwrap();
    assert_eq!((reflected.entity_id, reflected.subspell_index), (42, 500));
    assert!(reflected.drawing_enabled);
    let source = economy
        .authored_class5
        .iter_mut()
        .find(|source| source.source_entity_index == root.source_entity_index)
        .unwrap();
    source.action = ARCHER_ACTION_KILL;
    source.source_byte_3e = 0;
    economy
        .step_authored_archer_slot(root.source_entity_index, empty_context(&terrain), &terrain)
        .unwrap();
    assert_eq!(economy.death_bursts.last().unwrap().id_entity_index, 42);
    assert!(
        !economy
            .authored_class5
            .iter()
            .find(|source| source.source_entity_index == root.source_entity_index)
            .unwrap()
            .drawing_enabled
    );
}

#[test]
fn archer_stationary_damage_and_disabled_callback_use_one_authority() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let attacker = session.state.entity_index;
    let terrain = session.session.state.live.terrain.clone();
    let root = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap();
    let mut arena = session.world_objects().clone();
    assert!(
        !arena
            .authored_class5_runtime
            .iter()
            .any(|row| row.source_entity_index == root.source_entity_index)
    );
    let index = arena
        .authored_class5
        .iter()
        .position(|row| row.source_entity_index == root.source_entity_index)
        .unwrap();
    arena.authored_class5[index].action = ARCHER_ACTION_STATIONARY;
    assert!(arena.submit_authored_archer_damage(root.source_entity_index, attacker, 20));
    assert!(arena.submit_authored_archer_damage(root.source_entity_index, attacker, 30));
    let mut context = empty_context(&terrain);
    context.pending_damage = arena.authored_class5_archer[0].pending_damage;
    let result = arena
        .step_authored_archer_slot(root.source_entity_index, context, &terrain)
        .unwrap();
    assert!(result.effects.consumed_pending_damage);
    let hit = arena.authored_class5[index];
    assert_eq!(
        (
            hit.life,
            hit.action,
            hit.word_0x96_150,
            hit.pending_word_0x62
        ),
        (950, 34, attacker, 0)
    );
    assert_eq!(
        arena.authored_class5_archer[0].pending_damage, 50,
        "source retains the consumed dword payload"
    );
    assert_eq!(hit.entity_rng, next_rng16(root.entity_rng));
    assert_eq!(hit.source_byte_3e, root.source_byte_3e.wrapping_add(1));

    arena.authored_class5[index].action = ARCHER_ACTION_ATTACK_VISUAL;
    let before = arena.clone();
    assert!(
        arena
            .step_authored_archer_slot(
                root.source_entity_index,
                empty_context(&terrain),
                &terrain
            )
            .is_none()
    );
    assert_eq!(
        arena, before,
        "str50[38] has no callback, RNG or phase epilogue"
    );

    arena.authored_class5[index].action = ARCHER_ACTION_IDLE_VISUAL;
    arena.authored_class5[index].dword_0x10 = 91;
    let before = arena.authored_class5[index];
    arena
        .step_authored_archer_slot(root.source_entity_index, empty_context(&terrain), &terrain)
        .unwrap();
    let after = arena.authored_class5[index];
    assert_eq!(
        (after.position, after.entity_rng, after.action),
        (before.position, before.entity_rng, 39)
    );
    assert_eq!(
        after.dword_0x10, 0,
        "20140 resets dword10 even for StageVar's no-op mode0"
    );
    assert_eq!(after.source_byte_3e, before.source_byte_3e.wrapping_add(1));
}

#[test]
fn archer_stage_target_acquisition_keeps_cadence_and_post_hit_wrapper_order() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let mut root = session
        .fixture_world_objects_mut()
        .allocate_authored_archer(232, archer_position())
        .unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let mut runtime = session.runtime.clone();
    runtime.stage_variables[1].kind = 3;
    runtime.stage_variables[1].flags = 2;
    runtime.stage_variables[1].relation = RuntimeRelation::AxisScalar(9);
    let mut target = target_in_arena(
        &session.session.state.live.arena,
        session.state.entity_index,
    )
    .unwrap();
    target.entity_index = 777;
    target.class = 5;
    target.model = 9;
    target.position = root.position;
    let relations = [ArcherRelation {
        slot: 777,
        target,
        source_id: 777,
        parent: 0,
        stage_index: 0,
        stage_mode: 0,
        stage_relation: 0,
        attacker: 0,
        yaw: 0,
        roll: 0,
        half_width: 128,
        frozen_class5_member: true,
    }];
    root.action = ARCHER_ACTION_IDLE_VISUAL;
    root.actual_speed = 0;
    root.source_byte_3e = 1;
    let mut context = empty_context(&terrain);
    context.stage = ArcherStageState {
        index: 1,
        mode: 3,
        ..ArcherStageState::default()
    };
    context.relations = &relations;
    context.stage_runtime = Some(&mut runtime);
    step_archer_action39(&mut root, &mut context);
    assert_eq!(
        context.stage.relation, 0,
        "1D8C0 does not acquire outside its eight-visit gate"
    );
    root.source_byte_3e = 8;
    step_archer_action39(&mut root, &mut context);
    assert_eq!(
        (context.stage.relation, root.action, root.word_0x96_150),
        (777, 34, 777)
    );

    root.action = ARCHER_ACTION_IDLE_VISUAL;
    root.life = 1;
    root.pending_word_0x62 = session.state.entity_index;
    context.pending_damage = 2;
    context.stage.mode = 3;
    step_archer_action39(&mut root, &mut context);
    assert_eq!(root.life, -1);
    assert_eq!(
        (root.action, root.word_0x96_150),
        (34, 777),
        "1D7C0 performs its target check after the base lethal transition"
    );
    assert!(root.pending_word_0x62 == 0);
}

#[test]
fn archer_hidden_before_its_visit_executes_then_reclaims_next_pass() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let mut arena = session.world_objects().clone();
    let root = arena
        .allocate_authored_archer(232, archer_position(), &terrain)
        .unwrap();
    let row = arena
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == root.source_entity_index)
        .unwrap();
    row.action = ARCHER_ACTION_IDLE_VISUAL;
    row.drawing_enabled = false;
    let phase = row.source_byte_3e;
    arena
        .step_authored_archer_slot(root.source_entity_index, empty_context(&terrain), &terrain)
        .expect("hide does not remove an enabled same-pass callback");
    let retained = arena
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == root.source_entity_index)
        .unwrap();
    assert!(!retained.drawing_enabled);
    assert_eq!(retained.source_byte_3e, phase.wrapping_add(1));
    assert!(arena.map_chains.is_linked(root.source_entity_index));
    arena.reclaim_hidden_archer_rows_at_source_boundary();
    assert!(
        !arena
            .authored_class5
            .iter()
            .any(|row| row.source_entity_index == root.source_entity_index)
    );
    assert!(
        !arena
            .authored_class5_archer
            .iter()
            .any(|row| row.source_entity_index == root.source_entity_index)
    );
    assert!(!arena.map_chains.is_linked(root.source_entity_index));
}

#[test]
fn archer_house_defender_enters_real_family_and_consumes_constructor_mailbox() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let terrain = session.session.state.live.terrain.clone();
    let mut arena = session.world_objects().clone();
    let attacker = session.state.entity_index;
    let slot = arena
        .allocate_house_archer(
            1,
            attacker,
            HouseResidentRequest {
                position: archer_position(),
                model: 4,
                action: 33,
                attacker_entity_index: attacker,
            },
            &terrain,
        )
        .unwrap();
    assert!(
        !arena
            .house_residents
            .iter()
            .any(|row| row.source_entity_index == slot)
    );
    assert_eq!(
        arena.source_owner(slot),
        0,
        "the House does not copy its owner into AddArchers"
    );
    let root = arena
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!((root.action, root.pending_word_0x62), (33, attacker));
    let mut context = empty_context(&terrain);
    context.pending_damage = 1;
    arena
        .step_authored_archer_slot(slot, context, &terrain)
        .unwrap();
    let root = arena
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (root.life, root.action, root.word_0x96_150),
        (999, 34, attacker)
    );
}

#[test]
fn archer_arrow_flies_expires_then_reclaims_at_the_following_source_boundary() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let terrain = session.canonical_terrain();
    let mut economy = session.world_objects().clone();
    let position = Position {
        z: 20_000,
        ..archer_position()
    };
    let parent = economy
        .allocate_authored_archer(232, position, terrain)
        .unwrap();
    let packet = economy
        .allocate_archer_child_packet(ArcherChildRequest {
            parent_entity_index: parent.source_entity_index,
            parent_entity_id: parent.source_entity_index,
            parent_word_0x96: 1,
            parent_roll: 0,
            parent_position: position,
            parent_fov: 0,
            target_entity_index: 1,
            target_class: 3,
            target_model: 0,
            target_position: Position {
                y: position.y.wrapping_sub(5000),
                ..position
            },
        })
        .unwrap();
    let slot = packet.source_entity_index;
    let rng = economy.global_rng;
    let mut expected = packet.position;
    for remaining in (0..13).rev() {
        crate::move_entity(&mut expected, packet.yaw, packet.pitch, packet.actual_speed);
        let (live, damage, reflection) =
            economy.step_authored_class5_archer_child_slot(slot, terrain, &[]);
        assert!(reflection.is_none());
        assert!(live && damage.is_none());
        let child = economy.authored_class5_archer_children[0];
        assert_eq!(
            child.position, expected,
            "arrow keeps its ballistic altitude"
        );
        assert_eq!(child.life, remaining);
        assert!(child.drawing_enabled);
        assert_eq!(
            economy.global_rng,
            next_rng32(rng),
            "launch sound draws once"
        );
    }
    let (live, damage, reflection) =
        economy.step_authored_class5_archer_child_slot(slot, terrain, &[]);
    assert!(reflection.is_none());
    let damage = damage.expect("zero lifetime emits sub_10C80 even without a direct target");
    assert!(live);
    assert_eq!(
        (damage.position, damage.payload, damage.owner_entity_index),
        (expected, 250, parent.source_entity_index)
    );
    let child = economy.authored_class5_archer_children[0];
    assert_eq!(child.life, -1);
    assert!(child.active && !child.drawing_enabled);
    assert!(
        economy.map_chains.is_linked(slot),
        "same-pass hide retains allocation"
    );
    assert_eq!(economy.events.iter().filter(|event| matches!(event, EconomyEvent::PreparedSound { source_entity_index, sound_id: 33 | 34, .. } if *source_entity_index == slot)).count(), 1);
    economy.reclaim_hidden_archer_rows_at_source_boundary();
    assert!(economy.authored_class5_archer_children.is_empty());
    assert!(!economy.map_chains.is_linked(slot));
    assert!(economy.slots.free_slots.contains(&slot));
    assert_eq!(economy.authored_class5[0].life, 1000);
}

#[test]
fn archer_arrow_current_position_hit_type_filter_and_reflection() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let terrain = session.canonical_terrain();
    let mut economy = session.world_objects().clone();
    let mut imported = session.entities().to_vec();
    let target_slot = session.state.entity_index;
    for target in &mut imported {
        target.active = target.index == target_slot;
    }
    let target = &mut imported[usize::from(target_slot)];
    target.position = Position {
        z: 20_000,
        ..archer_position()
    };
    target.control_flags = 8;
    target.mana = 1000;
    let target_position = target.position;
    let target_height = target.array_fov();
    let position = Position {
        z: target.position.z.wrapping_add(target.array_yaw()),
        ..target.position
    };
    economy
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: target_slot,
            active: true,
            x: position.x,
            y: position.y,
        })
        .unwrap();
    let parent = economy
        .allocate_authored_archer(232, position, terrain)
        .unwrap();
    let packet = economy
        .allocate_archer_child_packet(ArcherChildRequest {
            parent_entity_index: parent.source_entity_index,
            parent_entity_id: parent.source_entity_index,
            parent_word_0x96: target_slot,
            parent_roll: 0,
            parent_position: position,
            parent_fov: 0,
            target_entity_index: target_slot,
            target_class: 3,
            target_model: 0,
            target_position: Position {
                y: position.y.wrapping_sub(5000),
                ..position
            },
        })
        .unwrap();
    let slot = packet.source_entity_index;
    let baseline = economy.clone();
    let (live, damage, reflection) =
        economy.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(live && reflection.is_none());
    let damage = damage.expect("current-position overlap is hit before movement");
    assert_eq!((damage.position, damage.payload), (position, 250));
    assert!(!economy.authored_class5_archer_children[0].drawing_enabled);

    let mut wrong_type = baseline.clone();
    wrong_type.authored_class5_archer_children[0].xtype = 5;
    let (_, damage, reflection) =
        wrong_type.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(
        damage.is_none() && reflection.is_none(),
        "sub_10780 must reject the wrong class even at the same position"
    );
    assert!(wrong_type.authored_class5_archer_children[0].drawing_enabled);

    imported[usize::from(target_slot)].control_flags |= 0x10;
    let mut reflected = baseline.clone();
    let (_, damage, reflection) =
        reflected.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(damage.is_none());
    assert_eq!(reflection, Some(target_slot));
    let arrow = reflected.authored_class5_archer_children[0];
    assert_eq!(
        (
            arrow.entity_id,
            arrow.word_0x96,
            arrow.xtype,
            arrow.xsubtype
        ),
        (target_slot, parent.source_entity_index, 5, ARCHER_MODEL)
    );
    assert_eq!(
        (arrow.life, arrow.subspell_index, arrow.yaw),
        (13, 500, packet.yaw.wrapping_add(1024) & 2047)
    );
    assert_eq!(
        arrow.entity_rng, packet.entity_rng,
        "strong reflection does not draw entity RNG"
    );
    assert_eq!(
        arrow.position.z,
        target_position.z.wrapping_add(target_height)
    );
    assert!(arrow.drawing_enabled);

    imported[usize::from(target_slot)].control_flags = 8 | 0x8000;
    let mut deflected = baseline.clone();
    let (_, damage, reflection) =
        deflected.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(damage.is_none() && reflection.is_some());
    let arrow = deflected.authored_class5_archer_children[0];
    assert_eq!(arrow.entity_rng, next_rng16(packet.entity_rng));
    assert_eq!(arrow.subspell_index, 250);
    assert_eq!(
        arrow.yaw,
        arrow
            .roll
            .wrapping_add((arrow.entity_rng % 45) as i16)
            .wrapping_sub(22)
    );

    let mut buried = baseline;
    let child = &mut buried.authored_class5_archer_children[0];
    child.position.z = -1000;
    child.pitch = 0;
    let (_, damage, reflection) =
        buried.step_authored_class5_archer_child_slot(slot, terrain, &[]);
    assert!(damage.is_some() && reflection.is_none());
    assert_eq!(
        buried.authored_class5_archer_children[0].life, 13,
        "terrain collision does not post-decrement lifetime"
    );
}

#[test]
fn skeleton_arrow_uses_particle_axes_to_hit_an_adjacent_map_cell() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let session = inspection.level2_reset_session().unwrap();
    let terrain = session.canonical_terrain();
    let mut economy = session.world_objects().clone();
    let mut imported = session.entities().to_vec();
    let target_slot = session.state.entity_index;
    for row in &mut imported { row.active = row.index == target_slot; }
    let target_position = Position { x: 0x08ff, y: 0x7000, z: 20_000 };
    let arrow_position = Position { x: 0x0901, ..target_position };
    let target = &mut imported[usize::from(target_slot)];
    target.set_position(target_position);
    target.set_control_flags(8);
    target.set_mana(1000);
    target.record[86..94].fill(0);
    economy.map_chains.sync_entity(RenderableMapSeed {
        entity_index: target_slot, active: true, x: target_position.x, y: target_position.y,
    }).unwrap();
    let parent = economy.allocate_authored_archer(232, arrow_position, terrain).unwrap();
    let packet = economy.allocate_archer_child_packet(ArcherChildRequest {
        parent_entity_index: parent.source_entity_index,
        parent_entity_id: parent.source_entity_index,
        parent_word_0x96: target_slot, parent_roll: 0,
        parent_position: arrow_position, parent_fov: 0,
        target_entity_index: target_slot, target_class: 3, target_model: 0,
        target_position,
    }).unwrap();
    let slot = packet.source_entity_index;
    let particle = inspection.presentation().particles[203];
    let arrow = economy.authored_class5_archer_children.iter_mut()
        .find(|arrow| arrow.source_entity_index == slot).unwrap();
    arrow.particle_index = 203;
    arrow.subspell_index = 400;
    arrow.collision_half_width = (particle.speed / 2).wrapping_mul(2) as i16;
    arrow.collision_vertical_offset = (particle.rotation_speed / 2) as i16;
    arrow.collision_half_height = (particle.rotation_speed / 2).wrapping_mul(2) as i16;
    assert_eq!((arrow.collision_half_width, arrow.collision_vertical_offset, arrow.collision_half_height), (44, 30, 60));
    let arena = SourceArena::new(imported.clone().into_boxed_slice(), economy.clone());
    let shape = crate::native_world::source_target::read(&arena, Default::default(), slot)
        .unwrap().unwrap().collision.unwrap();
    assert_eq!((shape.half_width, shape.vertical_offset, shape.half_height), (44, 30, 60));
    let actor = crate::native_world::area_damage::read_arena_actor(&arena, slot).unwrap();
    assert_eq!((actor.shape.half_width, actor.shape.vertical_offset, actor.shape.half_height), (44, 30, 60));
    let mut point_arrow = economy.clone();
    point_arrow.authored_class5_archer_children.iter_mut()
        .find(|arrow| arrow.source_entity_index == slot).unwrap().collision_half_width = 0;
    let (_, miss, _) = point_arrow.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(miss.is_none(), "a point search cannot reach the neighboring tile");
    let (_, hit, reflection) = economy.step_authored_class5_archer_child_slot(slot, terrain, &imported);
    assert!(reflection.is_none());
    assert_eq!(hit.expect("particle203 width reaches the actual neighboring-cell target").payload, 400);
    assert!(!economy.authored_class5_archer_children.iter().find(|arrow| arrow.source_entity_index == slot).unwrap().drawing_enabled);
    for (life, flags, mana, reflects) in [
        (1000, 8, 1000, false),
        (-1, 8, 1000, false),
        (1000, 8 | ENTITY_DRAW_DISABLED_BIT, 1000, false),
        (1000, 8 | 0x10, 0, true),
        (1000, 8 | 0x10, -1, false),
    ] {
        let mut current = arena.clone();
        let target = &mut current.entities[usize::from(target_slot)];
        target.set_life(life);
        target.set_control_flags(flags);
        target.set_mana(mana);
        let frame = crate::native_world::source_target::arrow_collision_frame(
            &current, slot, Default::default(),
        ).unwrap();
        let (_, damage, reflection) = current.objects.step_authored_class5_archer_child_with_frame(slot, terrain, &frame);
        assert_eq!(reflection, reflects.then_some(target_slot));
        if !reflects {
            assert_eq!(damage.expect("current linked target remains hittable regardless of life or hide bit").payload, 400);
        }
    }
    for (depth, should_hit) in [(128_i16, true), (0, false)] {
        let mut current = arena.clone();
        let target = &mut current.entities[usize::from(target_slot)];
        target.set_position(Position { y: 0x7060, ..target_position });
        target.record[90..92].copy_from_slice(&depth.to_le_bytes());
        let frame = crate::native_world::source_target::arrow_collision_frame(
            &current, slot, Default::default(),
        ).unwrap();
        let entry = frame.targets.iter().find(|entry| entry.target.source_slot == target_slot).unwrap();
        assert_eq!((entry.target.half_width, entry.half_depth), (0, depth));
        let (_, damage, _) = current.objects.step_authored_class5_archer_child_with_frame(slot, terrain, &frame);
        assert_eq!(damage.is_some(), should_hit,
            "the current source Y extent controls arrow collision independently of X");
    }
    for (arrow_z, target_z, should_hit) in [(10_000, 10_040, true), (32_760, -32_700, false)] {
        let mut current = arena.clone();
        current.objects.authored_class5_archer_children.iter_mut()
            .find(|arrow| arrow.source_entity_index == slot).unwrap().position.z = arrow_z;
        current.entities[usize::from(target_slot)]
            .set_position(Position { z: target_z, ..target_position });
        let frame = crate::native_world::source_target::arrow_collision_frame(
            &current, slot, Default::default(),
        ).unwrap();
        let (_, damage, _) = current.objects.step_authored_class5_archer_child_with_frame(slot, terrain, &frame);
        assert_eq!(damage.is_some(), should_hit,
            "source promotes signed Z and offsets before calculating separation");
    }
}

#[test]
fn archer_rows_are_the_complete_group20_source_order() {
    assert_eq!(ARCHER_AUTHORED_ROWS, [232, 233, 234, 235]);
    assert!(
        ARCHER_AUTHORED_ROWS
            .windows(2)
            .all(|rows| rows[1] == rows[0].wrapping_add(1))
    );
    assert!(
        ARCHER_AUTHORED_ROWS
            .iter()
            .copied()
            .all(is_authored_archer_row)
    );
    assert!(!is_authored_archer_row(231));
    assert!(!is_authored_archer_row(236));
}

#[test]
fn archer_typed_defaults_and_supplied_asset_bindings_reach_consumers() {
    use crate::level_definition::ARCHER_CLASS_PROPERTIES;

    let payload = archer_constructor_payload(147, 0, 232, 3, archer_position(), ARCHER_MAX_LIFE);
    assert_eq!(ARCHER_MAX_LIFE, ARCHER_CLASS_PROPERTIES.max_life);
    assert_eq!((payload.max_life, payload.life, payload.mana), (1_000, 1_000, 500));
    assert_eq!((payload.descriptor_index, payload.particle_index), (75, 0));
    assert_eq!((MC2_ARCHER_ASSETS.arrow, MC2_ARCHER_ASSETS.visuals.attack_primary,
        MC2_ARCHER_ASSETS.visuals.attack_secondary), (195, 206, 1));

    // Distinct supplied bindings prove that the kernel consumes its
    // adapter's selection, rather than reproducing MC2 numeric literals.
    let visuals = ArcherVisualBindings { idle: 901, attack_primary: 902, attack_secondary: 903 };
    let mut source = payload.into_class5_source();
    assert_eq!(archer_idle_visual(&mut source, visuals).particle_index, 901);
    source.entity_rng = 3;
    assert_eq!(archer_attack_visual(&mut source, None, visuals).particle_index, 902);
    source.entity_rng = 0;
    assert_eq!(archer_attack_visual(&mut source, None, visuals).particle_index, 903);
    let request = ArcherChildRequest {
        parent_entity_index: 147, parent_entity_id: 147, parent_word_0x96: 1,
        parent_roll: 0, parent_position: archer_position(), parent_fov: 0,
        target_entity_index: 1, target_class: 3, target_model: 0,
        target_position: Position { y: archer_position().y.wrapping_add(512), ..archer_position() },
    };
    assert_eq!(archer_child_packet(900, 0, request, 904).particle_index, 904);
    let altered = archer_constructor_payload(147, 0, 232, 3, archer_position(), 1_234);
    assert_eq!(altered.mana, 617, "constructor mana follows the actual maximum life");
}

#[test]
fn archer_constructor_payload_preserves_pose_rng_and_descriptor_cadence() {
    let slot = 147_u16;
    let initial_rng = 0x1357_u16;
    let entity_rng = initial_rng.wrapping_mul(9_377).wrapping_add(9_439);
    let payload = archer_constructor_payload(
        slot,
        initial_rng,
        232,
        3,
        archer_position(),
        ARCHER_MAX_LIFE,
    );
    assert_eq!(payload.entity_rng, entity_rng);
    assert_eq!(payload.initial_dword_0x10, 47);
    assert_eq!(payload.dword_0x10, 47);
    assert_eq!(payload.source_class, ARCHER_SOURCE_CLASS);
    assert_eq!(payload.model, ARCHER_MODEL);
    assert_eq!(payload.action, ARCHER_ACTION);
    assert_eq!(
        (
            payload.minimum_speed,
            payload.maximum_speed,
            payload.actual_speed,
            payload.max_life,
            payload.life,
            payload.mana,
            payload.max_mana,
            payload.subspell_index,
        ),
        (30, 0, 30, 1_000, 1_000, 500, 0, 500)
    );
    assert_eq!(payload.byte_0x38, 1);
    assert_eq!(payload.descriptor_index, 75);
    assert_eq!(payload.source_byte_39, 31);
    assert_eq!(payload.xtype, 3);
    assert_eq!(payload.source_byte_3e, 3);
    assert_eq!(payload.particle_index, 0);
    assert_eq!(
        (payload.yaw, payload.pitch, payload.roll, payload.fov),
        (661, 661, 661, 0)
    );
    let other = archer_constructor_payload(slot, 0, 232, 3, archer_position(), ARCHER_MAX_LIFE);
    assert_eq!(
        (other.yaw, other.pitch, other.roll, other.fov),
        (1246, 1246, 1246, 0)
    );
    assert_ne!(
        payload.yaw, other.yaw,
        "particle dimensions must not erase seeded facing"
    );
    assert_eq!((other.shift_rot_x, other.shift_rot_y), (128, 256));
    assert_eq!((payload.shift_rot_x, payload.shift_rot_y), (128, 256));
    assert!(payload.active && payload.drawing_enabled);
}

#[test]
fn archer_action_packets_and_allocator_branches() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Archer model-local session");
    let baseline_hash = session.campaign_state_hash();

    let mut rows = Vec::new();
    for authored_index in ARCHER_AUTHORED_ROWS {
        rows.push(
            session
                .fixture_world_objects_mut()
                .allocate_authored_archer(authored_index, archer_position())
                .expect("every authored Archer row allocates"),
        );
    }
    assert_eq!(
        rows.iter()
            .map(|source| source.authored_index)
            .collect::<Vec<_>>(),
        ARCHER_AUTHORED_ROWS
    );
    assert!(rows.iter().all(|source| {
        source.model == ARCHER_MODEL
            && source.action == ARCHER_ACTION
            && source.minimum_speed == ARCHER_MINIMUM_SPEED
            && source.maximum_speed == ARCHER_MAXIMUM_SPEED
            && source.actual_speed == ARCHER_MINIMUM_SPEED
            && source.max_life == ARCHER_MAX_LIFE
            && source.life == ARCHER_MAX_LIFE
            && source.mana == ARCHER_MANA
            && source.max_mana == ARCHER_MAX_MANA
            && source.subspell_index == ARCHER_SUBSPELL_INDEX
            && source.particle_index == MC2_ARCHER_ASSETS.visuals.idle
            && source.yaw == (source.entity_rng & 0x7ff) as i16 - 1
            && source.pitch == source.yaw
            && source.roll == source.yaw
            && source.fov == 0
            && source.shift_rot_x == ARCHER_SHIFT_ROT_X
            && source.shift_rot_y == ARCHER_SHIFT_ROT_Y
            && source.active
            && source.drawing_enabled
    }));
    assert_eq!(session.world_objects().authored_class5_archer().len(), 4);
    assert!(
        session
            .world_objects()
            .authored_class5_archer()
            .iter()
            .all(|state| state.control_flags == 12)
    );
    let collision_targets = session.world_objects().fireball_collision_targets(&[]);
    let collision = collision_targets
        .iter()
        .find(|target| target.source_slot == rows[0].source_entity_index)
        .unwrap();
    assert_eq!(
        (
            collision.half_width,
            collision.vertical_offset,
            collision.half_height
        ),
        (128, 125, 256)
    );
    let upper_hit = Position {
        z: collision.position.z + 380,
        ..collision.position
    };
    assert!(crate::combat::collision::source_entities_overlap(
        upper_hit,
        1,
        0,
        1,
        collision.position,
        collision.half_width,
        collision.vertical_offset,
        collision.half_height,
    ));
    assert!(!crate::combat::collision::source_entities_overlap(
        Position {
            z: upper_hit.z + 2,
            ..upper_hit
        },
        1,
        0,
        1,
        collision.position,
        collision.half_width,
        collision.vertical_offset,
        collision.half_height,
    ));
    assert!(
        session
            .world_objects()
            .authored_class5_archer()
            .iter()
            .all(|state| {
                state.byte_0x38 == 1
                    && state.xtype == 3
                    && state.descriptor_index == MC2_ARCHER_ASSETS.descriptor
                    && state.pending_damage == 0
                    && state.word_0x34 == 0
            })
    );

    let no_slot_phase = session.world_objects().class5_model4_constructor_phase;
    let no_slot_rng = session.world_objects().source_rng.clone();
    session.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(
        session
            .fixture_world_objects_mut()
            .allocate_authored_archer(235, archer_position())
            .is_none()
    );
    assert_eq!(
        session.world_objects().class5_model4_constructor_phase,
        no_slot_phase
    );
    assert_eq!(session.world_objects().source_rng, no_slot_rng);

    let mut source = rows[0];
    let source_before = source;
    source.source_byte_3e = 1;
    let mut word_0x32 = 0;
    let mut context = empty_context(&session.session.state.live.terrain);
    let effects = step_archer_action33(&mut source, &mut word_0x32, &mut context);
    assert!(effects.moved);
    assert_eq!(source.action, ARCHER_ACTION);
    assert_eq!(source.entity_rng, source_before.entity_rng);
    assert_eq!(source.roll, source_before.roll);
    assert_eq!(word_0x32, 0);

    let target = ArcherTarget {
        entity_index: 777,
        class: 3,
        model: 0,
        action: 0,
        active: true,
        life: 1_000,
        control_flags: 0,
        minimum_speed: 0,
        maximum_speed: 0,
        actual_speed: 0,
        dword_0x10: 0,
        word_0x248: 0,
        word_0x32: 0,
        word_0x96_150: 0,
        position: source.position,
    };
    let mut attack_source = source_before;
    attack_source.action = ARCHER_ACTION_ATTACK;
    attack_source.source_byte_3e = ARCHER_DESCRIPTOR_CADENCE;
    attack_source.word_0x96_150 = target.entity_index;
    let mut attack_context = ArcherActionContext {
        terrain: &session.session.state.live.terrain,
        visuals: MC2_ARCHER_ASSETS.visuals,
        control_flags: 4,
        pending_damage: 0,
        linked_head: 0,
        linked: &[],
        target: Some(target),
        entities: &[],
        fallback_entities: &[],
        peers: &[],
        relations: &[],
        stage: ArcherStageState::default(),
        stage_runtime: None,
    };
    let attack_effects = step_archer_action34(&mut attack_source, &mut attack_context);
    let request = attack_effects
        .child_request
        .expect("action-34 cadence emits Archer child request");
    assert_eq!(request.target_entity_index, target.entity_index);
    assert_eq!(request.target_class, target.class);
    assert_eq!(request.target_model, target.model);
    assert_eq!(
        attack_effects.target_feedback_entity,
        Some(target.entity_index)
    );

    let child = archer_child_packet(900, 0x2468, request, MC2_ARCHER_ASSETS.arrow);
    assert_eq!(child.entity_id, attack_source.source_entity_index);
    assert_eq!(child.parent_entity_index, attack_source.source_entity_index);
    assert_eq!(child.entity_rng, 0x2468);
    assert_eq!(
        (
            child.source_class,
            child.model,
            child.action,
            child.minimum_speed,
            child.actual_speed,
            child.max_life,
            child.life,
            child.subspell_index,
            child.particle_index,
        ),
        (9, 13, 13, 384, 384, 13, 13, 250, 195)
    );
    assert_eq!(child.word_0x96, request.parent_word_0x96);
    assert_eq!((child.xtype, child.xsubtype), (target.class, target.model));
    assert_eq!(child.fov, 0, "NewEvent body fov stays zero while particle axes are bound separately");
    assert_eq!(child.position.z, attack_source.position.z + 128);
    assert!(child.active && child.drawing_enabled);

    // A full source arena must refuse the child before touching source
    // RNG/map state. The shared carrier remains the integration owner.
    let child_no_slot_rng = session.world_objects().source_rng.clone();
    assert!(
        session
            .fixture_world_objects_mut()
            .allocate_archer_child_packet(request)
            .is_none()
    );
    assert_eq!(session.world_objects().source_rng, child_no_slot_rng);

    session.reset();
    assert!(session.world_objects().authored_class5().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}
