#[test]
fn condition_eight_root_uses_current_stage_and_source_player_slot() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let baseline = session.campaign_state_hash();
    // Source row zero remains the single-player owner even when its header is
    // inactive and its color identifies another row.
    for player in session.players.iter_mut() {
        player.active_player_index = -1;
        player.banishment_state_0x006 = Some(9);
    }
    session.players[0].record[40] = 1;
    session.players[1].record[40] = 0;
    session.players[1].active_player_index = 0;
    session.runtime.player_count = 2;
    session.runtime.stage_index = 2;
    session.runtime.stages[0].kind = 8;
    session.runtime.stages[1].kind = 8;
    session.runtime.objectives[0] = RuntimeObjective {
        is_level_end: 0,
        text_selector: 0,
        done: 0,
        stage_selectors: [1, 1, 0, 0, 0, 0, 0, 0],
    };
    let other_row = session.runtime.objectives[1];
    let target = session.players[1].entity_index;
    session.arena.entities[usize::from(target)].life = -1;
    for state in [None, Some(1)] {
        session.players[1].banishment_state_0x006 = state;
        session
            .advance_objectives(&[false; 29], &[])
            .expect("current objective targets resolve");
        assert_eq!(
            &session.runtime.objectives[0].stage_selectors[..2],
            &[1, 1],
            "missing/nonzero counted player state remains incomplete despite actor death"
        );
    }
    session.players[1].banishment_state_0x006 = Some(0);
    session
        .advance_objectives(&[false; 29], &[])
        .expect("current objective targets resolve");
    assert_eq!(
        &session.runtime.objectives[0].stage_selectors[..2],
        &[2, 1],
        "only the current stage completes; own and undeclared player flags are excluded"
    );
    assert_eq!(session.runtime.objectives[0].text_selector, 1);
    assert_eq!(session.runtime.objectives[0].is_level_end, 0);
    session
        .advance_objectives(&[false; 29], &[])
        .expect("current objective targets resolve");
    assert_eq!(&session.runtime.objectives[0].stage_selectors[..2], &[2, 2]);
    assert_eq!(session.runtime.objectives[0].is_level_end, 1);
    assert_eq!(session.runtime.objectives[1], other_row, "color row is untouched");
    assert_ne!(session.campaign_state_hash(), baseline);
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline);
}

#[test]
fn objective_reach_reads_linked_local_actor_and_writes_source_row_zero() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let local_entity = session.players[1].entity_index;
    assert_ne!(local_entity, session.state.entity_index);
    session.runtime.local_player_slot = 1;
    session.players[0].active_player_index = 0;
    session.players[0].record[40] = 0;
    session.players[1].record[40] = 1;
    let target = Position { x: 12_000, y: 14_000, z: 500 };
    session.arena.entities[usize::from(local_entity)].set_position(target);
    session.state.position = Position { x: 20_000, y: 22_000, z: 500 };
    session.runtime.stage_index = 1;
    session.runtime.stages[0].kind = 5;
    session.runtime.stages[0].axis_x = target.x as i16;
    session.runtime.stages[0].axis_y = target.y as i16;
    session.runtime.objectives[0] = RuntimeObjective {
        is_level_end: 0, text_selector: 0, done: 0,
        stage_selectors: [1, 0, 0, 0, 0, 0, 0, 0],
    };
    let untouched = session.runtime.objectives[1];
    // A null linked actor must not turn an origin objective into a success.
    session.players[1].entity_index = 0;
    session.runtime.stages[0].axis_x = 0;
    session.runtime.stages[0].axis_y = 0;
    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.objectives[0].stage_selectors[0], 1);
    session.players[1].entity_index = local_entity;
    session.runtime.stages[0].axis_x = target.x as i16;
    session.runtime.stages[0].axis_y = target.y as i16;
    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.objectives[0].stage_selectors[0], 2);
    assert_eq!(session.runtime.objectives[0].is_level_end, 1);
    assert_eq!(session.runtime.objectives[1], untouched);
}

#[test]
fn objective_mana_uses_linked_local_castle_not_row_owner_or_color() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let owner = session.players[0].entity_index;
    let local = session.players[1].entity_index;
    assert_ne!(owner, local);
    session.runtime.local_player_slot = 1;
    session.players[0].active_player_index = 0;
    session.players[0].record[40] = 0;
    session.players[1].record[40] = 1;
    session.runtime.stage_index = 1;
    session.runtime.stages[0].kind = 0;
    session.runtime.stages[0].relation = RuntimeRelation::Scalar(0);
    session.runtime.objectives[0] = RuntimeObjective {
        is_level_end: 0, text_selector: 0, done: 0,
        stage_selectors: [1, 0, 0, 0, 0, 0, 0, 0],
    };
    assert!(session.world_objects().owner_mana_global() > 0);
    session.fixture_world_objects_mut().build_castle_at(
        Position::default(), Position::default(), owner, false, true,
    ).expect("row-owner Castle");
    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.objectives[0].stage_selectors[0], 1,
        "a Castle for the row owner cannot satisfy the local actor's goal");
    session.fixture_world_objects_mut().build_castle_at(
        Position::default(), Position::default(), local, false, true,
    ).expect("linked local Castle");
    session.players[0].active_player_index = -1;
    session.players[0].record[40] = 1;
    session.players[1].record[40] = 0;
    session.advance_objectives(&[false; 29], &[]).unwrap();
    assert_eq!(session.runtime.objectives[0].stage_selectors[0], 2);
    assert_eq!(session.runtime.objectives[0].is_level_end, 1);
}

#[test]
fn source_model32_consumes_row_zero_even_with_inactive_permuted_header() {
    let mut session = level_two_campaign_session_with_owner_cache();
    session.set_selected_objective_stage_state(2).unwrap();
    session.players[0].active_player_index = -1;
    session.players[0].record[40] = 1;
    session.players[1].record[40] = 0;
    session.runtime.objectives[1].stage_selectors[LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX] = 1;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::AuthoredGroupActivated { group: 8, authored_indices, .. }
        if authored_indices.as_ref() == [153, 154])));
    assert!(session.objective_done());
    assert_eq!(session.runtime.objectives[0].done, 0,
        "the same outer turn consumes the one-tick pause");
    assert_eq!(session.runtime.objectives[1].done, 0);
}

#[test]
fn imported_mana_sphere_retains_particle_and_axes_until_current_owner_callback() {
    let mut session = level_two_campaign_session();
    let player = session
        .players()
        .iter()
        .find(|player| player.entity_index != 0)
        .unwrap()
        .clone();
    let position = session.session.state.live.core.state.position;
    let created = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 0, position)
        .expect("ordinary sphere constructor reserves the source address");
    let slot = created.source_entity_index;
    // Exercise the import boundary with source fields deliberately differing
    // from what current mana would derive. This is a field-preservation
    // regression, not an ordinary-play capture.
    let mut raw = session.entities()[0].clone();
    raw.index = slot;
    raw.active = true;
    raw.class = 10;
    raw.model = 39;
    raw.position = position;
    raw.life = 300;
    raw.max_life = 300;
    raw.mana = 8_000;
    raw.control_flags = 4;
    raw.particle_parameter_index = Some(53);
    raw.record[94..96].copy_from_slice(&53_u16.to_le_bytes());
    for (offset, value) in [(86, 13_i16), (88, 31), (90, 45), (92, 57)] {
        raw.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    let mut imported =
        static_mana_spheres_from_entities(&[raw.clone()], &BTreeMap::from([(slot, 0)]))
            .remove(0);
    assert_eq!(
        (
            imported.particle_index,
            imported.collision_yaw,
            imported.collision_pitch,
            imported.collision_roll,
            imported.collision_fov
        ),
        (53, 13, 31, 45, 57)
    );
    raw.particle_parameter_index = None;
    raw.record[94..96].copy_from_slice(&u16::MAX.to_le_bytes());
    assert_eq!(
        static_mana_spheres_from_entities(&[raw], &BTreeMap::from([(slot, 0)]))[0]
            .particle_index,
        u16::MAX,
        "an absent decoded index does not discard its raw source bits"
    );
    imported.incoming_owner_entity_index = player.entity_index;
    *session
        .fixture_world_objects_mut()
        .spheres_mut()
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == slot)
        .unwrap() = imported;
    let presentation = session.campaign_entity_presentations(0).unwrap();
    assert_eq!(
        presentation
            .iter()
            .find(|row| row.entity_index == slot)
            .unwrap()
            .render_parameter_index,
        53
    );
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .unwrap();
    let color = [0_u16, 1, 4, 3, 2, 5, 7, 6][usize::from(player.player_color_index())];
    assert_eq!(sphere.player_entity_index, player.entity_index);
    // The source thresholds put 8000 between 4096 and 9192: ordinal5.
    assert_eq!(sphere.particle_index, 105 + 8 * color + 5);
    assert_eq!(
        (
            sphere.collision_yaw,
            sphere.collision_pitch,
            sphere.collision_roll,
            sphere.collision_fov
        ),
        (84, 84, 84, 84)
    );
    assert_eq!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .find(|row| row.entity_index == slot)
            .unwrap()
            .render_parameter_index,
        sphere.particle_index
    );
}

#[test]
fn scheduled_mana_sphere_uses_model23_raw_lift_and_rejects_a_reused_holder_slot() {
    let mut session = crate::campaign::CampaignSession::open(
        crate::campaign::test_fixtures::ordinary_package(18),
        crate::campaign::spec::CampaignSelection::ordinary(18).unwrap(),
    ).expect("actual Mission18 supplies an authored model23").simulation().clone();
    session.step_level2_source_pass(0);
    let holder_position = Position {
        x: 20_000,
        y: 20_000,
        z: 8_192,
    };
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(
            0,
            0,
            Position {
                z: holder_position.z - 8,
                ..holder_position
            },
        )
        .expect("ordinary source constructor allocates the scheduled sphere");
    let sphere_slot = sphere.source_entity_index;
    let holder_slot = session
        .entities()
        .iter()
        .find(|entity| entity.active && entity.class == 5 && entity.model == 23 && entity.index == 29)
        .map(|entity| entity.index)
        .expect("authored root29 is a genuine model23 holder");
    {
        let raw = &mut session.session.state.live.arena.entities[usize::from(holder_slot)];
        raw.set_position(holder_position);
        raw.set_source_action(185);
        raw.set_actual_speed(14);
        raw.set_source_byte_46(1);
        raw.record[76] = 0;
        raw.record[77] = 0;
        raw.set_source_dword_10(80);
        raw.record[48..50].copy_from_slice(&48_i16.to_le_bytes());
    }
    {
        let live = &mut session.session.state.live;
        crate::world::effects::sync_position(
            &mut live.arena, &mut live.terrain, holder_slot, holder_position, true, false,
        ).expect("controlled authored holder position stays map-linked");
    }
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .expect("scheduled sphere remains live");
        sphere.position = Position {
            z: holder_position.z - 8,
            ..holder_position
        };
        sphere.vertical_velocity = 0;
        sphere.assigned_defender_slot = holder_slot;
        sphere.control_flags |= 0x40;
    }
    let before = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap()
        .phase;
    session.step_level2_source_pass(1);
    let lifted = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .expect("scheduled sphere remains live after attraction");
    assert_eq!(lifted.position.z, holder_position.z + 40);
    assert_ne!(
        lifted.phase, before,
        "the scheduled source tail advances phase"
    );
    assert_ne!(lifted.control_flags & 0x40, 0);

    // Hide and reclaim the real holder through the next source pass, then
    // allocate a genuine model39 into that same address. Reserve any lower
    // free slots first so the normal allocator can reach root29.
    {
        session.session.state.live.arena.entities[usize::from(holder_slot)].disable_drawing();
    }
    session.step_level2_source_pass(2);
    {
        let live = &mut session.session.state.live;
        let replacement_slot = loop {
            let slot = live.arena.allocate_source_slot_with_terrain(&mut live.terrain)
                .expect("source allocator reaches the reclaimed holder");
            if slot == holder_slot { break slot; }
        };
        let replacement_position = Position {
            x: holder_position.x.wrapping_add(20_000),
            y: holder_position.y.wrapping_add(20_000),
            z: holder_position.z,
        };
        live.arena.objects.initialize_authored_model39(replacement_slot, 0, replacement_position)
            .expect("ordinary sphere constructor reuses the holder slot");
    }
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .expect("sphere remains live for stale-holder visit");
        sphere.position = Position {
            z: holder_position.z - 8,
            ..holder_position
        };
        sphere.vertical_velocity = 0;
        sphere.control_flags |= 0x40;
    }
    let stale_position = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap()
        .position;
    let stale_phase = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap()
        .phase;
    session.step_level2_source_pass(3);
    let rejected = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .expect("sphere remains live after stale-holder rejection");
    assert_eq!(rejected.position, stale_position);
    assert_eq!(rejected.control_flags & 0x40, 0);
    assert_ne!(
        rejected.phase, stale_phase,
        "stale branch still takes its source tail"
    );
}

#[test]
fn model23_source_claim_lifts_scheduled_sphere_then_absorbs_and_reclaims_it() {
    let mut session = crate::campaign::CampaignSession::open(
        crate::campaign::test_fixtures::ordinary_package(18),
        crate::campaign::spec::CampaignSelection::ordinary(18).unwrap(),
    )
    .expect("actual Mission18 package retains ordinary model23 root29")
    .simulation()
    .clone();
    session.step_level2_source_pass(0);
    let holder_xy = Position {
        x: 20_000,
        y: 20_000,
        z: 0,
    };
    let actor_slot = session
        .entities()
        .iter()
        .find(|row| row.active && row.class == 5 && row.model == 23 && row.index == 29)
        .expect("Mission18 source root29 has genuine initial creature identity")
        .index;
    let ground = session.canonical_terrain().ground_height(holder_xy);
    let holder_position = Position { z: ground.wrapping_add(640), ..holder_xy };
    let sphere_position = Position { z: ground, ..holder_xy };
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 0, sphere_position)
        .expect("real class10/model39 source constructor allocates the sphere");
    let sphere_slot = sphere.source_entity_index;
    assert!(
        actor_slot < sphere_slot,
        "producer visits before its sphere"
    );
    {
        let live = &mut session.session.state.live;
        let raw_sphere = &mut live.arena.entities[usize::from(sphere_slot)];
        raw_sphere.active = true;
        raw_sphere.index = sphere_slot;
        raw_sphere.source_id = sphere_slot;
        raw_sphere.class = 10;
        raw_sphere.model = 39;
        raw_sphere.position = sphere_position;
        raw_sphere.set_source_action(41);
        raw_sphere.set_life(sphere.life);
        raw_sphere.set_max_life(sphere.max_life);
        raw_sphere.set_mana(sphere.mana);
        raw_sphere.record[67] = 10;
        raw_sphere.record[68] = 39;
        raw_sphere.record[154..156].copy_from_slice(&0_u16.to_le_bytes());

        let sphere_row = live.arena.objects.spheres_mut().iter_mut()
            .find(|row| row.source_entity_index == sphere_slot).unwrap();
        // Controlled initial placement, after which ordinary physics runs.
        sphere_row.vertical_velocity = 0;
        let mut actor = live.arena.entities[usize::from(actor_slot)].clone();
        actor.set_position(holder_position);
        actor.set_source_action(184);
        actor.set_source_byte_46(0);
        actor.set_source_dword_10(0);
        actor.record[76] = 0;
        actor.record[77] = 0;
        actor.record[154..156].copy_from_slice(&0_u16.to_le_bytes());
        let actor_position = actor.position;
        live.arena.entities[usize::from(actor_slot)] = actor;
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            sphere_slot,
            sphere_position,
            true,
            false,
        )
        .expect("sphere source position is linked");
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            actor_slot,
            actor_position,
            true,
            false,
        )
        .expect("model23 source position is linked");
    }

    let mana_before = session.entities()[usize::from(actor_slot)].mana;
    let mut absorbed = false;
    let mut saw_selection = false;
    let mut saw_approach = false;
    let mut saw_claim = false;
    let mut saw_lift = false;
    let mut next_pass = 2_u8;
    for pass in 1..=128_u8 {
        let before = session
            .world_objects()
            .spheres()
            .iter()
            .find(|row| row.source_entity_index == sphere_slot)
            .copied();
        if before.is_none_or(|row| !row.active || row.pending_delete) {
            absorbed = before.is_some_and(|row| row.pending_delete);
            break;
        }
        let before = before.expect("live sphere exists before its scheduled callback");
        session.step_level2_source_pass(pass);
        let actor = &session.entities()[usize::from(actor_slot)];
        let target = u16::from_le_bytes([actor.record[154], actor.record[155]]);
        saw_selection |= target == sphere_slot;
        saw_approach |= actor.action == 185 && target == sphere_slot;
        let after = session
            .world_objects()
            .spheres()
            .iter()
            .find(|row| row.source_entity_index == sphere_slot)
            .copied();
        assert!(
            after.is_some_and(|row| row.phase != before.phase),
            "the dynamic source cursor runs the sphere's phase tail"
        );
        if after.is_none_or(|row| !row.active || row.pending_delete) {
            absorbed = true;
            next_pass = pass.wrapping_add(1);
            break;
        }
        let after = after.unwrap();
        if after.assigned_defender_slot == actor_slot && after.control_flags & 0x40 != 0 {
            saw_claim = true;
            if crate::native_world::wrapping_target_distance(before.position, actor.position) < 16
                && before.position.z < actor.position.z
            {
                let lift = actor.source_word_2c();
                let lifted_z = before.position.z.wrapping_add(lift);
                let ground = session.canonical_terrain().ground_height(after.position);
                assert_eq!(after.position.z, lifted_z.max(ground),
                    "the scheduled sphere uses the current Scavenger word0x2C");
                saw_lift |= lift > 0 && after.position.z > before.position.z;
            }
        }
        next_pass = pass.wrapping_add(1);
    }

    assert!(saw_selection && saw_approach && saw_claim && saw_lift,
        "ordinary idle selection, approach, claim and scheduled lift all occurred");
    assert!(
        absorbed,
        "model23 eventually consumes its lifted mana sphere"
    );
    assert!(
        session.entities()[usize::from(actor_slot)].mana == mana_before + sphere.mana,
        "absorption transfers exactly the real sphere mana into the Scavenger"
    );
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|row| row.source_entity_index == sphere_slot)
            .is_some_and(|row| {
                row.pending_delete
                    && row.control_flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT != 0
            }),
        "the consumed source row is hidden until the following source boundary"
    );

    session.step_level2_source_pass(next_pass);
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .all(|row| row.source_entity_index != sphere_slot || !row.active),
        "the following source pass reclaims the hidden sphere slot"
    );
}

#[test]
fn ordinary_player_death_advances_its_dropped_speed_holder() {
    use crate::{
        campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign},
        game_definition::default_catalog,
        game_session::{GameCommand, GameSession, LongitudinalControl, SessionGuard},
    };
    let root = level_two_campaign_fixture_path();
    let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
    let mut game = GameSession::open(
        &Mc2CampaignAdapter,
        std::sync::Arc::new(definition),
        37,
        Mc2CampaignInputs::new(root),
    )
    .unwrap();
    let slot = game
        .backend()
        .compatibility_campaign()
        .simulation()
        .shared_spells()
        .local_player()
        .enabled_spell_holders[3];
    assert_eq!(
        slot, 118,
        "the ordinary package constructs its own Speed holder"
    );
    let mut first_drop_life = None;
    let mut last_drop_life = None;
    // Exact ordinary control prefix that exposed the installed-player failure:
    // keep accelerating; the real enemy contact kills the player, whose
    // grounded death releases Speed as a new ordinary pickup at this slot.
    for tick in 0..260 {
        let id = game.identity();
        game.step(
            SessionGuard {
                session_id: id.session_id,
                generation: id.generation,
                expected_tick: id.tick,
            },
            GameCommand {
                longitudinal: LongitudinalControl::Accelerate,
                ..GameCommand::default()
            },
        )
        .unwrap_or_else(|error| panic!("ordinary turn {tick}: {error:?}"));
        let session = game.backend().compatibility_campaign().simulation();
        let holder = session.shared_spells().pickup(slot).unwrap();
        if holder.action == 10 {
            assert!(
                session.shared_spells().player_entity().life < 0,
                "the actual player death produced this drop"
            );
            first_drop_life.get_or_insert(holder.life);
            last_drop_life = Some(holder.life);
            let numeric = &session.arena.entities[usize::from(slot)];
            assert_eq!(
                (numeric.action, numeric.life, numeric.phase),
                (holder.action, holder.life, holder.phase)
            );
        }
    }
    assert!(
        first_drop_life.is_some(),
        "the ordinary route must reach the death/drop producer"
    );
    assert!(
        last_drop_life.unwrap() < first_drop_life.unwrap(),
        "the dropped slot keeps receiving its own pickup lifecycle"
    );
}

#[test]
fn acquired_invisible_real_bee_death_drops_holder_and_rejects_stale_activation() {
    let mut session = level_two_campaign_session();
    let player = session.state.entity_index;
    session
        .set_selected_objective_stage_state(2)
        .unwrap();
    fire_level_two_model32_group(&mut session, 21);
    let reward = authored_status_reward_prerequisite(&mut session, INVISIBLE_FAMILY);
    session
        .set_entity_position(player, reward.position)
        .unwrap();
    for _ in 0..4 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.shared_spells().local_player().enabled_spell_holders[11] != 0 {
            break;
        }
    }
    let holder_slot = session.shared_spells().local_player().enabled_spell_holders[11];
    assert_eq!(
        holder_slot, reward.source_entity_index,
        "ordinary authored Invisible acquisition"
    );
    let holder_handle = session.source_arena().handle(holder_slot).unwrap();
    let player_handle = session.source_arena().handle(player).unwrap();

    // The imported player has 100 source protection visits. Let those expire
    // normally before the finite spell and before the real contact.
    let mut safe = reward.position;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = session
        .canonical_terrain()
        .ground_height(safe)
        .wrapping_add(1024);
    session.set_entity_position(player, safe).unwrap();
    for _ in 0..104 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    assert!(session.player_life > 0);

    let castle = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            player,
            false,
            true,
        )
        .expect("real Castle constructor for the source spell gate");
    {
        let mut economy = session.fixture_world_objects_mut();
        let root = economy.castle_at_mut(castle).unwrap();
        root.level = 1;
        root.action = 5;
        root.build_state = 0; // source upgrade; state 3 rebuilds the current tier
        assert!(economy.step_castle_action(castle));
        assert_eq!(
            (
                economy.castle_at(castle).unwrap().level,
                economy.castle_at(castle).unwrap().mana_capacity
            ),
            (2, 18_000)
        );
        // The loaded Invisible spell requires 20,000 live Castle mana;
        // stage two's 18,000 capacity cannot satisfy that gate. Advance the
        // actual Castle constructor once more before staging a bounded bank.
        let root = economy.castle_at_mut(castle).unwrap();
        root.action = 5;
        root.build_state = 0;
        assert!(economy.step_castle_action(castle));
        assert_eq!(
            (economy.castle_at(castle).unwrap().level, economy.castle_at(castle).unwrap().mana_capacity),
            (3, 38_800),
            "the real Castle stage can hold the Invisible requirement"
        );
        assert!(economy.set_castle_mana_prerequisite_for_test(castle, 22_000));
    }
    session
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(22_000);
    session.arena.entities[usize::from(player)].set_mana(22_000);
    if let Some(fire) = session.context.spell_fire.as_mut() {
        fire.caster.mana = 22_000;
    }

    // The real Bee chooses the actual player through its awareness/cadence;
    // neither the actor action nor its target is written by this test.
    let mut engagement = Vec::new();
    for _ in 0..256 {
        let bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
            .copied()
            .expect("real group-21 Bee");
        if bee.action == 18 && bee.target_entity_index == Some(player) {
            break;
        }
        engagement.push((bee.action, bee.target_entity_index, bee.source_byte_3e));
        let mut approach = bee.position;
        crate::move_entity(&mut approach, bee.yaw, 0, 2048);
        session
            .set_entity_position(player, approach)
            .unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .copied()
        .expect("real Bee remains available");
    assert!(
        bee.action == 18 && bee.target_entity_index == Some(player),
        "ordinary Bee target selection: {engagement:?}, Bee={bee:?}"
    );
    let bee_handle = session
        .source_arena()
        .handle(bee.source_entity_index)
        .unwrap();

    // Declare a positive pre-injured entry below the actual 200-point Bee
    // contact. This stages health only; the source Bee owns the lethal hit,
    // damage mailbox, attacker, dying action and grounded holder release.
    {
        let live = &mut session.session.state.live;
        live.player_life = 1;
        live.arena.entities[usize::from(player)].set_life(1);
        live.shared_spells.set_player_entity_life(1);
    }
    assert_eq!(session.entities()[usize::from(player)].life, 1);
    let local = session
        .players()
        .iter()
        .find(|row| row.entity_index == player)
        .unwrap();
    let fire_flag = if local.left_spell_slot == INVISIBLE_FAMILY {
        0x10
    } else if local.right_spell_slot == INVISIBLE_FAMILY {
        0x20
    } else {
        panic!("acquisition must assign the actual Invisible hand")
    };
    session.step_outer_turn(
        PlayerCommand {
            flags: fire_flag,
            ..PlayerCommand::default()
        },
        0,
    );
    for _ in 0..2 {
        let holder = session.shared_spells().pickup(holder_slot).unwrap();
        if holder.active_value > 0 && holder.control_flags & INVISIBLE_STATUS_BIT != 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let active = session.shared_spells().pickup(holder_slot).unwrap();
    assert!(active.active_value > 0 && active.control_flags & INVISIBLE_STATUS_BIT != 0);
    assert!(
        session.entities()[usize::from(player)].life > 0,
        "the public cast precedes the lethal contact"
    );

    let events_before = session.world_objects().events().len();
    for _ in 0..128 {
        if session.player_life < 0 {
            break;
        }
        let current = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|row| row.source_entity_index == bee.source_entity_index)
            .copied()
            .expect("same real Bee before contact");
        let mut contact = current.position;
        crate::move_entity(&mut contact, current.yaw, 0, current.actual_speed);
        session.set_entity_position(player, contact).unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        session.player_life < 0,
        "normal Bee contact must kill the pre-injured player"
    );
    assert!(session.world_objects().events()[events_before..].iter().any(|event| matches!(event,
        EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage: 200, lethal: true }
            if *target_entity_index == player && *attacker_entity_index == bee.entity_id
    )), "the actual Bee damage/attacker receipt must own the lethal hit");
    assert_eq!(
        session.source_arena().handle(bee.source_entity_index),
        Some(bee_handle)
    );
    for _ in 0..256 {
        if session
            .shared_spells()
            .pickup(holder_slot)
            .is_some_and(|holder| holder.action == 34)
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let dropped = session.shared_spells().pickup(holder_slot).unwrap().clone();
    assert_eq!(
        (dropped.class, dropped.model, dropped.action),
        (15, INVISIBLE_FAMILY, 34),
        "ordinary grounded death releases the actual holder"
    );
    assert_eq!(
        session.shared_spells().local_player().enabled_spell_holders[11],
        1
    );
    assert_eq!(
        session.source_arena().handle(holder_slot),
        Some(holder_handle)
    );
    assert_eq!(session.source_arena().handle(player), Some(player_handle));

    // These are exactly the getter and activation methods consumed by the
    // C ABI. A rejected activation must not turn a dropped physical pickup
    // back into a held action or rewrite unrelated holder/player fields.
    let exposed = session.shared_spells().invisible_state();
    let mut activation_attempt = session.clone();
    let raw_holder_before = activation_attempt.entities()[usize::from(holder_slot)].clone();
    let raw_player_before = activation_attempt.entities()[usize::from(player)].clone();
    assert!(
        !activation_attempt
            .fixture_shared_spells_mut()
            .activate_invisible(256, false)
    );
    assert_eq!(
        activation_attempt
            .shared_spells()
            .pickup(holder_slot)
            .unwrap(),
        &dropped,
        "rejected C ABI activation must preserve the dropped holder projection"
    );
    assert_eq!(
        activation_attempt.entities()[usize::from(holder_slot)],
        raw_holder_before
    );
    assert_eq!(
        activation_attempt.entities()[usize::from(player)],
        raw_player_before
    );
    assert!(
        exposed.is_none(),
        "C ABI state must not publish a released holder as a live Invisible status: {exposed:?}"
    );

    // Source PlayerEvents opcode 15 revives the same dead player at its real
    // Castle and invokes the normal starting-holder constructors. The dropped
    // source remains a world pickup; it is not rebound as held inventory.
    session.step_outer_turn(
        PlayerCommand {
            opcode: 15,
            ..PlayerCommand::default()
        },
        0,
    );
    assert!(
        session
            .dispatch_events()
            .iter()
            .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
        "public Castle revival must not roll back: {:?}",
        session.dispatch_events()
    );
    assert!(
        session.player_life > 0,
        "the ordinary Castle command revives the player"
    );
    assert_eq!(session.source_arena().handle(player), Some(player_handle));
    let revived_slot = session.shared_spells().local_player().enabled_spell_holders[11];
    assert!(
        revived_slot > 1 && revived_slot != holder_slot,
        "revival allocates a current held spell beside the old drop"
    );
    let revived_handle = session.source_arena().handle(revived_slot).unwrap();
    let revived = session.shared_spells().pickup(revived_slot).unwrap();
    assert_eq!(
        (revived.class, revived.model, revived.action),
        (15, INVISIBLE_FAMILY, 33)
    );
    assert_eq!(revived.source_spell_parent_entity_index(), player);
    assert_eq!(revived.active_value, 0);
    let rebound = session
        .shared_spells()
        .invisible_state()
        .expect("revival binds a cold current Invisible lifecycle");
    assert_eq!(
        (
            rebound.holder_entity_index,
            rebound.parent_entity_index,
            rebound.active_value
        ),
        (revived_slot, player, 0)
    );
    assert_eq!(
        session.source_arena().handle(holder_slot),
        Some(holder_handle)
    );
    assert_eq!(
        session.shared_spells().pickup(holder_slot).unwrap().action,
        34
    );
    assert_eq!(
        session.source_arena().handle(revived_slot),
        Some(revived_handle)
    );
    let hud = session
        .day_hud()
        .expect("revived inventory remains presentable");
    assert!(
        hud.left.holder_entity_index == revived_slot
            || hud.right.holder_entity_index == revived_slot,
        "the real hand HUD binds the revived holder"
    );

    // The ordinary authored Shield reward supplies a different-family source
    // and an actually eligible model-0 player for the reuse consumer. This
    // stages the real reward group, not a held spell or an inventory outcome.
    assert_eq!(
        session.shared_spells().local_player().enabled_spell_holders[6],
        0
    );
    let shield_source = authored_status_reward_prerequisite(&mut session, SHIELD_FAMILY);
    let shield_handle = session
        .source_arena()
        .handle(shield_source.source_entity_index)
        .unwrap();
    assert_eq!(
        session
            .shared_spells()
            .pickup(shield_source.source_entity_index)
            .unwrap()
            .action,
        19
    );

    // Keep the real player away from the separate authored Shield pickup
    // while the old Invisible drop uses its ordinary remaining lifetime.
    let mut waiting = shield_source.position;
    waiting.x = waiting.x.wrapping_add(0x6000);
    waiting.z = session
        .canonical_terrain()
        .ground_height(waiting)
        .wrapping_add(1024);
    session.set_entity_position(player, waiting).unwrap();

    // The dropped pickup has the actual sub_5E310 lifetime, not the active
    // spell timer. Let sub_68FF0 hide it and the next source pass reclaim it.
    // The player already owns the revived family, so the old pickup cannot
    // be reacquired during this wait.
    assert!(
        dropped.life > 0 && dropped.life <= 289,
        "the source may already have visited the newly dropped holder in this pass"
    );
    let mut saw_hidden = false;
    for _ in 0..=320 {
        let row = &session.entities()[usize::from(holder_slot)];
        if row.drawing_disabled() {
            saw_hidden = true;
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        saw_hidden,
        "the actual dropped holder must naturally expire and hide"
    );
    assert_eq!(
        session.source_arena().handle(holder_slot),
        Some(holder_handle),
        "the hidden source retains its generation through the same-pass tail"
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_ne!(
        session.source_arena().handle(holder_slot),
        Some(holder_handle),
        "the following pass must reclaim the hidden old generation"
    );

    // Use the ordinary persistent-spell constructor and real free stack.
    // Other source rows can be above the old slot, so bounded constructor
    // calls consume those real free slots rather than manipulating the stack.
    assert!(
        session.source_arena().handle(holder_slot).is_none(),
        "this controlled reuse needs the naturally reclaimed slot to remain free"
    );
    assert_eq!(
        session
            .source_arena()
            .handle(shield_source.source_entity_index),
        Some(shield_handle)
    );
    let mut replacement = None;
    for ordinal in 0_u16..128 {
        let mut spawn_position = waiting;
        spawn_position.x = spawn_position
            .x
            .wrapping_add(0x4000)
            .wrapping_add(ordinal.wrapping_mul(0x0800));
        let created = session
            .allocate_spell_replacement(
                SHIELD_FAMILY,
                shield_source.source_entity_index,
                spawn_position,
            )
            .expect("ordinary persistent spell constructor");
        if created.source_entity_index == holder_slot {
            replacement = Some(created);
            break;
        }
    }
    let replacement = replacement.expect("ordinary allocator must reuse the reclaimed slot");
    let replacement_handle = session.source_arena().handle(holder_slot).unwrap();
    assert_ne!(replacement_handle.generation, holder_handle.generation);
    assert_eq!(
        (replacement.family, replacement.action),
        (SHIELD_FAMILY, 20)
    );
    let replacement_row = session.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!(
        (
            replacement_row.class,
            replacement_row.model,
            replacement_row.action
        ),
        (15, SHIELD_FAMILY, 20),
        "the new generation owns its physical pickup projection"
    );
    assert_eq!(replacement_row.active_value, 0);
    assert_eq!(
        replacement_row.control_flags & INVISIBLE_STATUS_BIT,
        0,
        "the replacement cannot inherit the old holder's Invisible flag"
    );

    // The actual model-0 player acquires the reused Shield row on a clone;
    // the original keeps that row as a pickup for the Invisible cast check.
    let mut reused_consumer = session.clone();
    assert_eq!(
        reused_consumer
            .shared_spells()
            .local_player()
            .enabled_spell_holders[6],
        0
    );
    let mut reused_acquired = false;
    for _ in 0..12 {
        let position = reused_consumer
            .shared_spells()
            .pickup(holder_slot)
            .unwrap()
            .position;
        reused_consumer
            .set_entity_position(player, position)
            .unwrap();
        reused_consumer.step_outer_turn(PlayerCommand::default(), 0);
        if reused_consumer.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::SpellAcquisition { source_slot, family: SHIELD_FAMILY, result: Some(outcome), .. }
                if *source_slot == holder_slot && outcome.parent_entity_index == player
        )) {
            reused_acquired = true;
            break;
        }
    }
    assert!(
        reused_acquired,
        "the current-generation Shield replacement must be genuinely acquirable"
    );
    assert_eq!(
        reused_consumer.source_arena().handle(holder_slot),
        Some(replacement_handle)
    );
    assert_eq!(
        reused_consumer.source_arena().handle(player),
        Some(player_handle)
    );
    let acquired_replacement = reused_consumer.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!(
        (
            acquired_replacement.class,
            acquired_replacement.model,
            acquired_replacement.action
        ),
        (15, SHIELD_FAMILY, 18)
    );
    assert_eq!(
        acquired_replacement.source_spell_parent_entity_index(),
        player
    );
    assert_eq!(
        acquired_replacement.control_flags & INVISIBLE_STATUS_BIT,
        0,
        "the new held Shield cannot inherit the old Invisible status"
    );
    assert_eq!(
        reused_consumer
            .shared_spells()
            .local_player()
            .enabled_spell_holders[6],
        holder_slot
    );
    let cold_shield = reused_consumer.shared_spells().shield_state().unwrap();
    assert_eq!(
        (cold_shield.holder_entity_index, cold_shield.active_value),
        (holder_slot, 0)
    );
    reused_consumer
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(5_000);
    reused_consumer.arena.entities[usize::from(player)].set_mana(5_000);
    if let Some(fire) = reused_consumer.context.spell_fire.as_mut() {
        fire.caster.mana = 5_000;
    }
    reused_consumer.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 6,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let live_shield = reused_consumer.shared_spells().shield_state().unwrap();
    assert!(
        live_shield.active_value > 0,
        "the acquired reused holder must cast through public input"
    );
    assert_eq!(live_shield.holder_entity_index, holder_slot);
    assert_eq!(
        reused_consumer.source_arena().handle(holder_slot),
        Some(replacement_handle)
    );

    // Controlled resources supply the normal source gate after the long
    // expiry wait; the ordinary player command and callback own activation.
    let revived_mana = session.shared_spells().pickup(revived_slot).unwrap().max_mana + 1_000;
    session
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(revived_mana);
    session.arena.entities[usize::from(player)].set_mana(revived_mana);
    if let Some(fire) = session.context.spell_fire.as_mut() {
        fire.caster.mana = revived_mana;
    }
    let local = session.shared_spells().local_player();
    let fire_flag = if local.left_spell_slot == INVISIBLE_FAMILY {
        0x10
    } else if local.right_spell_slot == INVISIBLE_FAMILY {
        0x20
    } else {
        panic!("revival must preserve an actual Invisible hand")
    };
    session.step_outer_turn(
        PlayerCommand {
            flags: fire_flag,
            ..PlayerCommand::default()
        },
        0,
    );
    for _ in 0..2 {
        if session
            .shared_spells()
            .pickup(revived_slot)
            .unwrap()
            .active_value
            > 0
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        session
            .shared_spells()
            .pickup(revived_slot)
            .unwrap()
            .active_value
            > 0,
        "the genuine revived holder must remain usable after slot reuse"
    );
    assert_eq!(
        session.source_arena().handle(revived_slot),
        Some(revived_handle)
    );
    assert_eq!(
        session.source_arena().handle(holder_slot),
        Some(replacement_handle)
    );
    let row_after_cast = session.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!(
        (
            row_after_cast.class,
            row_after_cast.model,
            row_after_cast.action,
            row_after_cast.active_value
        ),
        (15, SHIELD_FAMILY, 20, 0),
        "the current cast must not activate the replacement"
    );
    assert_eq!(row_after_cast.control_flags & INVISIBLE_STATUS_BIT, 0);
    for _ in 0..=200 {
        if session
            .shared_spells()
            .pickup(revived_slot)
            .unwrap()
            .active_value
            == 0
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(
        session
            .shared_spells()
            .pickup(revived_slot)
            .unwrap()
            .active_value,
        0,
        "the current holder must reach its normal expiry"
    );
    assert_eq!(
        session.source_arena().handle(revived_slot),
        Some(revived_handle)
    );
    assert_eq!(
        session.source_arena().handle(holder_slot),
        Some(replacement_handle)
    );
    let hud = session
        .day_hud()
        .expect("inventory remains presentable after expiry");
    assert!(
        hud.left.holder_entity_index == revived_slot
            || hud.right.holder_entity_index == revived_slot
    );
}

#[test]
fn carried_speed_holder_runs_its_imported_callback_after_public_cast() {
    use crate::{
        campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign},
        game_definition::{SemanticId, default_catalog},
        game_session::{GameCommand, GameSession, SessionGuard},
        level_definition::SpellKind,
    };
    let root = level_two_campaign_fixture_path();
    let definition = load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap();
    let mut game = GameSession::open(
        &Mc2CampaignAdapter,
        std::sync::Arc::new(definition),
        37,
        Mc2CampaignInputs::new(root),
    )
    .unwrap();
    // Exercise the existing cross-mission carry producer with the unchanged
    // Level 2 package and its real mana/holder defaults.
    game.backend_mut()
        .install_semantic_spell_carry_for_test(vec![SpellKind::Speed], Some(SpellKind::Speed))
        .unwrap();
    let constructed = game.backend().compatibility_campaign().simulation();
    let slot = constructed
        .shared_spells()
        .local_player()
        .enabled_spell_holders[3];
    let row = &constructed.arena.entities[usize::from(slot)];
    assert!(
        row.active,
        "carry publishes its holder before the first callback"
    );
    assert_eq!((row.class, row.model, row.action), (15, 3, 9));
    assert!(constructed.arena.map_chains.is_linked(slot));
    let id = game.identity();
    game.step(
        SessionGuard {
            session_id: id.session_id,
            generation: id.generation,
            expected_tick: id.tick,
        },
        GameCommand {
            select_spell: Some(SemanticId::parse("spell.speed").unwrap()),
            cast_selected: true,
            ..GameCommand::default()
        },
    )
    .unwrap();
    let session = game.backend().compatibility_campaign().simulation();
    let holder_slot = session.shared_spells().local_player().enabled_spell_holders[3];
    if holder_slot < session.session.state.live.core.state.entity_index {
        // A lower numeric holder has already visited before PlayerEvents
        // activates it. Its first active callback belongs to the next pass.
        assert!(
            session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value
                > 0
        );
        let id = game.identity();
        game.step(
            SessionGuard {
                session_id: id.session_id,
                generation: id.generation,
                expected_tick: id.tick,
            },
            GameCommand::default(),
        )
        .unwrap();
    }
    let session = game.backend().compatibility_campaign().simulation();
    let state = session.session.state.live.core.state;
    let holder_slot = session.shared_spells().local_player().enabled_spell_holders[3];
    let holder = session.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!(
        state.target_speed,
        240,
        "imported Speed pulse: slot={holder_slot}, action={}, phase={}, active={}, duration={}, mana_cost={}, parent={}, mana={}, raw_active={}, raw_action={}",
        holder.action,
        holder.phase,
        holder.active_value,
        holder.activation_value,
        holder.max_mana,
        u16::from_le_bytes([holder.record[44], holder.record[45]]),
        session.shared_spells().player_entity().mana,
        session.arena.entities[usize::from(holder_slot)].active,
        session.arena.entities[usize::from(holder_slot)].action
    );
    assert_eq!(state.actual_speed, 240);
    // GetScroll_69DB0 -> sub_68DE0 queues the cost in manaRegen after
    // this player's visit. Its following upkeep applies the debit.
    let player = session.shared_spells().player_entity();
    let before_upkeep = player.mana;
    let cost = holder.max_mana;
    assert_eq!(cost, 1_000, "the source tier-zero Speed cost is nonzero");
    assert_eq!(player.mana_regen, -cost);
    assert_eq!(
        session.arena.entities[usize::from(player.index)].mana_regen,
        -cost
    );
    assert!(holder.active_value > 0);
    assert_eq!(
        session.arena.entities[usize::from(holder_slot)].phase,
        holder.phase
    );
    let id = game.identity();
    game.step(
        SessionGuard {
            session_id: id.session_id,
            generation: id.generation,
            expected_tick: id.tick,
        },
        GameCommand {
            recenter: true,
            ..GameCommand::default()
        },
    )
    .unwrap();
    assert_eq!(
        game.backend()
            .compatibility_campaign()
            .simulation()
            .shared_spells()
            .player_entity()
            .mana,
        before_upkeep - cost,
        "the following real player upkeep consumes the queued Speed cost"
    );
    assert!(
        game.backend()
            .compatibility_campaign()
            .simulation()
            .shared_spells()
            .pickup(holder_slot)
            .unwrap()
            .active_value
            > 0,
        "ordinary recenter preserves the active Speed holder"
    );
    for full_stop in [true, false, false] {
        let id = game.identity();
        game.step(
            SessionGuard {
                session_id: id.session_id,
                generation: id.generation,
                expected_tick: id.tick,
            },
            GameCommand {
                full_stop,
                ..GameCommand::default()
            },
        )
        .unwrap();
        let session = game.backend().compatibility_campaign().simulation();
        let state = session.session.state.live.core.state;
        assert_eq!((state.target_speed, state.actual_speed), (0, 0));
        assert_eq!(
            session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value,
            0
        );
        assert_eq!(
            session.arena.entities[usize::from(holder_slot)].active_value,
            0
        );
    }
}

#[test]
fn level_two_wind_latch_is_consumed_by_the_actual_player_visit() {
    let mut session = level_two_campaign_session();
    let slot = session.session.state.live.core.state.entity_index;
    let player = &mut session.arena.entities[usize::from(slot)];
    player.set_control_flags(player.control_flags | 0x800);
    let evidence = session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        evidence
            .iter()
            .any(|step| step.movement_resolution == "skipped")
    );
    assert_eq!(
        session.arena.entities[usize::from(slot)].control_flags & 0x800,
        0
    );
    assert_eq!(
        session.shared_spells().player_entity.control_flags & 0x800,
        0
    );
    let following = session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!following.is_empty());
    assert!(
        following
            .iter()
            .all(|step| step.movement_resolution != "skipped")
    );
}

#[test]
fn level_two_wind_pulse_reaches_the_constructed_castle_carrier() {
    let mut session = level_two_campaign_session();
    let position = session.session.state.live.core.state.position;
    let player_slot = session.session.state.live.core.state.entity_index;
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(position, player_slot)
        .expect("ordinary Castle constructor");
    let castle_position = session.world_objects().castle().unwrap().position;
    let wind = session
        .fixture_world_objects_mut()
        .allocate_authored_model22(110, castle_position, castle_position)
        .expect("ordinary Wind constructor");
    session
        .fixture_world_objects_mut()
        .fields
        .authored_model22
        .iter_mut()
        .find(|row| row.source_entity_index == wind.source_entity_index)
        .unwrap()
        .phase = 1;
    session.arena.castle.first_mut().unwrap().pending_damage = 7;
    session
        .step_authored_model22_wind_pulse(wind.source_entity_index, None)
        .unwrap();
    let castle = session.world_objects().castle().unwrap();
    assert_eq!(castle.source_entity_index, castle_slot);
    assert_eq!(castle.pending_damage, 7 + i32::from(wind.subspell_index));
    assert_eq!(castle.pending_attacker_entity_index, wind.entity_id);
    assert_eq!(castle.source_word_30, 30);
    assert_eq!(
        session.arena.entities[usize::from(castle_slot)].word_26(),
        wind.source_entity_index
    );
}

#[test]
fn level_two_wind_sub33710_writes_strict_target_mailboxes_on_cadence() {
    assert!(compare_axis_with_shift(
        Position {
            x: 10_000,
            y: 10_000,
            z: 0
        },
        38,
        31,
        Position {
            x: 10_000,
            y: 10_000,
            z: 0
        },
        123,
        123,
    ));
    assert!(!compare_axis_with_shift(
        Position {
            x: 10_000,
            y: 10_000,
            z: 0
        },
        38,
        31,
        Position {
            x: 10_161,
            y: 10_000,
            z: 0
        },
        123,
        123,
    ));
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 wind pulse session");
    let parent = session
        .fixture_world_objects_mut()
        .allocate_authored_model22(
            110,
            Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            },
            Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            },
        )
        .expect("wind parent allocation");
    let parent_slot = parent.source_entity_index;
    session
        .fixture_world_objects_mut()
        .fields
        .authored_model22
        .iter_mut()
        .find(|source| source.source_entity_index == parent_slot)
        .expect("live wind parent")
        .phase = 8;

    // Row 1 is a qualified imported class-10/model-45 target. Rebind the
    // remote player row to model 2 so the same production scan exercises
    // the second `sub_33710` branch without adding a synthetic arena row.
    // HouseFamily owns this row; moving only its projection is overwritten
    // by the earlier House callback before the later wind callback visits it.
    session
        .ordinary
        .house_mut(1)
        .expect("authoritative House")
        .position = parent.position;
    session.arena.entities[1].set_position(parent.position);
    session.arena.entities[112].model = 2;
    session.arena.entities[112].record[68] = 2;
    session.arena.entities[112].set_position(parent.position);

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.ordinary.houses.houses()[0].pending_damage, 1_000);
    assert_eq!(
        session.ordinary.houses.houses()[0].pending_attacker as u16,
        parent.entity_id
    );
    assert_eq!(session.arena.entities[112].source_spell_word_30(), 30);
    assert_eq!(session.arena.entities[112].activation_value, 30);
    assert_eq!(session.arena.entities[112].word_26(), parent_slot);
    assert_eq!(
        session.arena.entities[112].source_wind_spell_payload(),
        1_000
    );
    assert_eq!(
        session.arena.entities[112].source_wind_spell_owner(),
        parent.entity_id
    );

    // The model-45 branch is `sub_11900`: a non-zero owner replaces its
    // payload on the next firing cadence rather than accumulating it.
    let house = session.ordinary.house_mut(1).expect("authoritative House");
    house.pending_damage = 7;
    house.pending_attacker = 55;
    session
        .step_authored_model22_wind_pulse(parent_slot, None)
        .unwrap();
    assert_eq!(session.ordinary.houses.houses()[0].pending_damage, 1_000);
    assert_eq!(
        session.ordinary.houses.houses()[0].pending_attacker as u16,
        parent.entity_id
    );
    let next_parent_position = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == parent_slot)
        .expect("live wind parent")
        .position;
    session
        .ordinary
        .house_mut(1)
        .expect("authoritative House")
        .position = next_parent_position;
    session.arena.entities[1].set_position(next_parent_position);
    session.arena.entities[112].set_position(next_parent_position);
    session
        .fixture_world_objects_mut()
        .fields
        .authored_model22
        .iter_mut()
        .find(|source| source.source_entity_index == parent_slot)
        .expect("live wind parent")
        .phase = 16;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.ordinary.houses.houses()[0].pending_damage, 1_000);
    assert_eq!(
        session.ordinary.houses.houses()[0].pending_attacker as u16,
        parent.entity_id
    );

    // The next House callback consumes the prior pulse. A non-firing wind
    // phase must not refill its authoritative mailbox later in this pass.
    let life_before = session.ordinary.houses.houses()[0].life;
    session
        .fixture_world_objects_mut()
        .fields
        .authored_model22
        .iter_mut()
        .find(|source| source.source_entity_index == parent_slot)
        .expect("live wind parent")
        .phase = 17;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let house = &session.ordinary.houses.houses()[0];
    assert_eq!(house.pending_damage, 0);
    assert_eq!(house.pending_attacker, 0);
    assert_eq!(house.life, life_before - 1_000);
}

#[test]
fn level_two_wind_sub33340_filters_and_moves_model0_target_on_production_turn() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 wind movement session");
    let parent = session
        .fixture_world_objects_mut()
        .allocate_authored_model22(
            110,
            Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            },
            Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            },
        )
        .expect("wind parent allocation");
    let target_index = 112_u16;
    let parent_source_id = parent.entity_id;
    let spell_experience_before = *session.shared_spells().spell_experience();
    let (target_snapshot, target_speed_before) = {
        let target = session
            .arena
            .entities
            .get_mut(usize::from(target_index))
            .expect("imported player target");
        assert_eq!(target.class, 3);
        target.model = 0;
        target.record[68] = 0;
        target.source_id = parent_source_id.wrapping_add(1);
        target.record[30..32].copy_from_slice(&target.source_id.to_le_bytes());
        target.set_position(parent.position);
        target.set_yaw(0);
        // Source yaw words are unsigned wrapping angles. This negative signed
        // equivalent previously panicked in the movement projection instead
        // of following `sub_33340`'s cast semantics.
        target.set_source_word_30(u16::MAX);
        target.set_control_flags(0x1000_0000);
        (target.clone(), target.actual_speed)
    };
    session
        .fixture_world_objects_mut()
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: target_index,
            active: true,
            x: parent.position.x,
            y: parent.position.y,
        })
        .expect("target map chain follows its source position");

    assert!(wind_sub33810_accepts(
        parent_source_id,
        &target_snapshot
    ));
    assert_eq!(target_snapshot.source_word_30(), u16::MAX);
    assert_eq!(
        target_snapshot.source_spell_word_30(),
        u16::MAX,
        "Wind heading must reach the exported source field consumed by spell callbacks"
    );
    let mut rejected = target_snapshot.clone();
    rejected.model = 2;
    rejected.record[68] = 2;
    assert!(!wind_sub33810_accepts(parent_source_id, &rejected));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let target = &session.arena.entities[usize::from(target_index)];
    assert_ne!(target.yaw, 0);
    assert_eq!(target.actual_speed, target_speed_before);
    assert_ne!(target.control_flags & 0x0000_0800, 0);
    assert_eq!(
        target.source_wind_spell_payload(),
        i32::from(parent.subspell_index)
    );
    assert_eq!(target.source_wind_spell_owner(), parent.entity_id);
    assert!(session.world_objects().map_chains().is_linked(target_index));
    // `sub_33340` terminates with `sub_6D8B0(parent_id, 0x15, count)`,
    // but AddWind's parent is class-10/model-22. The source helper only
    // awards a player entity (class 3/model 0), so this production route
    // must remain an observable no-op rather than inventing XP for the
    // wind parent.
    assert_eq!(
        *session.shared_spells().spell_experience(),
        spell_experience_before
    );

    let player_slot = match target_snapshot.special_relation {
        EntitySpecialRelation::PlayerState(slot) => slot,
        relation => panic!("model-0 target must retain player-state relation: {relation:?}"),
    };
    let roll_before = session
        .players
        .iter()
        .find(|player| player.slot == player_slot)
        .expect("target player-state row")
        .roll_0x155();
    let current_parent = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == parent.source_entity_index)
        .copied()
        .expect("wind parent after first callback");
    let second_target_position = Position {
        x: current_parent.position.x.wrapping_add(1_024),
        y: current_parent.position.y,
        z: current_parent.position.z,
    };
    session.arena.entities[usize::from(target_index)].set_control_flags(0);
    session.arena.entities[usize::from(target_index)].set_position(second_target_position);
    session
        .fixture_world_objects_mut()
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: target_index,
            active: true,
            x: second_target_position.x,
            y: second_target_position.y,
        })
        .expect("second target map chain follows its source position");
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session.arena.entities[usize::from(target_index)].actual_speed,
        80
    );
    let roll_after = session
        .players
        .iter()
        .find(|player| player.slot == player_slot)
        .expect("target player-state row after callback")
        .roll_0x155();
    assert_eq!(roll_after, roll_before.saturating_add(28));

    // Non-zero class-3 models use the source's wider v38/v34 bands but
    // do not receive model-0 player roll/speed feedback.
    let current_parent = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == parent.source_entity_index)
        .copied()
        .expect("wind parent after second callback");
    let nonzero_model_position = Position {
        // This case exercises the inner, non-airborne turn/RNG branch.
        // sub_33340 measures from axis_0x9A and compares squared distance
        // with 0x40000, so the target must remain inside 512 source units.
        x: current_parent.axis_position.x.wrapping_add(256),
        y: current_parent.axis_position.y,
        z: current_parent.position.z,
    };
    {
        let target = &mut session.arena.entities[usize::from(target_index)];
        target.model = 1;
        target.record[68] = 1;
        target.set_actual_speed(17);
        target.set_yaw(0);
        target.set_control_flags(0);
        target.set_position(nonzero_model_position);
    }
    session
        .fixture_world_objects_mut()
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: target_index,
            active: true,
            x: nonzero_model_position.x,
            y: nonzero_model_position.y,
        })
        .expect("non-zero model target map chain follows its source position");
    let nonzero_roll_before = session
        .players
        .iter()
        .find(|player| player.slot == player_slot)
        .expect("non-zero model target player-state row")
        .roll_0x155();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let nonzero_model_target = &session.arena.entities[usize::from(target_index)];
    // Source-slot 112 runs Nyphur sub_12910/sub_12A70 before the later
    // wind-parent callback: sub_12A70 changes 17 to 1, and nonzero-model
    // sub_33340 preserves that combined full-turn value.
    assert_eq!(nonzero_model_target.actual_speed, 1);
    assert_eq!(nonzero_model_target.yaw, 204);
    assert_ne!(nonzero_model_target.control_flags & 0x0000_0800, 0);
    assert_eq!(
        session
            .players
            .iter()
            .find(|player| player.slot == player_slot)
            .expect("non-zero model target player-state row after callback")
            .roll_0x155(),
        nonzero_roll_before
    );

    // Exercise class10/39 through its actual constructor and carrier. A raw
    // Nyphur reclassified as model39 retains a player action, so it is not a
    // valid scheduler producer and correctly fails selector admission.
    let class10_parent = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == parent.source_entity_index)
        .copied()
        .expect("wind parent after non-zero model callback");
    let class10_position = Position {
        x: class10_parent.axis_position.x.wrapping_add(1_024),
        y: class10_parent.axis_position.y,
        z: class10_parent.position.z,
    };
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, parent.source_entity_index, class10_position)
        .expect("actual model39 constructor");
    let slot = sphere.source_entity_index;
    {
        let mut economy = session.fixture_world_objects_mut();
        let target = economy
            .spheres_mut()
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == slot)
            .unwrap();
        target.yaw = 0;
        target.control_flags |= 0x1000_0000;
    }
    session
        .step_authored_model22_sub33340_eligible_targets(parent.source_entity_index)
        .expect("wind visits the current sphere carrier");
    let target = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .unwrap();
    assert_eq!(target.yaw, 204);
    assert_ne!(target.control_flags & 0x0000_0800, 0);
    assert_eq!(
        target.ordinary_damage_payload,
        i32::from(parent.subspell_index)
    );
    assert_eq!(target.ordinary_damage_owner, parent.entity_id);
    assert_eq!(target.mana, 512, "contact damage is not mana subtraction");
}

#[test]
fn level_two_day_bee_l2_06_selector2_boundaries_and_handoff_are_source_shaped() {
    let mut session = level_two_campaign_session();
    fire_level_two_model32_group(&mut session, 21);
    let source_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.authored_index() == Some(229))
        .map(|source| source.source_entity_index)
        .expect("ordinary group-21 row 229 Bee");
    let stage_target = Position {
        x: 0x6500,
        y: 0x1000,
        z: 0,
    };
    let configure = |session: &mut Mc2Simulation,
                     position: Position,
                     source_byte_3e: u8,
                     source_byte_39: i16| {
        let mut source = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|source| source.source_entity_index == source_slot)
            .copied()
            .expect("live ordinary Bee");
        assert_eq!(
            (source.action, source.stage_var1, source.stage_var2),
            (23, 6, 2)
        );
        source.position = position;
        source.source_byte_3e = source_byte_3e;
        source.source_byte_39 = source_byte_39;
        source.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
        assert!(session.fixture_world_objects_mut().replace_authored_bee_for_test(source));
        source
    };

    // The signed, individual source casts make exactly +3072 inside the
    // point band, where selector 2 takes `sub_1E1C0` and one RNG draw.
    let inside = configure(
        &mut session,
        Position {
            x: stage_target.x.wrapping_add(3_072),
            ..stage_target
        },
        0,
        0,
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    let after_inside = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("inside-band Bee");
    let inside_helper_rng = next_rng16(inside.entity_rng);
    let inside_tail_first = next_rng16(inside_helper_rng);
    let inside_tail_second = next_rng16(inside_tail_first);
    let inside_tail_direction = 2 * (u32::from(inside_tail_first % 0x9d) / 79);
    let expected_inside_roll = (i32::from(inside.roll)
        + i32::from(inside_helper_rng % 0x71)
        + 142
        + i32::from(inside_tail_second % 0x55)
            * (i32::try_from(inside_tail_direction).expect("Bee roll direction fits") - 1))
        as i16
        & 0x07ff;
    assert_eq!(after_inside.action, 23);
    assert_eq!(after_inside.stage_var2, 2);
    assert_eq!(after_inside.entity_rng, inside_tail_second);
    assert_eq!(after_inside.roll, expected_inside_roll);

    // At +3073 the callback takes `sub_1DDA0`: it steers to the authored
    // point and, at phase zero, consumes exactly its two source LCG draws.
    let outside = configure(
        &mut session,
        Position {
            x: stage_target.x.wrapping_add(3_073),
            ..stage_target
        },
        0,
        0,
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    let after_outside = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("outside-band Bee");
    let first = next_rng16(outside.entity_rng);
    let second = next_rng16(first);
    let direction = 2 * (u32::from(first % 0x9d) / 79);
    let helper_outside_roll = (i32::from(
        i16::try_from(heading_for_positions(outside.position, stage_target))
            .expect("Bee StageVar heading fits i16"),
    ) + (i32::from((second & 0xff) as u8) + 85)
        * (i32::try_from(direction).expect("Bee roll direction fits") - 1))
        as i16
        & 0x07ff;
    let outside_tail_first = next_rng16(second);
    let outside_tail_second = next_rng16(outside_tail_first);
    let outside_tail_direction = 2 * (u32::from(outside_tail_first % 0x9d) / 79);
    let expected_outside_roll = (i32::from(helper_outside_roll)
        + i32::from(outside_tail_second % 0x55)
            * (i32::try_from(outside_tail_direction).expect("Bee roll direction fits") - 1))
        as i16
        & 0x07ff;
    assert_eq!(after_outside.action, 23);
    assert_eq!(after_outside.stage_var2, 2);
    assert_eq!(after_outside.entity_rng, outside_tail_second);
    assert_eq!(after_outside.roll, expected_outside_roll);

    // Use the real local class-3 entity as the only visible target. The
    // first visit misses the 30-tick cadence, the second is hidden, and
    // the third reaches the source selector-10/action-18 handoff.
    let local_entity_index = session.state.entity_index;
    let local_index = usize::from(local_entity_index);
    for entity in &mut session.arena.entities {
        if entity.index != local_entity_index && entity.class == 3 {
            entity.control_flags |= 0x20;
        }
    }
    session.state.position = Position {
        x: stage_target.x.wrapping_add(1_024),
        ..stage_target
    };
    let local_target = session.state.position;
    // The scheduled proximity prepass decrements this byte before the Bee
    // callback; seed two so the scan remains enabled at that callback.
    let off_cadence = configure(&mut session, stage_target, 1, 2);
    let target_heading = i16::try_from(heading_for_positions(off_cadence.position, local_target))
        .expect("class-3 target heading fits");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let source = economy_view
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
            .expect("ordinary Bee for cadence check");
        source.yaw = target_heading;
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let after_off_cadence = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("off-cadence Bee");
    assert_eq!(
        (after_off_cadence.action, after_off_cadence.stage_var2),
        (23, 2)
    );
    assert_eq!(after_off_cadence.target_entity_index, None);

    session.arena.entities[local_index].control_flags |= 0x20;
    session.shared_spells.player_entity.set_control_flags(0x20);
    session.shared_spells.caster.control_flags = 0x20;
    for player in &mut session.shared_spells.player_entities {
        if player.index == local_entity_index {
            player.set_control_flags(0x20);
        }
    }
    let hidden = configure(&mut session, stage_target, 0, 2);
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let source = economy_view
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
            .expect("ordinary Bee for hidden target");
        source.yaw = i16::try_from(heading_for_positions(hidden.position, local_target))
            .expect("hidden target heading fits");
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let after_hidden = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("hidden-target Bee");
    assert_eq!((after_hidden.action, after_hidden.stage_var2), (23, 2));
    assert_eq!(after_hidden.target_entity_index, None);

    session.arena.entities[local_index].control_flags &= !0x20;
    session.shared_spells.player_entity.set_control_flags(0);
    session.shared_spells.caster.control_flags = 0;
    for player in &mut session.shared_spells.player_entities {
        if player.index == local_entity_index {
            player.set_control_flags(0);
        }
    }
    let visible = configure(&mut session, stage_target, 0, 2);
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let source = economy_view
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
            .expect("ordinary Bee for visible target");
        source.yaw = i16::try_from(heading_for_positions(visible.position, local_target))
            .expect("visible target heading fits");
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let handed_off = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("handed-off Bee");
    assert_eq!(handed_off.action, 18);
    assert_eq!(handed_off.stage_var2, 10);
    assert_eq!(handed_off.target_entity_index, Some(local_entity_index));
    assert_eq!(handed_off.dword_0x10, 1);
    assert_eq!(handed_off.entity_rng, next_rng16(visible.entity_rng));

    // The existing action-18 path consumes target loss only after the
    // selector-defined handoff; no action or StageVar was seeded above.
    session.arena.entities[local_index].control_flags |= ENTITY_DRAW_DISABLED_BIT;
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let source = economy_view
            .bee_creatures
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
            .expect("action-18 Bee before target loss");
        source.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let target_lost = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("target-lost Bee");
    assert_eq!(target_lost.action, 17);
    assert_eq!(target_lost.actual_speed, target_lost.minimum_speed);
}

#[test]
fn level_two_day_bee_l2_06_terminal_selector2_defers_action20_until_next_callback() {
    let mut session = level_two_campaign_session();

    // The primary witness is still the ordinary row-228/group-21 route;
    // this test changes no action or StageVar field after construction.
    fire_level_two_model32_group(&mut session, 21);
    let source_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.authored_index() == Some(229))
        .map(|source| source.source_entity_index)
        .expect("ordinary group-21 row-229 Bee");
    let mut configured = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("live ordinary Bee");
    assert_eq!(
        (
            configured.action,
            configured.stage_var1,
            configured.stage_var2
        ),
        (23, 6, 2)
    );
    configured.position = Position {
        x: 0x2080,
        y: 0x1080,
        z: 0,
    };
    configured.yaw = 0;
    configured.roll = 0;
    configured.actual_speed = 512;
    configured.source_byte_3e = 1;
    configured.source_byte_39 = 0;
    configured.control_flags &= !(LEVEL2_BEE_MOVEMENT_SKIP_BIT | LEVEL2_BEE_OBSTRUCTION_BIT);
    assert!(
        session
            .fixture_world_objects_mut()
            .replace_authored_bee_for_test(configured)
    );

    // A vertical 0/255 terrain stripe makes every crossed tile source-
    // steep. This forces `sub_1B8C0`'s four retry headings to exhaust
    // without using a fabricated Bee or a direct terminal action.
    for y in 0..=u8::MAX {
        for x in 0..=u8::MAX {
            session.canonical_terrain_mut().planes.ground_heights[terrain_index(x, y)] =
                if x & 1 == 0 { 0 } else { u8::MAX };
        }
    }
    for heading in bee_retry_headings(configured.yaw) {
        let mut candidate = configured.position;
        let ground = session.canonical_terrain().ground_height(candidate);
        if candidate.z > ground {
            candidate = Position {
                z: candidate.z.wrapping_add(LEVEL2_BEE_GROUND_RELAXATION),
                ..candidate
            };
        }
        if candidate.z <= ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE) {
            candidate = Position {
                z: ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE),
                ..candidate
            };
        }
        crate::move_entity(&mut candidate, heading, 0, configured.actual_speed);
        assert_ne!(
            bee_source_tile(candidate),
            bee_source_tile(configured.position),
            "each forced retry crosses into a source-slope tile"
        );
        assert!(
            bee_slope_measure(session.canonical_terrain(), candidate)
                >= LEVEL2_BEE_TERRAIN_THRESHOLD,
            "each retry candidate is source-blocked"
        );
    }

    // The helper itself may make the Bee terminal, but `sub_1DDA0` picked
    // v2=0 before it called the helper. The first callback therefore
    // remains action 23 and only the normal outer epilogue advances.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let helper_terminal = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("movement-terminal Bee remains live for the next callback");
    assert_eq!((helper_terminal.action, helper_terminal.life), (23, -1));
    assert_eq!(helper_terminal.position, configured.position);
    assert_eq!(helper_terminal.entity_rng, configured.entity_rng);
    assert_eq!(helper_terminal.roll, configured.roll);
    assert_eq!(
        (helper_terminal.source_byte_3e, helper_terminal.phase),
        (
            configured.source_byte_3e.wrapping_add(1),
            configured.phase.wrapping_add(1)
        )
    );

    // On the next visit both source helpers see entry-dead state and take
    // v2=2 before `sub_1B8C0`: action becomes 20 with no movement-helper
    // position/yaw/RNG/roll/control changes, while dispatcher epilogue
    // still advances the source cursor and phase.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let entry_terminal = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("entry-terminal Bee remains for action-20 callback");
    assert_eq!((entry_terminal.action, entry_terminal.life), (20, -1));
    assert_eq!(
        (
            entry_terminal.position,
            entry_terminal.yaw,
            entry_terminal.roll,
            entry_terminal.entity_rng,
            entry_terminal.control_flags,
        ),
        (
            helper_terminal.position,
            helper_terminal.yaw,
            helper_terminal.roll,
            helper_terminal.entity_rng,
            helper_terminal.control_flags,
        )
    );
    assert_eq!(
        (entry_terminal.source_byte_3e, entry_terminal.phase),
        (
            helper_terminal.source_byte_3e.wrapping_add(1),
            helper_terminal.phase.wrapping_add(1)
        )
    );
}

#[test]
fn level_two_bee_action17_terrain_death_enters_uncredited_action20_on_following_callback() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 action-17 terrain-death session");
    let terrain = session.canonical_terrain().clone();
    // `sub_1F660 -> sub_1BF90` has the same entry-dead contract for an
    // ordinary action-17 Bee. With no pending mailbox it first clears the
    // prior applied-attacker word; terrain failure then leaves action 17 for
    // this callback, and the following visit selects uncredited action 20.
    let action17_source = session
        .fixture_world_objects_mut()
        .allocate_authored_bee(210, Position::default(), None, 3_000, &terrain)
        .expect("authored action-17 Bee");
    let action17_slot = action17_source.source_entity_index;
    let mut action17 = action17_source;
    action17.position = Position {
        x: 0x2080,
        y: 0x1080,
        z: 0,
    };
    action17.yaw = 0;
    action17.roll = 0;
    action17.actual_speed = 512;
    action17.action = 17;
    action17.source_byte_3e = 1;
    action17.source_byte_39 = 0;
    action17.control_flags &= !(LEVEL2_BEE_MOVEMENT_SKIP_BIT | LEVEL2_BEE_OBSTRUCTION_BIT);
    action17.pending_damage = 250;
    action17.pending_attacker_entity_index = 0;
    action17.damage_attacker_entity_index = session.state.entity_index;
    action17.kill_credit_entity_index = session.state.entity_index;
    assert!(
        session
            .fixture_world_objects_mut()
            .replace_authored_bee_for_test(action17)
    );

    for y in 0..=u8::MAX {
        for x in 0..=u8::MAX {
            session.canonical_terrain_mut().planes.ground_heights[terrain_index(x, y)] =
                if x & 1 == 0 { 0 } else { u8::MAX };
        }
    }

    session.step_outer_turn(PlayerCommand::default(), 0);
    let action17_helper_terminal = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == action17_slot)
        .copied()
        .expect("movement-terminal action-17 Bee");
    assert_eq!(
        (
            action17_helper_terminal.action,
            action17_helper_terminal.life,
            action17_helper_terminal.pending_attacker_entity_index,
            action17_helper_terminal.damage_attacker_entity_index,
        ),
        (17, -1, 0, 0)
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let action17_entry_terminal = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|source| source.source_entity_index == action17_slot)
        .copied()
        .expect("entry-terminal action-17 Bee");
    assert_eq!(
        (
            action17_entry_terminal.action,
            action17_entry_terminal.life,
            action17_entry_terminal.damage_attacker_entity_index,
            action17_entry_terminal.kill_credit_entity_index,
        ),
        (20, -1, 0, 0)
    );
}

#[test]
fn level_two_bee_action17_moves_before_acquisition_rng() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_bee(210)
        .expect("authored Day Bee row 210");
    let mut configured = source;
    configured.position = Position {
        x: 0x1000,
        y: 0x1010,
        z: 0,
    };
    configured.yaw = 0;
    configured.roll = 0;
    configured.action = 17;
    configured.source_byte_3e = 0;
    configured.source_byte_39 = 0;
    configured.control_flags = 8;
    configured.entity_rng = 0x1234;
    assert!(session.arena.replace_authored_bee_for_test(configured));

    let ground = session
        .canonical_terrain()
        .ground_height(configured.position);
    let mut expected_position = configured.position;
    if expected_position.z > ground {
        expected_position.z = expected_position
            .z
            .wrapping_add(LEVEL2_BEE_GROUND_RELAXATION);
    }
    if expected_position.z <= ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE) {
        expected_position.z = ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE);
    }
    crate::move_entity(
        &mut expected_position,
        configured.yaw,
        0,
        configured.actual_speed,
    );
    let first = next_rng16(configured.entity_rng);
    let second = next_rng16(first);
    let direction = 2 * (u32::from(first % 0x9d) / 79);
    let expected_roll = (i32::from(configured.roll)
        + (i32::from((second & 0xff) as u8) + 85)
            * (i32::try_from(direction).expect("Bee roll direction fits") - 1))
        as i16
        & 0x07ff;

    // The cadence is active, but byte_0x39 suppresses only the target
    // scan. The source must still move first and consume both wander
    // draws after that movement.
    let terrain = session.canonical_terrain().clone();
    assert!(
        session
            .arena
            .acquire_authored_bee_target(configured.source_entity_index, &[], &terrain)
            .is_none()
    );
    let moved = session
        .arena
        .bee_creatures
        .iter()
        .find(|bee| bee.source_entity_index == configured.source_entity_index)
        .copied()
        .expect("action-17 Bee remains live");
    assert_eq!(moved.position, expected_position);
    assert_eq!(moved.entity_rng, second);
    assert_eq!(moved.roll, expected_roll);
    assert_eq!(moved.control_flags, 8);
    assert_eq!(moved.action, 17);
}

#[test]
fn level_two_bee_action17_blocked_heading_retries_source_order() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_bee(210)
        .expect("authored Day Bee row 210");
    let mut configured = source;
    configured.position = Position {
        x: 0x20f0,
        y: 0x1010,
        z: 0,
    };
    configured.yaw = 0;
    configured.roll = 0;
    configured.action = 17;
    configured.source_byte_3e = 1;
    configured.source_byte_39 = 0;
    configured.control_flags = 8;
    assert!(session.arena.replace_authored_bee_for_test(configured));

    let headings = bee_retry_headings(configured.yaw);
    let candidate_tile = |heading: i16| {
        let mut candidate = configured.position;
        crate::move_entity(&mut candidate, heading, 0, configured.actual_speed);
        bee_source_tile(candidate)
    };
    let first_tile = candidate_tile(headings[0]);
    let second_tile = candidate_tile(headings[1]);
    assert_ne!(
        first_tile, second_tile,
        "retry candidates must cross distinct tiles"
    );

    // Give the first candidate a source-slope rejection while leaving the
    // second candidate flat. The shared edge is kept at 255 so the first
    // tile's diagonal remains steep and the second tile remains level.
    let (first_x, first_y) = first_tile;
    let (second_x, second_y) = second_tile;
    for (x, y) in [
        (second_x, second_y),
        (second_x.wrapping_add(1), second_y),
        (second_x.wrapping_add(1), second_y.wrapping_add(1)),
        (second_x, second_y.wrapping_add(1)),
    ] {
        session.canonical_terrain_mut().planes.ground_heights[terrain_index(x, y)] = 255;
    }
    for (x, y, height) in [
        (first_x, first_y, 0),
        (first_x.wrapping_add(1), first_y, 255),
        (first_x.wrapping_add(1), first_y.wrapping_add(1), 255),
        (first_x, first_y.wrapping_add(1), 0),
    ] {
        session.canonical_terrain_mut().planes.ground_heights[terrain_index(x, y)] = height;
    }

    let mut expected_position = configured.position;
    let ground = session.canonical_terrain().ground_height(expected_position);
    if expected_position.z > ground {
        expected_position.z = expected_position
            .z
            .wrapping_add(LEVEL2_BEE_GROUND_RELAXATION);
    }
    if expected_position.z <= ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE) {
        expected_position.z = ground.wrapping_add(LEVEL2_BEE_GROUND_CLEARANCE);
    }
    crate::move_entity(
        &mut expected_position,
        headings[1],
        0,
        configured.actual_speed,
    );
    let expected_yaw =
        headings[1].wrapping_add(bee_turn_delta(headings[1], configured.roll)) & 0x07ff;

    // Non-cadence still exercises the movement prelude but consumes no
    // wander RNG, isolating retry order from acquisition bookkeeping.
    let terrain = session.canonical_terrain().clone();
    assert!(
        session
            .arena
            .acquire_authored_bee_target(configured.source_entity_index, &[], &terrain)
            .is_none()
    );
    let retried = session
        .arena
        .bee_creatures
        .iter()
        .find(|bee| bee.source_entity_index == configured.source_entity_index)
        .copied()
        .expect("retried Bee remains live");
    assert_eq!(retried.position, expected_position);
    assert_eq!(retried.yaw, expected_yaw);
    assert_ne!(retried.control_flags & LEVEL2_BEE_OBSTRUCTION_BIT, 0);
    assert_eq!(retried.entity_rng, configured.entity_rng);
}

#[test]
fn level_two_bee_action18_moves_and_steers_off_cadence_without_damage_or_rng() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_bee(210)
        .expect("authored Day Bee row 210");
    let mut configured = source;
    configured.action = 18;
    configured.source_byte_3e = 4;
    configured.dword_0x10 = 0;
    configured.pitch = 512;
    configured.target_entity_index = Some(session.state.entity_index);
    configured.control_flags &= !LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    configured.position = Position {
        x: 0x1200,
        y: 0x1200,
        z: 0,
    };
    let target = Position {
        x: configured.position.x.wrapping_add(1024),
        y: configured.position.y,
        z: configured.position.z,
    };
    assert!(session.arena.replace_authored_bee_for_test(configured));
    let before = configured;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(before.source_entity_index, Some(target))
    );
    let after = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == before.source_entity_index)
        .copied()
        .expect("off-cadence action-18 Bee remains live");
    assert_eq!(after.action, 18);
    assert_eq!(after.entity_rng, before.entity_rng);
    assert_ne!(after.position, before.position);
    assert_eq!(
        after.roll,
        i16::try_from(heading_for_positions(after.position, target))
            .expect("Bee target heading fits i16")
    );
    assert_eq!(after.dword_0x10, 0);
}

#[test]
fn level_two_authored_bee_constructor_and_action18_target_band() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    let source = session
        .allocate_authored_bee(210)
        .expect("authored Day Bee row 210");
    assert_eq!(
        (
            source.source_class,
            source.model,
            source.action,
            source.minimum_speed,
            source.maximum_speed,
            source.actual_speed,
            source.max_life,
            source.life,
        ),
        (5, 2, 23, 64, 30, 32, 3000, 3000)
    );
    assert_eq!(
        (
            source.subspell_index,
            source.particle_index,
            source.shift_rot_x,
            source.shift_rot_y,
            source.source_byte_3e,
            source.source_byte_39,
            source.vertical_step,
            source.action_window,
        ),
        (200, 3, 128, 128, 0, 34, -32, 30)
    );
    assert_eq!(source.pitch, source.roll);
    assert_eq!(source.yaw, source.roll);
    assert_eq!(source.mana, 1500);
    assert_eq!(
        (source.stage_var1, source.stage_var2, source.stage_target),
        (
            6,
            2,
            Some(Position {
                x: 0x6500,
                y: 0x1000,
                z: 0
            })
        )
    );
    assert!((-1..=2046).contains(&source.roll));
    assert_eq!(
        source.dword_0x10,
        i32::from(source.source_entity_index % 100)
    );
    let second = session
        .allocate_authored_bee(211)
        .expect("second authored Day Bee row");
    assert_eq!(second.source_byte_3e, 1);
    assert_eq!(second.source_byte_39, 33);

    let target = session.state.position;
    let player_slot = session.state.entity_index;
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == second.source_entity_index)
            .expect("second Bee remains live");
        bee.action = 16;
        bee.position.x = target.x;
        bee.position.y = target.y;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(second.source_entity_index, Some(target))
    );
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == second.source_entity_index)
            .expect("action-16 Bee remains live")
            .action,
        16,
        "off-cadence action 16 does not acquire the nearby player"
    );
    let third = session
        .allocate_authored_bee(212)
        .expect("third authored Day Bee row");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let first = economy_view.bee_creatures.iter_mut()
            .find(|bee| bee.source_entity_index == source.source_entity_index)
            .expect("first Bee supplies the linked attack peer");
        first.action = 18;
        first.target_entity_index = Some(player_slot);
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == third.source_entity_index)
            .expect("third Bee remains live");
        bee.action = 19;
        bee.linked_peer_entity_index = source.source_entity_index;
        bee.target_entity_index = Some(player_slot);
        bee.position.x = target.x;
        bee.position.y = target.y;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(third.source_entity_index, Some(target))
    );
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == third.source_entity_index)
            .expect("action-19 Bee remains live")
            .action,
        19
    );
    for _ in 0..27 {
        assert!(
            session
                .fixture_world_objects_mut()
                .step_authored_bee_slot(third.source_entity_index, Some(target))
        );
    }
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == third.source_entity_index)
            .expect("windowed action-19 Bee remains live")
            .action,
        19
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(third.source_entity_index, Some(target))
    );
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == third.source_entity_index)
            .expect("windowed action-19 Bee remains live")
            .action,
        18
    );
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == source.source_entity_index)
            .expect("first Bee remains live");
        bee.action = 17;
        bee.source_byte_3e = 0;
        bee.target_entity_index = Some(player_slot);
        bee.yaw = 0;
        bee.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
        bee.position.x = target.x;
        bee.position.y = target.y;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(source.source_entity_index, Some(target))
    );
    let transitioned = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == source.source_entity_index)
        .copied()
        .expect("transitioned Bee remains live");
    assert_eq!(transitioned.action, 18);
    assert_eq!(transitioned.dword_0x10, 1);
    assert!(matches!(transitioned.last_sound_id, 12 | 13));
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == source.source_entity_index)
            .expect("Bee remains live");
        bee.action = 18;
        bee.position = Position {
            x: target.x,
            y: target.y,
            z: target.z.wrapping_add(40),
        };
        bee.dword_0x10 = 1;
        bee.source_byte_3e = 0;
        bee.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    }
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(source.source_entity_index, Some(target))
    );
    let stepped = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == source.source_entity_index)
        .copied()
        .expect("stepped Bee remains live");
    assert_eq!(stepped.action, 18);
    assert_eq!(stepped.actual_speed, -30);
    assert_eq!(stepped.dword_0x10, 90);
    assert_eq!(stepped.position.z, target.z.wrapping_add(8));
    assert!(matches!(stepped.last_sound_id, 12 | 13));
    assert_ne!(session.campaign_state_hash(), baseline_hash);
    session.reset();
    assert!(session.world_objects().bee_creatures().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_bee_actions20_to23_preserve_death_and_no_call_semantics() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();

    let dying = session
        .allocate_authored_bee(229)
        .expect("objective-linked group-21 Bee");
    session
        .fixture_world_objects_mut()
        .bee_creatures
        .iter_mut()
        .find(|bee| bee.source_entity_index == dying.source_entity_index)
        .expect("dying Bee remains in source arena")
        .action = 20;
    // The action-21 kill tail admits the next byte-0x3E phase-zero callback.
    // Seed the direct callback test immediately before that boundary so the
    // two calls cover pre-kill followed by the admitted death callback.
    session
        .fixture_world_objects_mut()
        .bee_creatures
        .iter_mut()
        .find(|bee| bee.source_entity_index == dying.source_entity_index)
        .expect("dying Bee remains in source arena")
        .source_byte_3e = 7;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(dying.source_entity_index, None)
    );
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == dying.source_entity_index)
            .expect("pre-kill Bee remains until kill callback")
            .action,
        21
    );

    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(dying.source_entity_index, None)
    );
    let dead = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == dying.source_entity_index)
        .copied()
        .expect("kill callback leaves a reclaimable source row");
    assert!(
        dead.active,
        "drawing disable retains the row until following-pass reclaim"
    );
    assert!(!dead.drawing_enabled);
    assert_eq!(dead.life, dying.life, "KillEntity does not rewrite life");
    assert!(session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::ManaSphereSpawned {
            source_entity_index,
            mana: 1500,
            ..
        } if *source_entity_index == dying.source_entity_index
    )));
    assert!(session.world_objects().events().iter().any(|event| matches!(
        event,
        EconomyEvent::DeathBurstSpawned {
            parent_entity_index,
            id_entity_index,
            ..
        } if *parent_entity_index == dying.source_entity_index
            && *id_entity_index == dying.entity_id
    )));
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    session
        .fixture_world_objects_mut()
        .reclaim_deferred_bee_creatures_at_source_boundary();
    assert!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .all(|bee| bee.source_entity_index != dying.source_entity_index)
    );

    let no_call = session
        .allocate_authored_bee(230)
        .expect("second objective-linked Bee");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == no_call.source_entity_index)
            .expect("no-call Bee remains in source arena");
        bee.action = 22;
    }
    let before_no_call = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == no_call.source_entity_index)
        .copied()
        .expect("no-call Bee state");
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(no_call.source_entity_index, None)
    );
    let after_no_call = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == no_call.source_entity_index)
        .copied()
        .expect("no-call Bee remains live");
    assert_eq!(after_no_call.action, before_no_call.action);
    assert_eq!(after_no_call.source_byte_3e, before_no_call.source_byte_3e);
    assert_eq!(after_no_call.phase, before_no_call.phase);
    assert_eq!(after_no_call.entity_rng, before_no_call.entity_rng);
    assert_eq!(after_no_call.roll, before_no_call.roll);

    let scripted = session
        .allocate_authored_bee(231)
        .expect("third objective-linked Bee");
    let (expected_rng, expected_roll) = {
        let mut economy_view = session.fixture_world_objects_mut();
        let peers = economy_view.bee_creatures.clone();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == scripted.source_entity_index)
            .expect("scripted Bee remains in source arena");
        bee.action = 23;
        bee.stage_var2 = 1;
        bee.source_byte_3e = 0;
        // Isolate source1DDA0's point-follow and1F8A0's wrapper from terrain
        // motion using the real one-shot source movement-skip flag.
        bee.control_flags = (bee.control_flags & !0x40000) | 0x800;
        let point = bee
            .stage_target
            .expect("authored row231 retains its real point route");
        let first = next_rng16(bee.entity_rng);
        let second = next_rng16(first);
        let base_direction = 2 * (i32::from(first % 157) / 79) - 1;
        let mut roll = (heading_for_positions(bee.position, point)
            + (i32::from(second & 255) + 85) * base_direction)
            & 2047;
        // The source peer loop follows the base jitter but consumes no RNG.
        if let Some(peer) = peers.iter().find(|peer| {
            peer.active
                && peer.life >= 0
                && peer.entity_id != bee.entity_id
                && (i32::from(bee.position.x as i16) - i32::from(peer.position.x as i16)).abs()
                    < i32::from(bee.shift_rot_x)
                && (i32::from(bee.position.y as i16) - i32::from(peer.position.y as i16)).abs()
                    < i32::from(bee.shift_rot_x)
        }) {
            roll = heading_for_positions(peer.position, bee.position);
        }
        let third = next_rng16(second);
        let fourth = next_rng16(third);
        let tail_direction = 2 * (i32::from(third % 157) / 79) - 1;
        let tail_delta = i32::from(fourth % 85) * tail_direction;
        (fourth, ((roll + tail_delta) as i16) & 2047)
    };
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_bee_slot(scripted.source_entity_index, None)
    );
    let stepped_scripted = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == scripted.source_entity_index)
        .copied()
        .expect("scripted Bee remains live");
    assert_eq!(stepped_scripted.entity_rng, expected_rng);
    assert_eq!(stepped_scripted.roll, expected_roll);

    session.reset();
    assert!(session.world_objects().bee_creatures().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_bee_action23_invalid_selector_is_production_noop() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();

    // The real group-21 producer materializes action 23. The following
    // mutations select only an invalid StageVar2 selector; dispatch still
    // enters through the live dynamic cursor.
    fire_level_two_model32_group(&mut session, 21);
    let source_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(231))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 row 231 Bee");

    for invalid_stage_var in [0_u8, 11_u8] {
        let before = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == source_slot)
            .copied()
            .expect("live scripted Bee before invalid-selector step");
        let mut economy_view = session.fixture_world_objects_mut();
        let bee = economy_view
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == source_slot)
            .expect("live scripted Bee selector");
        bee.stage_var2 = invalid_stage_var;
        bee.source_byte_3e = 0;

        session.step_outer_turn(PlayerCommand::default(), 0);
        let after = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == source_slot)
            .copied()
            .expect("live scripted Bee after invalid-selector step");
        assert_eq!(after.action, 23);
        assert_eq!(after.stage_var2, invalid_stage_var);
        assert_eq!(after.entity_rng, before.entity_rng);
        assert_eq!(after.roll, before.roll);
        assert_eq!(after.position, before.position);
        assert_eq!(after.dword_0x10, before.dword_0x10);
        assert_eq!(after.last_sound_id, before.last_sound_id);
        assert_eq!(after.actual_speed, before.actual_speed);
        assert_eq!(after.source_byte_3e, 1);
        assert_eq!(after.phase, before.phase.wrapping_add(1));
    }

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_bee_action18_target_loss_uses_source_validity_and_cadence() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    let local_index = usize::from(session.state.entity_index);

    // Dead target: action 18 falls back immediately, without a callback
    // RNG draw, while retaining the source relation for action 17.
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 Bee");
    let mut source = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("production Bee source");
    let initial_rng = source.entity_rng;
    let initial_xy = (source.position.x, source.position.y);
    source.action = 18;
    source.target_entity_index = Some(session.state.entity_index);
    source.source_byte_3e = 1;
    source.control_flags &= !LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    assert!(session.arena.replace_authored_bee_for_test(source));
    session.arena.entities[local_index].life = -1;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let dead_target = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("dead-target Bee remains live");
    assert_eq!(dead_target.action, 17);
    assert_eq!(dead_target.actual_speed, dead_target.minimum_speed);
    assert_eq!(
        dead_target.target_entity_index,
        Some(session.state.entity_index)
    );
    assert_eq!(dead_target.entity_rng, initial_rng);
    assert_ne!((dead_target.position.x, dead_target.position.y), initial_xy);

    // Draw-disabled target is the same source-invalid branch.
    session.reset();
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 Bee after reset");
    let mut source = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("production Bee source after reset");
    let initial_rng = source.entity_rng;
    let target_height_offset = session.arena.entities[local_index].array_yaw();
    // Keep the relative height unambiguous after the lower player slot
    // moves and refreshes its live collision shape in this source pass.
    source.position.z = session.state.position.z
        .wrapping_add(target_height_offset)
        .wrapping_add(1024);
    source.action = 18;
    source.target_entity_index = Some(session.state.entity_index);
    source.source_byte_3e = 1;
    source.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    assert!(session.arena.replace_authored_bee_for_test(source));
    session.arena.entities[local_index].control_flags |= ENTITY_DRAW_DISABLED_BIT;
    session.step_outer_turn(PlayerCommand::default(), 0);
    // The drawing cleanup frees this target before dispatch, but sub_1F6D0
    // reads the retained fixed-slot position and shape before target validity.
    let retained_target = &session.arena.entities[local_index];
    assert!(!retained_target.active);
    assert_ne!(retained_target.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    let desired_z = retained_target.array_yaw().wrapping_add(retained_target.position.z);
    let direction: i16 = if source.position.z == desired_z {
        0
    } else if source.position.z.wrapping_sub(desired_z) <= 0 {
        -1
    } else {
        1
    };
    let expected_z = source.position.z.wrapping_add(direction.wrapping_mul(source.vertical_step));
    let hidden_target = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("hidden-target Bee remains live");
    assert_eq!(hidden_target.action, 17);
    assert_eq!(hidden_target.actual_speed, hidden_target.minimum_speed);
    assert_eq!(
        hidden_target.target_entity_index,
        Some(session.state.entity_index)
    );
    assert_eq!(hidden_target.entity_rng, initial_rng);
    assert_eq!(hidden_target.position.z, expected_z);

    // A live target beyond the 0x1400 3-D range is retained off cadence,
    // then lost on the exact source cadence.
    session.reset();
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 Bee for range case");
    let mut source = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("production Bee range source");
    let far_position = Position {
        x: source.position.x.wrapping_add(1_024),
        y: source.position.y,
        z: source.position.z.wrapping_add(0x1401),
    };
    session.state.position = far_position;
    source.action = 18;
    source.target_entity_index = Some(session.state.entity_index);
    source.source_byte_3e = 29;
    source.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    assert!(session.arena.replace_authored_bee_for_test(source));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let off_cadence = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("off-cadence range Bee remains live");
    assert_eq!(off_cadence.action, 18);
    assert_eq!(
        off_cadence.target_entity_index,
        Some(session.state.entity_index)
    );

    let mut cadence = off_cadence;
    cadence.source_byte_3e = 30;
    assert!(session.arena.replace_authored_bee_for_test(cadence));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let lost_on_cadence = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("cadence-loss Bee remains live");
    assert_eq!(lost_on_cadence.action, 17);
    assert_eq!(lost_on_cadence.actual_speed, lost_on_cadence.minimum_speed);
    assert_eq!(
        lost_on_cadence.target_entity_index,
        Some(session.state.entity_index)
    );

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_bee_action18_contact_is_strictly_below_1024_and_cadence_gated() {
    let mut session = level_two_campaign_session();

    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("production row-229 Bee");
    assert!(row229_slot > session.state.entity_index);
    let local_target = session.state.position;
    let configure = |session: &mut Mc2Simulation, delta: u16, byte_3e: u8| {
        let bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == row229_slot)
            .copied()
            .expect("production row-229 Bee source");
        let mut configured = bee;
        configured.action = 18;
        configured.target_entity_index = Some(session.state.entity_index);
        configured.source_byte_3e = byte_3e;
        configured.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
        configured.position = Position {
            x: local_target.x.wrapping_add(delta),
            y: local_target.y,
            z: local_target.z,
        };
        assert!(session.arena.replace_authored_bee_for_test(configured));
        configured
    };

    let contact = configure(&mut session, 1023, 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.player_pending_damage, LEVEL2_BEE_CONTACT_SUBSPELL);
    assert_eq!(session.player_pending_attacker, contact.entity_id);
    let after_contact = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("contact Bee remains live");
    assert_ne!(after_contact.entity_rng, contact.entity_rng);
    assert_eq!(after_contact.actual_speed, -after_contact.maximum_speed);
    assert_eq!(
        after_contact.dword_0x10,
        3 * i32::from(after_contact.action_window)
    );
    // `sub_11900` overwrites an already-owned contact mailbox rather
    // than accumulating a second owner payload.
    session.queue_player_contact_damage(77, 222);
    assert_eq!(session.player_pending_damage, 77);
    assert_eq!(session.player_pending_attacker, 222);
    let player_record =
        session.arena.entities[usize::from(session.state.entity_index)].record_bytes();
    assert_eq!(
        i32::from_le_bytes(
            player_record[98..102]
                .try_into()
                .expect("player payload bytes")
        ),
        77
    );
    assert_eq!(
        u16::from_le_bytes(
            player_record[102..104]
                .try_into()
                .expect("player owner bytes")
        ),
        222
    );

    session.reset();
    fire_level_two_model32_group(&mut session, 21);
    let edge = configure(&mut session, 1024, 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.player_pending_damage, 0);
    let after_edge = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("edge Bee remains live");
    assert_eq!(after_edge.entity_rng, edge.entity_rng);
    assert_eq!(after_edge.action, 18);

    session.reset();
    fire_level_two_model32_group(&mut session, 21);
    let off_cadence = configure(&mut session, 1023, 1);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.player_pending_damage, 0);
    let after_off_cadence = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("off-cadence Bee remains live");
    assert_eq!(after_off_cadence.entity_rng, off_cadence.entity_rng);
    assert_eq!(after_off_cadence.action, 18);
}

#[test]
fn level_two_group21_bee_acquires_player_and_contacts_before_next_player_visit() {
    let mut session = level_two_campaign_session();
    fire_level_two_model32_group(&mut session, 21);
    let player = session.state.entity_index;
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .copied()
        .expect("the actual group-21 row-229 Bee was constructed");
    let bee_handle = session
        .source_arena()
        .handle(bee.source_entity_index)
        .unwrap();
    assert!(
        bee.source_entity_index > player,
        "the player visits before this Bee"
    );

    // Let the imported spawn protection expire without mutating its counter
    // or the group-born Bee's action, target, health, or source phase.
    let mut safe = session.state.position;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = session
        .canonical_terrain()
        .ground_height(safe)
        .wrapping_add(1024);
    session.set_entity_position(player, safe).unwrap();
    for _ in 0..104 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    assert!(session.player_life > 0);
    let mut acquired = false;
    for _ in 0..256 {
        let current = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|row| row.source_entity_index == bee.source_entity_index && row.active)
            .copied()
            .expect("the same original Bee remains live");
        assert_eq!(
            session.source_arena().handle(current.source_entity_index),
            Some(bee_handle)
        );
        if current.action == 18 && current.target_entity_index == Some(player) {
            acquired = true;
            break;
        }
        let mut approach = current.position;
        crate::move_entity(&mut approach, current.yaw, 0, 2_048);
        session
            .set_entity_position(player, approach)
            .unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        acquired,
        "the scheduled original Bee selects the actual player"
    );

    let mut queued = false;
    for _ in 0..128 {
        let current = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|row| row.source_entity_index == bee.source_entity_index && row.active)
            .copied()
            .expect("the selected original Bee remains live");
        assert_eq!(
            (current.action, current.target_entity_index),
            (18, Some(player))
        );
        let mut contact = current.position;
        crate::move_entity(&mut contact, current.yaw, 0, current.actual_speed);
        session.set_entity_position(player, contact).unwrap();
        let before_life = session.player_life;
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.player_pending_attacker == bee.entity_id
            && session.player_pending_damage == LEVEL2_BEE_CONTACT_SUBSPELL
        {
            assert_eq!(
                session.player_life, before_life,
                "the later Bee queues damage after the player's visit"
            );
            queued = true;
            break;
        }
    }
    assert!(
        queued,
        "the same scheduled Bee queues its actual 200-point contact"
    );
    let life_before = session.player_life;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session.player_life,
        life_before - LEVEL2_BEE_CONTACT_SUBSPELL
    );
    assert_eq!(session.player_pending_attacker, 0);
    assert!(session.world_objects().events().iter().any(|event| matches!(event,
        EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage: 200, lethal: false }
            if *target_entity_index == player && *attacker_entity_index == bee.entity_id
    )), "the following player visit consumes this Bee's exact contact");
}
#[test]
fn level_two_authored_bee_action18_contact_is_consumed_at_next_player_source_visit() {
    let mut session = level_two_campaign_session();
    fire_level_two_model32_group(&mut session, 21);
    // The imported player starts with 100 source protection visits. Let
    // those expire away from the encounter; the next player callback must
    // actually be eligible to consume the Bee's mailbox.
    let player = session.state.entity_index;
    let mut safe = session.state.position;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = session.canonical_terrain().ground_height(safe).wrapping_add(1024);
    session.set_entity_position(player, safe).unwrap();
    for _ in 0..104 {
        if session.session.state.live.player_protection_ticks == 0 { break; }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    assert!(session.player_life > 0);
    // Preserve the exact HUD blink assertions after protection expiry by
    // entering on the source's phase-zero frame.
    if session.day_hud().unwrap().color_phase_1 != 0 {
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.day_hud().unwrap().color_phase_1, 0);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("production row-229 Bee");
    assert!(row229_slot > session.state.entity_index);
    let target = session.state.position;
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("production row-229 Bee source");
    let mut configured = bee;
    configured.action = 18;
    configured.target_entity_index = Some(session.state.entity_index);
    configured.source_byte_3e = 0;
    configured.control_flags |= LEVEL2_BEE_MOVEMENT_SKIP_BIT;
    configured.position = Position {
        x: target.x.wrapping_add(1023),
        y: target.y,
        z: target.z,
    };
    assert!(session.arena.replace_authored_bee_for_test(configured));
    let life_before = session.player_life;

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.player_pending_damage, LEVEL2_BEE_CONTACT_SUBSPELL);
    assert_eq!(session.player_pending_attacker, bee.entity_id);
    assert_eq!(session.player_life, life_before);
    let first_hud = session.day_hud().expect("Day HUD after queued contact");
    assert_eq!(first_hud.color_phase_1, 1);
    assert_eq!(first_hud.player_panel_selector, 41);
    assert_eq!(first_hud.hit_frame_time_pre_draw, 0);

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.player_pending_damage, LEVEL2_BEE_CONTACT_SUBSPELL);
    assert_eq!(session.player_pending_attacker, 0);
    assert_eq!(
        session.player_life,
        life_before - LEVEL2_BEE_CONTACT_SUBSPELL
    );
    let player_record =
        session.arena.entities[usize::from(session.state.entity_index)].record_bytes();
    assert_eq!(
        i32::from_le_bytes(
            player_record[98..102]
                .try_into()
                .expect("player payload bytes")
        ),
        LEVEL2_BEE_CONTACT_SUBSPELL
    );
    assert_eq!(
        u16::from_le_bytes(
            player_record[102..104]
                .try_into()
                .expect("player owner bytes")
        ),
        0
    );
    let damage_events = session
        .dispatch_events()
        .iter()
        .filter_map(|event| match event {
            Mc2DispatchEvent::Economy {
                event:
                    EconomyEvent::DamageApplied {
                        target_entity_index,
                        attacker_entity_index,
                        damage,
                        lethal,
                    },
                ..
            } => Some((
                *target_entity_index,
                *attacker_entity_index,
                *damage,
                *lethal,
            )),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        damage_events.last().copied(),
        Some((
            session.state.entity_index,
            bee.entity_id,
            LEVEL2_BEE_CONTACT_SUBSPELL,
            false
        ))
    );
    let second_hud = session.day_hud().expect("Day HUD after damage consume");
    assert_eq!(second_hud.color_phase_1, 0);
    assert_eq!(second_hud.player_panel_selector, 41);
    assert_eq!(second_hud.hit_frame_time_pre_draw, 4);
    assert_eq!(session.shared_spells().local_player.hit_frame_time, 4);

    session.step_outer_turn(PlayerCommand::default(), 0);
    let third_hud = session.day_hud().expect("Day HUD during hit flash");
    assert_eq!(third_hud.color_phase_1, 1);
    assert_eq!(third_hud.player_panel_selector, 55);
    assert_eq!(third_hud.hit_frame_time_pre_draw, 4);
    assert_eq!(session.shared_spells().local_player.hit_frame_time, 3);
    assert_eq!(
        session.day_hud().expect("idempotent Day HUD read"),
        third_hud
    );
}

#[test]
fn level_two_player_contact_runs_remc2_action2_death_lifecycle_on_following_visit() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 lethal contact session");
    let local_index = usize::from(session.state.entity_index);
    let victim_color = usize::from(session.shared_spells.local_player.player_color_index());
    let attacker_player = session
        .players
        .iter()
        .find(|candidate| {
            candidate.entity_index != session.state.entity_index
                && candidate.type_str_164_auxiliary().is_some()
                && session
                    .arena
                    .entities
                    .get(usize::from(candidate.entity_index))
                    .is_some_and(|entity| {
                        entity.active && entity.class == 3 && matches!(entity.model, 0 | 1)
                    })
        })
        .expect("qualified remote player can receive death score")
        .clone();
    let attacker = attacker_player.entity_index;
    // The source starts the player with 100 protected visits. First prove a
    // lethal contact is suppressed during that period, then let the real
    // source callback expire it before exercising the lethal path.
    let mut protected = session.clone();
    assert_eq!(protected.session.state.live.player_protection_ticks, 100);
    protected.player_life = 100;
    protected.arena.entities[local_index].life = 100;
    protected.arena.entities[local_index].record[12..16]
        .copy_from_slice(&100_i32.to_le_bytes());
    protected.shared_spells.set_player_entity_life(100);
    protected.queue_player_contact_damage(200, attacker);
    protected.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(protected.player_life, 100, "spawn protection consumes the lethal mailbox");
    assert_eq!(protected.arena.entities[local_index].action, 0);
    assert_eq!(protected.session.state.live.player_protection_ticks, 99);

    let spawn = session.state.position;
    let mut safe = spawn;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = session.canonical_terrain().ground_height(safe).wrapping_add(1024);
    for _ in 0..104 {
        if session.session.state.live.player_protection_ticks == 0 { break; }
        session.set_entity_position(session.state.entity_index, safe).unwrap();
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    session.set_entity_position(session.state.entity_index, spawn).unwrap();
    let score_before = attacker_player
        .type_str_164_auxiliary()
        .expect("remote score carrier")
        .word_0x26_38[victim_color];
    session.player_life = 100;
    session.arena.entities[local_index].life = 100;
    session.arena.entities[local_index].record[12..16].copy_from_slice(&100_i32.to_le_bytes());
    session.shared_spells.set_player_entity_life(100);
    let enabled_before = session.shared_spells.local_player.enabled_spell_holders;
    let released_holder_index = enabled_before
        .iter()
        .copied()
        .find(|index| *index > 1 && usize::from(*index) < session.arena.entities.len())
        .expect("qualified player has a releasable spell holder");
    let released_holder_before =
        session.arena.entities[usize::from(released_holder_index)].clone();
    // Deliberately stale the derived shared projection. sub_5E310 owns the
    // source-arena entity and must not copy this older view back over it.
    let shared = &mut session.shared_spells;
    if let Some(stale) = shared
        .pickups
        .iter_mut()
        .chain(shared.dynamic_pickups.iter_mut())
        .chain(shared.holders.iter_mut())
        .find(|holder| holder.index == released_holder_index)
    {
        stale.set_source_action(stale.action.wrapping_add(17));
        stale.set_control_flags(stale.control_flags ^ 0x20);
        stale.set_phase(stale.phase.wrapping_add(17));
    }
    let player_rng_before = session.arena.entities[local_index].entity_rng;
    session.queue_player_contact_damage(200, attacker);
    session.step_outer_turn(PlayerCommand::default(), 0);

    let player = &session.arena.entities[local_index];
    assert_eq!(session.player_life, -100);
    let hit_rng = next_rng16(player_rng_before);
    assert_eq!(player.entity_rng, hit_rng,
        "sub_5EFA0 advances the player RNG once for the hit sound before death");
    assert_eq!(session.arena.entities[usize::from(released_holder_index)].action,
        released_holder_before.action,
        "the pre-drop source holder must not inherit a stale shared action");
    assert_eq!(session.arena.entities[usize::from(released_holder_index)].phase,
        released_holder_before.phase.wrapping_add(1),
        "the ordinary holder epilogue advances the raw source phase");
    let resolved_phase = session.cf10_production_schedule_receipts().iter().find_map(|receipt| {
        if let crate::campaign::schedule::ScheduleReceipt::SlotResolved { slot, selector, .. } = receipt
            && *slot == released_holder_index
        { selector.observed_phase() } else { None }
    });
    assert_eq!(resolved_phase, Some(released_holder_before.phase),
        "the source scheduler observes the raw holder phase before the callback");
    assert_eq!(player.action, 2);
    assert_eq!(player.word_24(), attacker);
    assert_eq!(player.word_26(), attacker);
    assert_eq!(
        u16::from_le_bytes(player.record_bytes()[102..104].try_into().unwrap()),
        attacker
    );
    assert_eq!(
        u16::from_le_bytes(player.record_bytes()[48..50].try_into().unwrap()),
        0
    );
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Economy {
            event: EconomyEvent::DamageApplied {
                attacker_entity_index,
                lethal: true,
                ..
            },
            ..
        } if *attacker_entity_index == attacker
    )));
    let death_sound = session
        .effect_journal()
        .records()
        .iter()
        .position(|record| {
            matches!(
                record.effect,
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::PlayerDeath,
                    entity_index,
                    player_index: -1,
                    sound_id: 16,
                }) if entity_index == session.state.entity_index
            )
        })
        .expect("lethal action-0 publishes the real player-death audio effect");
    let dead_scene = session
        .effect_journal()
        .records()
        .iter()
        .position(|record| {
            matches!(
                record.effect,
                crate::campaign::journal::CampaignEffect::SceneChange { scene: 4 }
            )
        })
        .expect("lethal action-0 publishes remc2 Scene::DEAD");
    assert!(death_sound < dead_scene, "sound 16 precedes Scene::DEAD");

    // The following visit is selected as class-3/action-2. It runs sub_5D530
    // without new input, falls to terrain, constructs the per-tick model-1
    // burst, clears the complete mailbox, and advances only after the
    // model-40 marker allocation succeeds.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let player = &session.arena.entities[local_index];
    assert_eq!(player.action, 3);
    assert_eq!(player.word_26(), attacker);
    assert_eq!(
        u16::from_le_bytes(player.record_bytes()[102..104].try_into().unwrap()),
        0
    );
    assert_eq!(player.source_dword_10(), 1_200);
    assert_eq!(player.phase, session.state.entity_phase);
    assert_eq!(player.record_bytes()[66], session.state.entity_phase);
    assert_ne!(player.control_flags & 0x20, 0);
    assert_eq!(player.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    let mut expected_rng = hit_rng;
    let mut first_release = None;
    for holder_index in enabled_before {
        if holder_index == 0 || usize::from(holder_index) >= session.arena.entities.len() {
            continue;
        }
        expected_rng = next_rng16(expected_rng);
        let x_offset = i16::try_from(i32::from(expected_rng & 0x01ff) - 256).unwrap();
        expected_rng = next_rng16(expected_rng);
        let y_offset = i16::try_from(i32::from(expected_rng & 0x01ff) - 256).unwrap();
        expected_rng = next_rng16(expected_rng);
        let life = i32::from(expected_rng % 90) + 200;
        if holder_index == released_holder_index {
            first_release = Some((x_offset, y_offset, life));
        }
    }
    assert_eq!(player.entity_rng, expected_rng);
    for (family, holder_index) in enabled_before.into_iter().enumerate() {
        assert_eq!(
            session.shared_spells.local_player.enabled_spell_holders[family],
            if holder_index == 0 || usize::from(holder_index) >= session.arena.entities.len() {
                0
            } else {
                1
            }
        );
    }
    let released_holder = &session.arena.entities[usize::from(released_holder_index)];
    let (x_offset, y_offset, expected_life) = first_release.expect("first holder RNG tuple");
    let mut drop_position = Position {
        x: player.position.x.wrapping_add_signed(x_offset),
        y: player.position.y.wrapping_add_signed(y_offset),
        z: player.position.z,
    };
    let pickup_visited = session.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::SpellAcquisition { source_slot, .. }
            if *source_slot == released_holder_index));
    assert_eq!(pickup_visited, released_holder_index > session.state.entity_index,
        "a later source slot visits its freshly dropped pickup in this pass");
    if pickup_visited {
        let ground = session.canonical_terrain().ground_height(drop_position);
        if drop_position.z > ground {
            drop_position.z = drop_position.z.wrapping_sub(128);
        }
        if drop_position.z <= ground {
            drop_position.z = ground;
        }
    }
    assert_eq!(released_holder.position, drop_position);
    assert_eq!(released_holder.life, expected_life - i32::from(pickup_visited));
    assert_eq!(
        released_holder.action,
        released_holder_before.action.wrapping_add(1)
    );
    assert_eq!(
        released_holder.control_flags,
        released_holder_before.control_flags & !1
    );
    assert!(
        session
            .arena
            .map_chains
            .entity_chain(
                released_holder.position.x.to_be_bytes()[0],
                released_holder.position.y.to_be_bytes()[0],
            )
            .contains(&released_holder_index)
    );
    let core_attacker = session
        .players
        .iter()
        .find(|candidate| candidate.entity_index == attacker)
        .expect("scoring player remains present");
    let shared_attacker = session
        .shared_spells
        .players
        .iter()
        .find(|candidate| candidate.entity_index == attacker)
        .expect("shared scoring player remains present");
    assert_eq!(
        core_attacker
            .type_str_164_auxiliary()
            .expect("core score carrier")
            .word_0x26_38[victim_color],
        score_before.wrapping_add(1)
    );
    assert_eq!(
        shared_attacker
            .type_str_164_auxiliary()
            .expect("shared score carrier")
            .word_0x26_38[victim_color],
        score_before.wrapping_add(1)
    );
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Economy {
            event: EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                id_entity_index,
                ..
            },
            ..
        } if *parent_entity_index == session.state.entity_index
            && *id_entity_index == player.source_id
    )));
    let marker = session
        .world_objects()
        .player_death_markers()
        .last()
        .copied()
        .expect("model-40 player death marker");
    assert_eq!(
        (
            marker.trigger_player_entity_index,
            marker.byte_38,
            marker.max_life,
            marker.life,
            marker.particle_parameter_index,
        ),
        (
            session.state.entity_index,
            crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_BYTE_38,
            crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_LIFE,
            crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_LIFE,
            crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_PARTICLE_PARAMETER,
        )
    );
    let notice = session.player_lifecycle_notifications.entries()[usize::from(session.state.player_color_index)];
    assert_eq!((notice.kind, notice.source_owner, notice.state, notice.remaining_frames),
        (Some(creatures::player_lifecycle::notifications::PlayerLifeNoticeKind::Died), session.state.entity_index, 1, 100));
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Economy {
            event: EconomyEvent::DamageApplied { .. },
            ..
        }
    )));

    // The next ordinary visit consumes the successful marker transition as
    // action 3. An inactive-but-addressable killer remains the remc2 camera
    // target; the callback clears linked player feedback and the scheduler
    // advances the source phase exactly once.
    session.arena.entities[usize::from(attacker)].active = false;
    session.state.recoil_speed = 123;
    let local_entity_index = session.state.entity_index;
    for player_state in &mut session.players {
        if player_state.entity_index == local_entity_index {
            player_state.record[32..34].copy_from_slice(&123_i16.to_le_bytes());
            player_state.record[46..48].copy_from_slice(&456_i16.to_le_bytes());
            player_state.record[48..50].copy_from_slice(&789_i16.to_le_bytes());
        }
    }
    session.shared_spells.local_player.record[32..34].copy_from_slice(&123_i16.to_le_bytes());
    session.shared_spells.local_player.record[46..48].copy_from_slice(&456_i16.to_le_bytes());
    session.shared_spells.local_player.record[48..50].copy_from_slice(&789_i16.to_le_bytes());
    let phase_before_action3 = session.state.entity_phase;
    let tick_before_action3 = session.state.tick;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let player = &session.arena.entities[local_index];
    assert_eq!(player.action, 3);
    assert_eq!(
        session.state.entity_phase,
        phase_before_action3.wrapping_add(1)
    );
    assert_eq!(session.state.tick, tick_before_action3.wrapping_add(1));
    assert_eq!(player.phase, session.state.entity_phase);
    assert_eq!(player.record_bytes()[66], session.state.entity_phase);
    assert_eq!(session.state.recoil_speed, 0);
    assert_eq!(player.pitch, 0);
    assert_eq!(player.fov, session.state.entity_fov);
    assert_eq!(
        player.source_roll(),
        i16::try_from(heading_for_positions(
            player.position,
            session.arena.entities[usize::from(attacker)].position,
        ))
        .expect("11-bit camera heading")
    );
    for player_state in session
        .players
        .iter()
        .filter(|state| state.entity_index == session.state.entity_index)
        .chain(std::iter::once(&session.shared_spells.local_player))
    {
        assert_eq!(&player_state.record_bytes()[32..34], &0_i16.to_le_bytes());
        assert_eq!(&player_state.record_bytes()[46..48], &0_i16.to_le_bytes());
        assert_eq!(&player_state.record_bytes()[48..50], &0_i16.to_le_bytes());
    }
}

#[test]
fn level_two_airborne_player_death_visit_uses_action2_body_and_player_burst() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 airborne death session");
    let local_index = usize::from(session.state.entity_index);
    let high_position = Position {
        x: session.state.position.x,
        y: session.state.position.y,
        z: 4_000,
    };
    session.state.position = high_position;
    session
        .set_entity_position(session.state.entity_index, high_position)
        .expect("player position projection");
    session.arena.entities[local_index].set_source_action(2);
    session.arena.entities[local_index].set_source_word_2c(-10);
    session.set_player_menu_state(5);
    session.state.actual_speed = 500;
    session.state.target_speed = 500;
    session.state.yaw = 0;
    let player_source_id = session.arena.entities[local_index].source_id;
    let player = session.arena.entities[local_index].clone();
    session
        .shared_spells
        .sync_player_entity_from_authority(&player);

    session.step_outer_turn(
        PlayerCommand {
            opcode: 0x26,
            argument_1: 127,
            argument_2: -127,
            roll: 96,
            pitch: -96,
            flags: 0x7f,
            argument_6: u16::MAX,
            argument_8: u16::MAX,
        },
        0,
    );

    let player = &session.arena.entities[local_index];
    assert_eq!(player.action, 2, "airborne death remains in action 2");
    assert_eq!(player.source_word_2c(), -12);
    assert_eq!(player.phase, session.state.entity_phase);
    assert_eq!(player.record_bytes()[66], session.state.entity_phase);
    assert_ne!(
        (player.position.x, player.position.y),
        (high_position.x, high_position.y),
        "sub_5D530 moves before the action-2 death tail"
    );
    assert!(
        session
            .world_objects()
            .map_chains
            .entity_chain(
                player.position.x.to_be_bytes()[0],
                player.position.y.to_be_bytes()[0],
            )
            .contains(&session.state.entity_index)
    );
    assert_eq!(player.control_flags & 0x20, 0);
    assert_eq!(session.player_menu_state(), 0);
    assert!(session.world_objects().player_death_markers().is_empty());
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Economy {
            event: EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                id_entity_index,
                ..
            },
            ..
        } if *parent_entity_index == session.state.entity_index
            && *id_entity_index == player_source_id
    )));
    assert!(
        !session
            .effect_journal()
            .records()
            .iter()
            .any(|record| matches!(
                record.effect,
                crate::campaign::journal::CampaignEffect::Flight(
                    FlightEvent::RequestSpellActivation { .. }
                )
            ))
    );
}

#[test]
fn level_two_player_death_dispatch_rejects_wrong_selector_or_stale_identity() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let base = inspection
        .level2_reset_session()
        .expect("Level 2 player selector session");
    let player_entity_index = base.state.entity_index;
    let player_index = usize::from(player_entity_index);

    let mut candidates = [base.clone(), base.clone(), base.clone(), base];
    candidates[0].arena.entities[player_index].class = 4;
    candidates[1].arena.entities[player_index].model = 1;
    candidates[2].arena.entities[player_index].set_source_action(1);
    candidates[3].arena.entities[player_index].index = player_entity_index.wrapping_add(1);
    for candidate in &mut candidates {
        if candidate.arena.entities[player_index].action == 0 {
            candidate.arena.entities[player_index].set_source_action(2);
        }
        let source_id = candidate.arena.entities[player_index].source_id;
        let event_start = candidate.arena.events().len();
        candidate.step_outer_turn(PlayerCommand::default(), 0);
        assert!(!candidate.arena.events()[event_start..].iter().any(|event| matches!(event,
            EconomyEvent::DeathBurstSpawned { parent_entity_index, id_entity_index, .. }
                if *parent_entity_index == player_entity_index && *id_entity_index == source_id)));
    }
}

#[test]
fn level_two_player_dying_burst_adds_only_remc2_control_byte_bit_80() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 player-burst constructor session");
    let player_entity_index = session.state.entity_index;
    let source_id = session.arena.entities[usize::from(player_entity_index)].source_id;
    let position = session.state.position;
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    let source_slot = crate::native_world::creatures::player_lifecycle::spawn_dying_burst(
        &mut live.arena, &mut live.terrain, &particles, player_entity_index, position,
    ).unwrap().expect("player death burst slot");
    let burst = &live.arena.entities[usize::from(source_slot)];
    assert_eq!(burst.control_flags, SOURCE_REPLACEABLE_FLAG | 4 | 0x80);
    assert_eq!(burst.source_id, source_id);
    assert_eq!(burst.position, position);
}

#[test]
fn level_two_player_contact_rebuild_reuses_burst_then_skips_next_replaceable() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 replacement cursor session");
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    let economy = &mut live.arena;
    let terrain = &mut live.terrain;
    economy.slots.free_slots.clear();
    economy.replacement_cursor_exclusions.clear();
    economy.castle_children.clear();
    economy.spheres.clear();
    economy.death_bursts.clear();
    economy.authored_model1.clear();
    economy.model59_smoke_children.clear();
    economy.authored_model5_water_splashes.clear();
    economy.authored_model13.clear();
    economy.authored_model6.clear();
    economy.model13_spawned_children.clear();
    economy.model17_spawned_children.clear();
    economy.model76_tail_spawns.clear();
    let position = Position {
        x: 10_000,
        y: 11_000,
        z: 200,
    };
    for source_entity_index in [900_u16, 901, 902, 903] {
        economy.death_bursts.push(DeathBurstRow {
            source_entity_index,
            entity_rng: source_entity_index.wrapping_add(7),
            parent_entity_index: 111,
            id_entity_index: 111,
            position,
            max_life: 0,
            life_ticks: 1,
            subspell_index: 0,
            control_flags: SOURCE_REPLACEABLE_FLAG,
            source_byte_3e: source_entity_index as u8,
            active: true,
        });
    }

    economy.slots.free_slots = vec![951, 950];
    let free_before = economy.slots.free_slots.clone();
    economy.decrement_replacement_cursor_after_player_contact();
    assert_eq!(
        economy.slots.free_slots, free_before,
        "the replacement cursor is independent of the ordinary free stack"
    );
    assert_eq!(economy.allocate_slot(), Some(950));
    assert_eq!(economy.allocate_slot(), Some(951));
    assert_eq!(
        economy.allocate_slot(),
        Some(901),
        "only replacement candidate 900 was excluded"
    );

    economy.slots.free_slots.clear();
    economy.replacement_cursor_exclusions.clear();
    economy.death_bursts.clear();
    for source_entity_index in [900_u16, 901, 902, 903] {
        economy.death_bursts.push(DeathBurstRow {
            source_entity_index,
            entity_rng: source_entity_index.wrapping_add(7),
            parent_entity_index: 111,
            id_entity_index: 111,
            position,
            max_life: 0,
            life_ticks: 1,
            subspell_index: 0,
            control_flags: SOURCE_REPLACEABLE_FLAG,
            source_byte_3e: source_entity_index as u8,
            active: true,
        });
    }

    // This configured cursor control isolates the same four candidates as
    // before, now that the full source allocator also sees raw rows.
    for row in economy.entities.iter_mut() {
        row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
    }
    economy.rebuild_free_arena(&[]);
    economy.objects.slots.free_slots.clear();
    let burst_slot = crate::native_world::creatures::player_lifecycle::spawn_dying_burst(
        economy, terrain, &particles, 111, position,
    ).unwrap().expect("burst replaces the lowest candidate");
    assert_eq!(burst_slot, 900);
    economy.rebuild_free_arena(&[]);
    economy.objects.slots.free_slots.clear();
    let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
        economy, terrain, 111, position,
    ).unwrap().expect("marker reuses the rebuilt lowest replaceable");
    assert_eq!(marker.source_entity_index, 900);
    economy.decrement_replacement_cursor_after_player_contact();
    assert_eq!(
        economy.allocate_source_slot(),
        Some(902),
        "tail decrement excludes candidate 901, so the next allocation gets 902"
    );

    // sub_49F90 scans current class-zero rows, not only rows that were free
    // at reset. A row reclaimed during this session must survive a later
    // free-arena rebuild even when it is absent from the reset pool input.
    economy.slots.free_slots.clear();
    economy.replacement_cursor_exclusions.clear();
    economy.death_bursts.clear();
    let runtime_reclaimed_slot = 940_u16;
    economy.death_bursts.push(DeathBurstRow {
        source_entity_index: runtime_reclaimed_slot,
        entity_rng: 88,
        parent_entity_index: 111,
        id_entity_index: 111,
        position,
        max_life: 0,
        life_ticks: 1,
        subspell_index: 0,
        control_flags: SOURCE_REPLACEABLE_FLAG,
        source_byte_3e: runtime_reclaimed_slot as u8,
        active: true,
    });
    assert!(economy.step_death_burst_slot(runtime_reclaimed_slot));
    economy.reclaim_death_burst_rows_at_source_boundary();
    assert!(economy.slots.free_slots.contains(&runtime_reclaimed_slot));
    economy.rebuild_free_arena(&[]);
    assert_eq!(economy.allocate_slot(), Some(runtime_reclaimed_slot));
}

#[test]
fn level_two_player_death_burst_slot_reclaims_only_at_following_boundary() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 burst reclaim session");
    let slot = session
        .arena
        .slots.free_slots
        .first()
        .copied()
        .expect("qualified reset has an ordinary free slot");
    session
        .arena
        .slots.free_slots
        .retain(|candidate| *candidate != slot);
    session.arena.death_bursts.push(DeathBurstRow {
        source_entity_index: slot,
        entity_rng: 77,
        parent_entity_index: 111,
        id_entity_index: 111,
        position: Position::default(),
        max_life: 0,
        life_ticks: 1,
        subspell_index: 0,
        control_flags: SOURCE_REPLACEABLE_FLAG,
        source_byte_3e: slot as u8,
        active: true,
    });

    for expected_life in [0, -1] {
        session.step_outer_turn(PlayerCommand::default(), 0);
        let burst = session
            .arena
            .death_bursts
            .iter()
            .find(|burst| burst.source_entity_index == slot)
            .expect("the scheduled burst remains allocated");
        assert!(burst.active);
        assert_eq!(burst.life_ticks, expected_life);
        assert!(!session.arena.slots.free_slots.contains(&slot));
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .arena
            .death_bursts
            .iter()
            .any(|burst| burst.source_entity_index == slot
                && burst.active
                && burst.control_flags & 0x400 != 0)
    );
    assert!(
        !session.arena.slots.free_slots.contains(&slot),
        "ordinary pass tail keeps the disabled row reserved"
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !session
            .arena
            .death_bursts
            .iter()
            .any(|burst| burst.source_entity_index == slot)
    );
    assert!(
        session.arena.slots.free_slots.contains(&slot),
        "following ordinary pass prologue releases the row"
    );
}

#[test]
fn level_two_player_death_reset_replays_hash_events_and_audio_exactly() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 death replay session");
    let baseline_hash = session.campaign_state_hash();
    let baseline_economy_hash = session.world_objects().reset_hash();
    let local_index = usize::from(session.state.entity_index);
    let attacker = 222_u16;

    session.player_life = 100;
    session.arena.entities[local_index].life = 100;
    session.arena.entities[local_index].record[12..16].copy_from_slice(&100_i32.to_le_bytes());
    session.shared_spells.set_player_entity_life(100);
    session.queue_player_contact_damage(200, attacker);
    session.step_outer_turn(PlayerCommand::default(), 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let first = (
        session.campaign_state_hash(),
        session.world_objects().reset_hash(),
        session.effect_journal().receipt(),
        session.dispatch_events().to_vec(),
        session.world_objects().player_death_markers().to_vec(),
        session.player_lifecycle_notifications.clone(),
    );

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(session.world_objects().reset_hash(), baseline_economy_hash);
    assert!(session.dispatch_events().is_empty());
    assert!(session.world_objects().player_death_markers().is_empty());
    assert_eq!(session.player_lifecycle_notifications, Default::default());

    session.player_life = 100;
    session.arena.entities[local_index].life = 100;
    session.arena.entities[local_index].record[12..16].copy_from_slice(&100_i32.to_le_bytes());
    session.shared_spells.set_player_entity_life(100);
    session.queue_player_contact_damage(200, attacker);
    session.step_outer_turn(PlayerCommand::default(), 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let replay = (
        session.campaign_state_hash(),
        session.world_objects().reset_hash(),
        session.effect_journal().receipt(),
        session.dispatch_events().to_vec(),
        session.world_objects().player_death_markers().to_vec(),
        session.player_lifecycle_notifications.clone(),
    );
    assert_eq!(replay, first);
}

#[test]
fn level_two_authored_bee_action17_overwrites_stale_target_on_production_reacquisition() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 Bee");
    let local_index = usize::from(session.state.entity_index);
    let candidate_index = session
        .arena
        .entities
        .iter()
        .position(|entity| entity.index != 0 && !entity.active
            && session.arena.live_arena_kind(entity.index).is_none()
            && session.arena.slots.free_slots.contains(&entity.index))
        .expect("an unoccupied source slot for the controlled class-3 candidate");
    let candidate_entity_index = session.arena.entities[candidate_index].index;
    session.arena.slots.free_slots.retain(|slot| *slot != candidate_entity_index);
    let local_entity_index = session.state.entity_index;
    for entity in &mut session.arena.entities {
        if entity.class == 3
            && entity.index != local_entity_index
            && entity.index != candidate_entity_index
        {
            entity.active = false;
            entity.next_relation = None;
            entity.record[4..8].fill(0);
        }
    }
    let source = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("production Bee source");
    let far_position = Position {
        x: source.position.x.wrapping_add(1_024),
        y: source.position.y,
        z: source.position.z.wrapping_add(0x1401),
    };
    session.state.position = far_position;
    let local_entity = &mut session.arena.entities[local_index];
    local_entity.active = true;
    local_entity.class = 3;
    local_entity.model = 0;
    local_entity.life = 100;
    local_entity.control_flags = 0;
    local_entity.next_relation = Some(candidate_entity_index);
    local_entity.record[4..8]
        .copy_from_slice(&(u32::from(candidate_entity_index) + 1).to_le_bytes());
    let candidate_position = Position {
        x: source.position.x.wrapping_add(512),
        y: source.position.y,
        z: source.position.z,
    };
    let candidate = &mut session.arena.entities[candidate_index];
    candidate.active = true;
    candidate.class = 3;
    candidate.model = 0;
    candidate.life = 100;
    candidate.control_flags = 0;
    candidate.position = candidate_position;
    candidate.next_relation = None;
    candidate.record[4..8].fill(0);

    let mut action18 = source;
    action18.action = 18;
    action18.target_entity_index = Some(session.state.entity_index);
    action18.source_byte_3e = 30;
    assert!(session.arena.replace_authored_bee_for_test(action18));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let lost = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("range-lost Bee remains live");
    assert_eq!(lost.action, 17);
    assert_eq!(lost.target_entity_index, Some(session.state.entity_index));

    // Hide the stale local relation from the next scan while preserving
    // it in word_0x96; source action 17 must scan and overwrite it.
    session.arena.entities[local_index].control_flags = ENTITY_DRAW_DISABLED_BIT;
    let mut reacquire = lost;
    reacquire.source_byte_3e = 30;
    // sub_68C70 consumes one proximity tick before the action visit.
    reacquire.source_byte_39 = 2;
    reacquire.yaw = i16::try_from(heading_for_positions(
        reacquire.position,
        candidate_position,
    ))
    .expect("Bee candidate heading fits");
    let first = next_rng16(reacquire.entity_rng);
    let second = next_rng16(first);
    let third = next_rng16(second);
    assert!(session.arena.replace_authored_bee_for_test(reacquire));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let reacquired = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("reacquired Bee remains live");
    assert_eq!(reacquired.action, 18);
    assert_eq!(reacquired.target_entity_index, Some(candidate_entity_index));
    assert_eq!(reacquired.source_byte_39, 1);
    assert_eq!(reacquired.entity_rng, third);
    assert_eq!(reacquired.last_sound_id, (third & 1) + 12);
    assert_eq!(reacquired.dword_0x10, 1);

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_bee_action17_naturally_acquires_source_order_target() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 row 229 Bee");

    let local_index = usize::from(session.state.entity_index);
    let candidate_indices = session
        .arena
        .entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| entity.index != 0 && !entity.active
            && session.arena.live_arena_kind(entity.index).is_none()
            && session.arena.slots.free_slots.contains(&entity.index))
        .map(|(index, _)| index)
        .take(5)
        .collect::<Vec<_>>();
    assert_eq!(candidate_indices.len(), 5);
    let candidate_slots = candidate_indices.iter()
        .map(|index| session.arena.entities[*index].index).collect::<BTreeSet<_>>();
    // The source prepass rebuilds the class-3 list in pool order. Deliberately
    // supply a conflicting old linked-list order to check that it is ignored.
    let linked_order = [
        candidate_indices[0],
        candidate_indices[2],
        candidate_indices[1],
        candidate_indices[3],
        candidate_indices[4],
    ];
    let source_position = Position {
        x: 30_000,
        y: 30_000,
        z: 0,
    };
    let target_positions = [
        Position {
            x: 30_000,
            y: 29_500,
            z: 0,
        },
        Position {
            x: 30_000,
            y: 29_000,
            z: 0,
        },
        Position {
            x: 30_000,
            y: 29_000,
            z: 0,
        },
        Position {
            x: 31_000,
            y: 31_000,
            z: 0,
        },
        Position {
            x: 30_000,
            y: 24_000,
            z: 0,
        },
    ];
    let initial_rng = 0x1234;
    let configure = |session: &mut Mc2Simulation, all_blocked: bool| {
        session.arena.slots.free_slots.retain(|slot| !candidate_slots.contains(slot));
        let player_entity_index = session.state.entity_index;
        for entity in &mut session.arena.entities {
            if entity.class == 3 && entity.index != player_entity_index {
                entity.active = false;
                entity.next_relation = None;
                entity.record[4..8].fill(0);
            }
        }
        session.state.position = target_positions[0];
        let first_candidate_id = session.arena.entities[candidate_indices[0]].index;
        let local = &mut session.arena.entities[local_index];
        local.active = true;
        local.class = 3;
        local.life = 100;
        local.control_flags = 0x20;
        local.next_relation = Some(first_candidate_id);
        local.record[4..8].copy_from_slice(&(u32::from(first_candidate_id) + 1).to_le_bytes());
        session.shared_spells.player_entity.set_control_flags(0x20);
        session.shared_spells.caster.control_flags = 0x20;
        for player in &mut session.shared_spells.player_entities {
            if player.index == player_entity_index {
                player.set_control_flags(0x20);
            }
        }
        for (offset, candidate_index) in candidate_indices.iter().copied().enumerate() {
            let candidate = &mut session.arena.entities[candidate_index];
            candidate.active = true;
            candidate.class = 3;
            candidate.model = 0;
            candidate.life = 100;
            candidate.control_flags = if all_blocked || offset == 0 { 0x20 } else { 0 };
            candidate.position = target_positions[offset];
            candidate.next_relation = None;
            candidate.record[4..8].fill(0);
        }
        for (offset, candidate_index) in linked_order.iter().copied().enumerate() {
            let next = linked_order
                .get(offset + 1)
                .map(|next_index| session.arena.entities[*next_index].index);
            let candidate = &mut session.arena.entities[candidate_index];
            candidate.next_relation = next;
            if let Some(next) = next {
                candidate.record[4..8].copy_from_slice(&(u32::from(next) + 1).to_le_bytes());
            } else {
                candidate.record[4..8].fill(0);
            }
        }
        let heading = heading_for_positions(source_position, target_positions[1]);
        let source = session
            .arena
            .bee_creatures
            .iter_mut()
            .find(|bee| bee.source_entity_index == row229_slot)
            .expect("production row 229 source");
        source.position = source_position;
        source.yaw = i16::try_from(heading).expect("Bee heading fits");
        source.action = 17;
        source.target_entity_index = None;
        source.source_byte_3e = 0;
        // sub_68C70 decrements this before action 17 scans its frozen list.
        source.source_byte_39 = 2;
        source.entity_rng = initial_rng;
        source.roll = 0;
    };

    configure(&mut session, false);
    let first = next_rng16(initial_rng);
    let second = next_rng16(first);
    let third = next_rng16(second);
    let expected_roll = (i32::from((second & 0xff) as u8) + 85)
        * (i32::try_from(2 * (u32::from(first % 0x9d) / 79)).expect("Bee roll direction fits") - 1);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let acquired = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("naturally targeted Bee remains live");
    assert_eq!(acquired.action, 18);
    assert_eq!(acquired.source_byte_39, 1);
    assert_eq!(
        acquired.target_entity_index,
        Some(session.arena.entities[candidate_indices[1]].index)
    );
    assert_eq!(acquired.entity_rng, third);
    assert_eq!(acquired.last_sound_id, (third & 1) + 12);
    assert_eq!(acquired.roll, expected_roll as i16 & 0x07ff);
    assert_eq!(acquired.source_byte_3e, 1);
    assert_eq!(acquired.dword_0x10, 1);

    session.reset();
    fire_level_two_model32_group(&mut session, 21);
    let row229_slot_after_reset = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("production group-21 Bee after reset");
    assert_eq!(row229_slot_after_reset, row229_slot);
    configure(&mut session, true);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let no_target = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("no-target Bee remains live");
    assert_eq!(no_target.action, 17);
    assert_eq!(no_target.target_entity_index, None);
    assert_eq!(no_target.entity_rng, second);
    assert_eq!(no_target.roll, expected_roll as i16 & 0x07ff);
    assert_eq!(no_target.source_byte_3e, 1);

    // With eligible candidates present, a zero byte-0x39 suppresses the
    // class-3 scan but does not suppress the two preceding wander draws.
    for candidate_index in [candidate_indices[1], candidate_indices[2]] {
        session.arena.entities[candidate_index].control_flags = 0;
    }
    let source = session
        .arena
        .bee_creatures
        .iter_mut()
        .find(|bee| bee.source_entity_index == row229_slot)
        .expect("no-target Bee source");
    source.source_byte_3e = 0;
    source.source_byte_39 = 0;
    // sub_68C70 would otherwise refill byte39 because the local player is
    // nearby. A one-tick byte3A delay preserves the intended gated visit.
    source.proximity_delay = 1;
    source.entity_rng = initial_rng;
    source.roll = 0;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let gated = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("byte-0x39-gated Bee remains live");
    assert_eq!(gated.action, 17);
    assert_eq!(gated.target_entity_index, None);
    assert_eq!(gated.entity_rng, second);
    assert_eq!(gated.roll, expected_roll as i16 & 0x07ff);
    assert_eq!(gated.source_byte_3e, 1);
    assert_eq!((gated.source_byte_39, gated.proximity_delay), (0, 0));
    let no_target_rng = no_target.entity_rng;
    let no_target_roll = no_target.roll;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let off_cadence = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == row229_slot)
        .copied()
        .expect("off-cadence Bee remains live");
    assert_eq!(off_cadence.action, 17);
    assert_eq!(off_cadence.target_entity_index, None);
    assert_eq!(off_cadence.entity_rng, no_target_rng);
    assert_eq!(off_cadence.roll, no_target_roll);
    assert_eq!(off_cadence.source_byte_3e, 2);
    assert_eq!(off_cadence.source_byte_39, 16);
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_bee_activation_filters_kind_subtype_and_preserves_source_order() {
    let mut session = level_two_campaign_session();
    fire_level_two_model32_group(&mut session, 21);
    let bees = session.world_objects().bee_creatures();
    assert!(
        !bees.is_empty(),
        "rooted Bee producer groups should activate"
    );
    assert!(
        bees.windows(2)
            .all(|rows| { rows[0].source_entity_index < rows[1].source_entity_index })
    );
    assert!(bees.iter().all(|bee| {
        session.mission().authored_features().iter().any(|feature| {
            bee.authored_index() == Some(feature.index)
                && feature.kind == 5
                && feature.subtype == 2
                && matches!(feature.activation_group, 4 | 17 | 21 | 29)
        })
    }));
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(event, Mc2DispatchEvent::AuthoredGroupActivated { group, .. }
                if matches!(group, 4 | 17 | 21 | 29))
    }));
}

#[test]
fn level_two_authored_model6_runs_source_callback_and_spawn_branch() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 authored model-6 session");
    let baseline_hash = session.campaign_state_hash();

    // The qualified census has four authored class-10/model-6 rows. The
    // constructor payload comes from NewAdd0A06_4E5F0, not from a test
    // fixture or a generic alias.
    let first = session
        .allocate_authored_model6(361)
        .expect("authored model-6 row 361");
    let second = session
        .allocate_authored_model6(362)
        .expect("authored model-6 row 362");
    assert_ne!(first.source_entity_index, second.source_entity_index);
    assert_eq!(first.entity_id, first.source_entity_index);
    assert_eq!(
        (
            first.model,
            first.action,
            first.subspell_index,
            first.max_life,
            first.life,
            first.height_offset,
            first.dword_0x10,
            first.particle_index,
            first.control_flags,
            first.shift_rot_x,
            first.shift_rot_y,
        ),
        (6, 6, 50, 240, 240, 0, 0, 228, 0x0002_0004, 272, 1536)
    );
    let before_turn = first;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let stepped = session
        .world_objects()
        .authored_model6()
        .iter()
        .find(|source| source.source_entity_index == first.source_entity_index)
        .copied()
        .expect("model-6 source survives first callback");
    assert_eq!(stepped.life, before_turn.life - 1);
    assert_eq!(stepped.dword_0x10, 1);
    assert_eq!(stepped.particle_index, before_turn.particle_index + 1);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel6,
            source_slot,
            ..
        } if *source_slot == first.source_entity_index
    )));

    // Drive the late-life branch until the pinned RNG `% 7` child branch
    // fires. Resetting only the callback words keeps this a discriminating
    // source-RNG test while avoiding a probabilistic assertion.
    let mut child = None;
    for _ in 0..32 {
        if let Some(found) = session.world_objects().model6_spawned_children().first().copied() {
            child = Some(found);
            break;
        }
        let mut economy_view = session.fixture_world_objects_mut();
        let source = economy_view
            .authored_model6
            .iter_mut()
            .find(|source| source.source_entity_index == first.source_entity_index)
            .expect("model-6 source remains live");
        source.life = 11;
        source.dword_0x10 = 1;
        assert!(
            session
                .fixture_world_objects_mut()
                .step_authored_model6_slot(first.source_entity_index)
        );
    }
    let child = child.expect("model-6 source eventually emits subtype-14 child");
    assert_eq!(
        (
            child.parent_entity_index,
            child.parent_entity_id,
            child.source_class,
            child.model,
            child.action,
            child.max_life,
            child.life,
            child.actual_speed,
            child.min_speed,
            child.dword_0x10,
            child.particle_index,
            child.control_flags,
        ),
        (
            first.source_entity_index,
            first.entity_id,
            9,
            14,
            15,
            32,
            15,
            128,
            128,
            100,
            198,
            0,
        )
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model6_spawned_child_slot(child.source_entity_index)
    );
    let stepped_child = session
        .world_objects()
        .model6_spawned_children()
        .iter()
        .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        .copied()
        .expect("spawned child remains live");
    assert_eq!(stepped_child.actual_speed, 124);
    assert!(stepped_child.position.z >= child.position.z);
    let views = session.campaign_entity_presentations(0).unwrap();
    let view = views.iter().find(|row| row.entity_index == child.source_entity_index)
        .expect("a live ground fire child has a separate sprite");
    assert_eq!((view.source_id, view.position, view.render_parameter_index),
        (child.parent_entity_id, stepped_child.position, stepped_child.particle_index));

    session
        .fixture_world_objects_mut()
        .model6_spawned_children
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        .expect("spawned child remains mutable for expiry")
        .life = -1;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden_child = session
        .world_objects()
        .model6_spawned_children()
        .iter()
        .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        .copied()
        .expect("expired child remains allocated through its callback pass");
    assert!(!hidden_child.active);
    assert_ne!(hidden_child.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(!session.campaign_entity_presentations(0).unwrap().iter()
        .any(|row| row.entity_index == hidden_child.source_entity_index));
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(child.source_entity_index)
    );
    assert!(
        !session
            .world_objects()
            .slots.free_slots
            .contains(&child.source_entity_index)
    );
    session
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    assert!(
        session
            .world_objects()
            .model6_spawned_children()
            .iter()
            .all(|candidate| candidate.source_entity_index != child.source_entity_index)
    );
    assert!(
        !session
            .world_objects()
            .map_chains()
            .is_linked(child.source_entity_index)
    );
    assert!(
        session
            .world_objects()
            .slots.free_slots
            .contains(&child.source_entity_index)
    );

    // `sub_104D0_terrain_tile_is_water` disables drawing after the
    // height projection. Force the live second source onto a source water
    // tile to exercise that real branch before reclaim.
    let water_tile = terrain_index(
        second.position.x.to_be_bytes()[0],
        second.position.y.to_be_bytes()[0],
    );
    session.canonical_terrain_mut().planes.terrain_types[water_tile] = 0;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model6_slot(second.source_entity_index)
    );
    assert!(
        !session
            .world_objects()
            .authored_model6()
            .iter()
            .find(|source| source.source_entity_index == second.source_entity_index)
            .expect("water-tested model-6 source")
            .active
    );
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    assert!(
        session
            .world_objects()
            .authored_model6()
            .iter()
            .all(|source| source.source_entity_index != second.source_entity_index)
    );

    // Exhaustion is a real allocator failure, not a mocked success path.
    let mut exhausted = session.world_objects().clone();
    exhausted.slots.free_slots.clear();
    for source in &mut exhausted.authored_model6 {
        source.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    let before_exhaustion = exhausted.clone();
    let terrain = session.canonical_terrain().clone();
    assert!(
        exhausted
            .allocate_authored_model6(363, Position::default(), &terrain)
            .is_none()
    );
    assert_eq!(exhausted, before_exhaustion);

    session
        .fixture_world_objects_mut()
        .authored_model6
        .iter_mut()
        .find(|source| source.source_entity_index == first.source_entity_index)
        .expect("model-6 parent for expiry")
        .life = -1;
    let parent_phase_before = session
        .world_objects()
        .authored_model6()
        .iter()
        .find(|source| source.source_entity_index == first.source_entity_index)
        .expect("model-6 parent before expiry")
        .phase;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden_parent = session
        .world_objects()
        .authored_model6()
        .iter()
        .find(|source| source.source_entity_index == first.source_entity_index)
        .expect("model-6 parent remains allocated through its callback pass");
    // Shared effects hide on expiry and release the slot at the next sweep.
    assert!(hidden_parent.active);
    assert_ne!(hidden_parent.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(!session.campaign_entity_presentations(0).unwrap().iter()
        .any(|row| row.entity_index == first.source_entity_index));
    assert_eq!(hidden_parent.phase, parent_phase_before.wrapping_add(1));
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .authored_model6()
            .iter()
            .all(|source| source.source_entity_index != first.source_entity_index)
    );

    session.reset();
    assert!(session.world_objects().authored_model6().is_empty());
    assert!(session.world_objects().model6_spawned_children().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_model17_runs_meteor_constructor_and_spawn_branch() {
    let mut session = level_two_campaign_session_with_owner_cache();
    let baseline_hash = session.campaign_state_hash();

    // AUT-L2-0157 is a qualified class-10/subtype-17 row. Its parent
    // fields are the explicit AddMeteor_4ED70 constructor payload.
    let meteor = session
        .allocate_authored_model17(157)
        .expect("authored model-17 row 157");
    assert_eq!(
        (
            meteor.entity_id,
            meteor.source_class,
            meteor.model,
            meteor.action,
            meteor.subspell_index,
            meteor.max_life,
            meteor.life,
            meteor.control_flags,
            meteor.shift_rot_x,
            meteor.shift_rot_y,
        ),
        (
            meteor.source_entity_index,
            10,
            17,
            17,
            3000,
            10,
            10,
            0,
            0,
            0
        )
    );

    // The production outer cursor visits the parent and materializes the
    // three source SEARCH.DAT shape-0 child cells.
    session.start_creature17_trace();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let parent = session
        .world_objects()
        .authored_model17()
        .iter()
        .find(|source| source.source_entity_index == meteor.source_entity_index)
        .copied()
        .expect("Meteor parent survives first callback");
    assert_eq!(
        (
            parent.life,
            parent.dword_0x10,
            parent.control_flags,
            parent.shift_rot_x,
            parent.shift_rot_y,
        ),
        (9, 2, 0x0001_0002, 0, 512)
    );
    let impact_children = session.take_creature17_trace().meteor_children;
    assert_eq!(impact_children.len(), 3);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel17,
            source_slot,
            ..
        } if *source_slot == meteor.source_entity_index
    )));
    for (parent, child, packet) in &impact_children {
        assert_eq!(parent.source_slot, meteor.source_entity_index);
        assert_eq!(
            (packet.index, packet.source_id, packet.class, packet.model, packet.action),
            (child.source_slot, meteor.entity_id, 10, 0, 0)
        );
        assert_eq!((packet.subspell_index, packet.max_life, packet.life), (400, 8, 8));
        assert_eq!((packet.array_pitch(), packet.array_roll(), packet.array_fov()), (512, 512, 512));
        assert_eq!(packet.yaw, meteor.yaw);
        assert_eq!(packet.control_flags & 0x0003_0080, 0x0003_0080);
    }

    // Observe both lifetimes on the normal cursor. A hidden packet is still
    // current until the following numeric visit retires its incarnation.
    let (parent_handle, child, _) = &impact_children[0];
    let child_slot = usize::from(child.source_slot);
    let mut child_hidden = false;
    let mut parent_hidden = false;
    for _ in 0..12 {
        let before = session.session.state.live.arena.entities[child_slot].clone();
        let old_child = session.session.state.live.arena.resolve(*child).is_some();
        let old_parent = session.world_objects().authored_model17().iter()
            .find(|row| row.source_entity_index == meteor.source_entity_index).copied();
        session.step_outer_turn(PlayerCommand::default(), 0);
        let arena = &session.session.state.live.arena;
        if old_child {
            if before.drawing_disabled() {
                assert!(arena.resolve(*child).is_none());
            } else {
                let next = &arena.entities[child_slot];
                assert!(arena.resolve(*child).is_some());
                assert_eq!(next.life, before.life - 1);
                assert_eq!(next.phase, before.phase.wrapping_add(1));
                assert_eq!(next.drawing_disabled(), next.life < -1);
                if next.drawing_disabled() {
                    assert_eq!(next.life, -2);
                    child_hidden = true;
                }
            }
        }
        if let Some(previous) = old_parent {
            if previous.control_flags & 0x400 != 0 {
                assert!(arena.resolve(*parent_handle).is_none());
            } else {
                let next = session.world_objects().authored_model17().iter()
                    .find(|row| row.source_entity_index == meteor.source_entity_index).unwrap();
                assert_eq!((next.life, next.phase), (previous.life - 1, previous.phase.wrapping_add(1)));
                assert_eq!(next.control_flags & 0x400 != 0, next.life < 0);
                if next.control_flags & 0x400 != 0 {
                    assert!(next.active);
                    assert_eq!(next.life, -1);
                    parent_hidden = true;
                }
            }
        }
        if parent_hidden && child_hidden && arena.resolve(*parent_handle).is_none()
            && arena.resolve(*child).is_none()
        {
            break;
        }
    }
    assert!(parent_hidden && child_hidden);
    assert!(session.session.state.live.arena.resolve(*parent_handle).is_none());
    assert!(session.session.state.live.arena.resolve(*child).is_none());

    session.reset();
    assert!(session.world_objects().authored_model17().is_empty());
    assert!(session.world_objects().model17_spawned_children().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_model22_runs_wind_constructor_chain_and_expiry() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();

    // AUT-L2-0110 is a qualified class-10/subtype-22 row. The authored
    // path derives the wind axis from parameters before AddWind_4F040
    // creates its model-22 parent and eleven model-75 chain rows.
    let wind = session
        .allocate_authored_model22(110)
        .expect("authored model-22 row 110");
    assert_eq!(
        (
            wind.entity_id,
            wind.source_class,
            wind.model,
            wind.action,
            wind.word_0x2c,
            wind.word_0x2e,
            wind.actual_speed,
            wind.minimum_speed,
        ),
        (wind.source_entity_index, 10, 22, 22, 0, 1, 50, 20,)
    );
    assert_eq!(
        (
            wind.maximum_speed,
            wind.max_life,
            wind.life,
            wind.subspell_index,
            wind.particle_index,
            wind.shift_rot_x,
            wind.shift_rot_y,
        ),
        (10, 500, 500, 1000, 293, 38, 31,)
    );
    assert_eq!(session.world_objects().model22_spawned_children().len(), 11);
    // `sub_4A310` constructs at the authored tile center, then rewrites
    // only the model-22 axis x/y from par2/par1.
    assert_eq!((wind.position.x, wind.position.y), (640, 49_792));
    assert_eq!((wind.axis_position.x, wind.axis_position.y), (128, 128));
    assert_eq!(wind.position.z, wind.axis_position.z);
    let first_child = session.world_objects().model22_spawned_children()[0];
    assert_eq!(
        (
            first_child.parent_entity_index,
            first_child.parent_entity_id,
            first_child.source_class,
            first_child.model,
            first_child.action,
            first_child.segment_index,
            first_child.word_0x2c,
            first_child.word_0x36,
            first_child.particle_index,
            first_child.shift_rot_x,
            first_child.shift_rot_y,
            first_child.phase,
        ),
        (
            wind.source_entity_index,
            wind.entity_id,
            10,
            75,
            82,
            1,
            1,
            62,
            294,
            44,
            36,
            0,
        )
    );
    assert_eq!((first_child.max_life, first_child.life), (500, 500));
    assert!(first_child.drawing_enabled);

    let before_position = wind.position;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let stepped = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == wind.source_entity_index)
        .copied()
        .expect("Wind parent survives first callback");
    assert_eq!(stepped.life, 499);
    assert_eq!(stepped.phase, wind.phase.wrapping_add(1));
    assert_ne!(stepped.position, before_position);
    assert_eq!(
        session
            .world_objects()
            .model22_spawned_children()
            .iter()
            .find(|child| child.source_entity_index == first_child.source_entity_index)
            .expect("Wind child remains linked")
            .phase,
        first_child.phase,
        "UpdateEntities action 82 has a matching selector word but a null callback"
    );
    let stepped_child = session
        .world_objects()
        .model22_spawned_children()
        .iter()
        .find(|child| child.source_entity_index == first_child.source_entity_index)
        .copied()
        .expect("Wind child after action-82 writeback");
    assert_eq!(stepped_child.action, 82);
    assert_eq!((stepped_child.max_life, stepped_child.life), (500, 500));
    assert!(stepped_child.drawing_enabled);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel22,
            source_slot,
            ..
        } if *source_slot == wind.source_entity_index
    )));
    assert!(session.dispatch_events().iter().all(|event| !matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::Model22SpawnedChild,
            ..
        }
    )));

    // Exhaustion is a real allocator failure, not a mocked success path.
    let saved_free_slots = session.world_objects().slots.free_slots.clone();
    session.fixture_world_objects_mut().slots.free_slots.clear();
    let parent_count = session.world_objects().authored_model22().len();
    assert!(session.allocate_authored_model22(114).is_none());
    assert_eq!(session.world_objects().authored_model22().len(), parent_count);
    session.fixture_world_objects_mut().slots.free_slots = saved_free_slots;

    // The parent callback disables the entire linked chain. UpdateEntities'
    // common epilogue advances the parent in that pass; the next pass
    // prologue returns every map-linked source slot to the shared arena.
    session
        .fixture_world_objects_mut()
        .fields
        .authored_model22
        .iter_mut()
        .find(|source| source.source_entity_index == wind.source_entity_index)
        .expect("Wind parent for expiry")
        .life = -1;
    let parent_phase_before = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == wind.source_entity_index)
        .expect("Wind parent before expiry")
        .phase;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden_parent = session
        .world_objects()
        .authored_model22()
        .iter()
        .find(|source| source.source_entity_index == wind.source_entity_index)
        .expect("Wind parent remains allocated through its callback pass");
    assert!(hidden_parent.active);
    assert_ne!(hidden_parent.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(hidden_parent.source_entity_index)
    );
    assert_eq!(hidden_parent.phase, parent_phase_before.wrapping_add(1));
    assert!(
        session
            .world_objects()
            .model22_spawned_children()
            .iter()
            .all(|child| !child.active)
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .authored_model22()
            .iter()
            .all(|source| source.source_entity_index != wind.source_entity_index)
    );
    assert!(session.world_objects().model22_spawned_children().is_empty());

    session.reset();
    assert!(session.world_objects().authored_model22().is_empty());
    assert!(session.world_objects().model22_spawned_children().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
#[ignore = "requires optional local Level 2 ledger and package"]
fn level_two_whirlwind_action82_player_handoff_is_exact() {
    let ledger: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../private/remc2-sim-rs/level2-conformance/denominator/level2-dispatch-rng-audio-presentation.json",
        ),
    ).expect("optional Level 2 ledger"))
    .expect("pinned Level 2 dispatch ledger");
    let rows = ledger["dispatch"]["rows"]
        .as_array()
        .expect("dispatch rows");
    let class5_row = rows
        .iter()
        .find(|row| row["id"] == "DSP-L2-155")
        .expect("class-5 action-82 dispatch row");
    assert_eq!(class5_row["runtime_class"], 5);
    assert_eq!(class5_row["physical_slot"], 82);
    assert_eq!(class5_row["resolved_function"], "sub_22540");
    assert_eq!(class5_row["stored_address_hex"], "0x00203540");
    assert_eq!(
        class5_row["classification"],
        "mechanically_unreachable_level2"
    );
    let class10_row = rows
        .iter()
        .find(|row| row["id"] == "DSP-L2-492")
        .expect("class-10 action-82 dispatch row");
    assert_eq!(class10_row["runtime_class"], 10);
    assert_eq!(class10_row["physical_slot"], 82);
    assert_eq!(class10_row["resolved_function"], "");
    assert_eq!(class10_row["classification"], "disabled_slot");

    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Whirlwind session");
    let baseline_hash = session.campaign_state_hash();
    let wind = session
        .allocate_authored_model22(110)
        .expect("authored Whirlwind row 110");
    assert_eq!(wind.authored_index, 110);
    let child = session.world_objects().model22_spawned_children()[0];
    assert_eq!((child.model, child.action), (75, 82));

    // Deliberately combine the packet's supposed rejection predicates:
    // occupied family, no free hand, and an ineligible player row. The
    // pinned model-range gate reads none of them and dispatches no
    // callback, so the complete spell projection must remain byte-for-byte
    // unchanged.
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.players[0].enabled_spell_holders[10] = 999;
        shared.players[0].left_spell_slot_raw = 4;
        shared.players[0].right_spell_slot_raw = 5;
        shared.player_entities[0].active = false;
    }
    let spells_before = session.shared_spells().clone();
    let economy_events_before = session.world_objects().events.clone();
    let global_rng_before = session.world_objects().global_rng;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model22_spawned_child_slot(child.source_entity_index)
    );
    let directly_stepped = session
        .world_objects()
        .model22_spawned_children()
        .iter()
        .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        .copied()
        .expect("directly stepped action-82 child");
    assert_eq!(directly_stepped.action, 82);
    assert_eq!(directly_stepped.phase, child.phase.wrapping_add(1));
    assert_eq!(directly_stepped.life, child.life);
    assert_eq!(directly_stepped.position, child.position);
    assert_eq!(directly_stepped.entity_rng, child.entity_rng);
    assert!(!directly_stepped.drawing_enabled);
    assert_eq!(session.shared_spells(), &spells_before);
    assert_eq!(session.world_objects().events, economy_events_before);
    assert_eq!(session.world_objects().global_rng, global_rng_before);

    // The ordinary Level 2 source cursor sees the same selector, but unlike
    // the direct ApplyEvents helper above, UpdateEntities finds a matching
    // action-table word and a null callback address. The parent still owns
    // linked-chain motion; the child itself is retained without dispatch,
    // phase advance, or hiding.
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    let replay_once = session
        .allocate_authored_model22(110)
        .expect("first production Whirlwind replay");
    let replay_child_before = session.world_objects().model22_spawned_children()[0];
    let replay_child_slot = replay_child_before.source_entity_index;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let first_hash = session.campaign_state_hash();
    assert!(
        session
            .world_objects()
            .model22_spawned_children()
            .iter()
            .any(
                |candidate| candidate.source_entity_index == replay_child_slot
                    && candidate.action == 82
                    && candidate.life == 500
                    && candidate.drawing_enabled
                    && candidate.phase == replay_child_before.phase
            )
    );
    assert!(session.dispatch_events().iter().all(|event| !matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::Model22SpawnedChild,
            source_slot,
            ..
        } if *source_slot == replay_child_slot
    )));
    assert!(session.dispatch_events().iter().all(|event| !matches!(
        event,
        Mc2DispatchEvent::SpellAcquisition {
            source_slot,
            result: Some(_),
            ..
        } if *source_slot == replay_child_slot
    )));

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    let replay_twice = session
        .allocate_authored_model22(110)
        .expect("second production Whirlwind replay");
    assert_eq!(replay_twice, replay_once);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.campaign_state_hash(), first_hash);
}

#[test]
fn level_two_model59_checkpoint_smoke_constructor_rng_and_capacity_gate() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-59 smoke session");
    let position = session
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 343)
        .expect("authored checkpoint row")
        .world_position(0);
    let initial_global = session.world_objects().global_rng;
    let checkpoint = session
        .fixture_world_objects_mut()
        .allocate_authored_model59(343, position)
        .expect("checkpoint constructor has the source 32-row capacity");
    let expected_life_rng = next_rng16(
        checkpoint
            .source_entity_index
            .wrapping_add(initial_global as u16),
    );
    let expected_parent_rng = next_rng16(expected_life_rng);
    assert_eq!(checkpoint.max_life, (expected_life_rng % 0x64) as i16 + 800);
    assert_eq!(checkpoint.actual_speed, (expected_parent_rng % 0x11) as i16);

    let parent_rng_before_callback = checkpoint.entity_rng;
    let global_before_callback = session.world_objects().global_rng;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model59_slot(checkpoint.source_entity_index)
    );
    let parent_rng_after_first = next_rng16(parent_rng_before_callback);
    let parent_rng_after_two = next_rng16(parent_rng_after_first);
    let parent_rng_after_child = next_rng16(parent_rng_after_two);
    let child = session
        .world_objects()
        .model59_smoke_children()
        .first()
        .copied()
        .expect("checkpoint callback allocates a smoke child");
    let child_initial_rng = next_rng16(
        child
            .source_entity_index
            .wrapping_add(next_rng32(global_before_callback) as u16),
    );
    let expected_child_speed = (child_initial_rng % 0x35) as i16
        + 51
        + checkpoint.actual_speed
        + (parent_rng_after_child % 0x4D) as i16;
    assert_eq!(
        (
            session.world_objects().global_rng,
            parent_rng_after_child,
            child.entity_rng,
            child.actual_speed,
            child.life,
            child.particle_index,
        ),
        (
            next_rng32(global_before_callback),
            parent_rng_after_child,
            child_initial_rng,
            expected_child_speed,
            32,
            67,
        )
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model59_smoke_child_slot(child.source_entity_index)
    );
    let stepped_child = session
        .world_objects()
        .model59_smoke_children()
        .first()
        .copied()
        .expect("smoke child remains live after its first callback");
    assert_eq!(
        (
            stepped_child.life,
            stepped_child.actual_speed,
            stepped_child.dword_0x10,
            stepped_child.particle_index,
        ),
        (31, (expected_child_speed - 4).clamp(64, 128), 1, 67)
    );
    let child_position_before_zero = stepped_child.position;
    let child_phase_before_zero = stepped_child.phase;
    let child_rng_before_zero = stepped_child.entity_rng;
    session
        .fixture_world_objects_mut()
        .model59_smoke_children
        .first_mut()
        .expect("model-59 child for life-zero callback")
        .life = 0;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model59_smoke_child_slot(stepped_child.source_entity_index)
    );
    let child_after_zero = session
        .world_objects()
        .model59_smoke_children()
        .first()
        .copied()
        .expect("model-59 child survives life-zero callback");
    assert_eq!(child_after_zero.life, -1);
    assert!(child_after_zero.drawing_enabled);
    assert_eq!(
        child_after_zero.phase,
        child_phase_before_zero.wrapping_add(1)
    );
    assert_ne!(child_after_zero.position, child_position_before_zero);
    assert_eq!(child_after_zero.entity_rng, child_rng_before_zero);

    let child_position_before_negative = child_after_zero.position;
    let child_phase_before_negative = child_after_zero.phase;
    session
        .fixture_world_objects_mut()
        .model59_smoke_children
        .first_mut()
        .expect("model-59 child for terminal callback")
        .life = -1;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model59_smoke_child_slot(child_after_zero.source_entity_index)
    );
    let child_after_negative = session
        .world_objects()
        .model59_smoke_children()
        .first()
        .copied()
        .expect("model-59 child remains retained after terminal callback");
    assert_eq!(child_after_negative.life, -2);
    assert!(!child_after_negative.drawing_enabled);
    assert_eq!(
        child_after_negative.phase,
        child_phase_before_negative.wrapping_add(1)
    );
    assert_eq!(
        child_after_negative.position,
        child_position_before_negative
    );

    let mut zero_parent = inspection
        .level2_reset_session()
        .expect("life-zero model-59 parent session");
    let zero_parent_position = zero_parent
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 343)
        .expect("authored checkpoint row for life-zero parent")
        .world_position(0);
    let zero_parent_source = zero_parent
        .fixture_world_objects_mut()
        .allocate_authored_model59(343, zero_parent_position)
        .expect("life-zero parent constructor");
    let zero_parent_phase = zero_parent_source.phase;
    zero_parent
        .fixture_world_objects_mut()
        .authored_model59
        .first_mut()
        .expect("life-zero parent source")
        .life = 0;
    assert!(
        zero_parent
            .fixture_world_objects_mut()
            .step_authored_model59_slot(zero_parent_source.source_entity_index)
    );
    let zero_parent_after = zero_parent
        .world_objects()
        .authored_model59()
        .first()
        .copied()
        .expect("life-zero parent remains live");
    assert_eq!(zero_parent_after.life, -1);
    assert!(zero_parent_after.drawing_enabled);
    assert_eq!(zero_parent_after.phase, zero_parent_phase.wrapping_add(1));
    assert_eq!(zero_parent.world_objects().model59_smoke_children().len(), 1);

    let mut negative_parent = inspection
        .level2_reset_session()
        .expect("terminal model-59 parent session");
    let negative_parent_position = negative_parent
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 343)
        .expect("authored checkpoint row for terminal parent")
        .world_position(0);
    let negative_parent_source = negative_parent
        .fixture_world_objects_mut()
        .allocate_authored_model59(343, negative_parent_position)
        .expect("terminal parent constructor");
    let negative_parent_global = negative_parent.world_objects().global_rng;
    let negative_parent_rng = negative_parent_source.entity_rng;
    let negative_parent_phase = negative_parent_source.phase;
    negative_parent
        .fixture_world_objects_mut()
        .authored_model59
        .first_mut()
        .expect("terminal parent source")
        .life = -1;
    assert!(
        negative_parent
            .fixture_world_objects_mut()
            .step_authored_model59_slot(negative_parent_source.source_entity_index)
    );
    let negative_parent_after = negative_parent
        .world_objects()
        .authored_model59()
        .first()
        .copied()
        .expect("terminal parent remains retained");
    assert_eq!(negative_parent_after.life, -2);
    assert!(!negative_parent_after.drawing_enabled);
    assert_eq!(
        negative_parent_after.phase,
        negative_parent_phase.wrapping_add(1)
    );
    assert_eq!(negative_parent_after.entity_rng, negative_parent_rng);
    assert_eq!(negative_parent.world_objects().global_rng, negative_parent_global);
    assert!(
        negative_parent
            .world_objects()
            .model59_smoke_children()
            .is_empty()
    );

    let mut exhausted = inspection
        .level2_reset_session()
        .expect("second Level 2 model-59 smoke session");
    let exhausted_position = exhausted
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 343)
        .expect("authored checkpoint row")
        .world_position(0);
    let exhausted_checkpoint = exhausted
        .fixture_world_objects_mut()
        .allocate_authored_model59(343, exhausted_position)
        .expect("checkpoint constructor allocates before exhaustion");
    let global_before_exhaustion_callback = exhausted.world_objects().global_rng;
    let parent_rng_before_exhaustion_callback = exhausted_checkpoint.entity_rng;
    exhausted.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(
        exhausted
            .fixture_world_objects_mut()
            .step_authored_model59_slot(exhausted_checkpoint.source_entity_index)
    );
    let exhausted_parent = exhausted
        .world_objects()
        .authored_model59()
        .first()
        .copied()
        .expect("exhausted checkpoint remains live");
    assert!(exhausted.world_objects().model59_smoke_children().is_empty());
    assert_eq!(
        (exhausted.world_objects().global_rng, exhausted_parent.entity_rng,),
        (
            next_rng32(global_before_exhaustion_callback),
            next_rng16(next_rng16(parent_rng_before_exhaustion_callback)),
        )
    );

    let mut gated = inspection
        .level2_reset_session()
        .expect("third Level 2 model-59 smoke session");
    let gated_position = gated
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 343)
        .expect("authored checkpoint row")
        .world_position(0);
    gated.fixture_world_objects_mut().slots.free_slots.truncate(31);
    let gated_global = gated.world_objects().global_rng;
    assert!(
        gated
            .fixture_world_objects_mut()
            .allocate_authored_model59(343, gated_position)
            .is_none()
    );
    assert_eq!(gated.world_objects().global_rng, gated_global);
    assert_eq!(gated.world_objects().free_slot_count(), 31);
}

#[test]
fn level_two_goat_action11_nonlethal_hit_reaches_partner_and_terrain_settle() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 owner package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Goat action-11 hit session");
    let baseline_goat_hash = session.goat_hash();
    let attacker = session.state.entity_index;
    let mut primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored action-11 Goat slot 39");
    let partner_baseline = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 66)
        .cloned()
        .expect("authored action-9 partner Goat slot 66");
    let original_xy = (primary.position.x, primary.position.y);
    let ground = session.canonical_terrain().ground_height(primary.position);
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(66);
    primary.position.z = ground.wrapping_add(300);
    assert!(session.goats.replace_goat_for_test(primary));
    session
        .submit_goat_damage(39, 100, attacker)
        .expect("nonlethal Level 2 action-11 hit");

    session.step_outer_turn(PlayerCommand::default(), 0);

    let primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("stepped action-11 Goat slot 39");
    assert_eq!(primary.life, 500);
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(attacker));
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!((primary.position.x, primary.position.y), original_xy);
    assert_eq!(primary.position.z, ground.wrapping_add(44));
    assert_eq!(primary.pending_damage, 0);
    assert_eq!(primary.pending_attacker, 0);

    let partner = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 66)
        .expect("stepped partner Goat slot 66");
    assert_eq!(partner.life, partner_baseline.life);
    assert_eq!(partner.action, 14);
    assert_eq!(partner.target_entity_index, Some(attacker));
    assert_eq!(partner.partner_entity_index, None);

    session.reset();
    assert_eq!(session.goat_hash(), baseline_goat_hash);
}

#[test]
fn level_two_goat_action11_partner_follow_and_linked_scan_match_source() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 owner package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Goat action-11 partner-follow session");
    let baseline_hash = session.goat_hash();
    let mut primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored action-11 primary Goat");
    let mut partner = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 66)
        .cloned()
        .expect("authored action-9 partner Goat");
    let mut linked_peer = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 71)
        .cloned()
        .expect("authored linked-list peer Goat");

    let primary_source_id = primary.source_id;
    let primary_position = primary.position;
    let far_position = Position {
        x: primary_position.x.wrapping_add(0x1000),
        y: primary_position.y.wrapping_add(0x1000),
        z: primary_position.z,
    };
    for mut goat in session.goats().to_vec() {
        if matches!(goat.entity_index, 39 | 66 | 71) {
            continue;
        }
        // Source sub_1C560 rejects equal source IDs and then scans the
        // global model-1 linked list, so keep every other row out of the
        // strict 256-unit window and use the primary source ID.
        goat.source_id = primary_source_id;
        goat.position = far_position;
        assert!(session.goats.replace_goat_for_test(goat));
    }

    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(66);
    primary.position = primary_position;
    primary.actual_speed = 0;
    primary.minimum_speed = 0;
    primary.maximum_speed = 0;
    assert!(session.goats.replace_goat_for_test(primary));

    partner.source_id = primary_source_id;
    partner.action = 9;
    partner.phase = 0;
    partner.partner_entity_index = None;
    partner.position = Position {
        x: primary_position.x.wrapping_add(80),
        y: primary_position.y.wrapping_add(40),
        z: primary_position.z,
    };
    partner.maximum_speed = 64;
    partner.actual_speed = 12;
    assert!(session.goats.replace_goat_for_test(partner));

    linked_peer.source_id = primary_source_id.wrapping_add(1);
    linked_peer.action = 9;
    linked_peer.phase = 1;
    linked_peer.partner_entity_index = None;
    linked_peer.position = Position {
        x: primary_position.x.wrapping_add(20),
        y: primary_position.y.wrapping_add(24),
        z: primary_position.z,
    };
    let linked_peer_position = linked_peer.position;
    assert!(session.goats.replace_goat_for_test(linked_peer));

    let expected_roll = i16::try_from(heading_for_positions(
        linked_peer_position,
        primary_position,
    ))
    .expect("linked peer heading fits i16");
    session.step_outer_turn(PlayerCommand::default(), 0);

    let stepped = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("primary Goat remains live after partner-follow callback");
    assert_eq!(stepped.action, 11);
    assert_eq!(stepped.partner_entity_index, Some(66));
    assert_eq!(stepped.actual_speed, 64 + 12);
    assert_eq!(stepped.roll, expected_roll);
    assert_eq!(stepped.phase, 1);

    session.reset();
    assert_eq!(session.goat_hash(), baseline_hash);
}

#[test]
fn level_two_goat_dispatch_uses_live_class3_player_feed_in_source_order() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Goat player-feed session");
    let local_player_index = usize::from(session.state.entity_index);
    let injected_index = session
        .arena
        .entities
        .iter()
        .position(|entity| entity.index != 0 && !entity.active)
        .expect("inactive source row for synthetic class-3 candidate");
    let second_injected_index = session
        .arena
        .entities
        .iter()
        .enumerate()
        .skip(injected_index + 1)
        .find(|(_, entity)| entity.index != 0 && !entity.active)
        .map(|(index, _)| index)
        .expect("second inactive source row for tie-break candidate");
    let mut primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored Goat slot 39");
    primary.action = 9;
    primary.phase = 0;
    primary.position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    primary.yaw = 0;
    primary.roll = 0;
    primary.actual_speed = 0;
    primary.proximity_countdown = 2;
    primary.target_entity_index = None;
    primary.partner_entity_index = None;
    assert!(session.goats.replace_goat_for_test(primary));

    session.state.position = Position {
        x: 10_000,
        y: 9_100,
        z: 0,
    };
    session.arena.entities[local_player_index].control_flags = 0x20;
    session.arena.entities[local_player_index].position = Position {
        x: 40_000,
        y: 40_000,
        z: 0,
    };
    session.arena.entities[injected_index].active = true;
    session.arena.entities[injected_index].class = 3;
    // A non-model-0 class-3 row remains in the source linked list but is
    // not an action-10 player target (`sub_61620`'s `!model` gate).
    session.arena.entities[injected_index].model = 2;
    session.arena.entities[injected_index].life = 100;
    session.arena.entities[injected_index].position = Position {
        x: 10_000,
        y: 9_400,
        z: 0,
    };
    session.arena.entities[injected_index].control_flags = 0;
    session.arena.entities[second_injected_index].active = true;
    session.arena.entities[second_injected_index].class = 3;
    session.arena.entities[second_injected_index].model = 0;
    session.arena.entities[second_injected_index].life = 100;
    session.arena.entities[second_injected_index].position = Position {
        x: 10_000,
        y: 9_400,
        z: 0,
    };
    session.arena.entities[second_injected_index].control_flags = 0;
    session.arena.entities[112].model = 0;
    let second_slot = session.arena.entities[second_injected_index].index;
    let nyphur_slot = session.arena.entities[112].index;
    let injected_slot = session.arena.entities[injected_index].index;
    session.arena.entities[local_player_index].next_relation = Some(second_slot);
    session.arena.entities[local_player_index].record[4..8]
        .copy_from_slice(&(u32::from(second_slot) + 1).to_le_bytes());
    session.arena.entities[second_injected_index].next_relation = Some(nyphur_slot);
    session.arena.entities[second_injected_index].record[4..8]
        .copy_from_slice(&(u32::from(nyphur_slot) + 1).to_le_bytes());
    session.arena.entities[112].next_relation = Some(injected_slot);
    session.arena.entities[112].record[4..8]
        .copy_from_slice(&(u32::from(injected_slot) + 1).to_le_bytes());
    session.arena.entities[injected_index].next_relation = None;
    session.arena.entities[injected_index].record[4..8].fill(0);
    let expected_player_slots = session
        .arena
        .entities
        .iter()
        .filter(|entity| {
            entity.index != 0
                && entity.active
                && entity.class == 3
                && entity.model == 0
                && entity.life >= 0
        })
        .map(|entity| entity.index)
        .collect::<Vec<_>>();
    let goat_player_targets = session.goat_player_targets();
    let source_order = vec![
        session.state.entity_index,
        session.arena.entities[second_injected_index].index,
        session.arena.entities[112].index,
    ];
    assert_ne!(expected_player_slots, source_order);
    assert_eq!(
        goat_player_targets
            .iter()
            .map(|player| player.entity_index)
            .collect::<Vec<_>>(),
        source_order
    );
    assert!(
        !goat_player_targets
            .iter()
            .any(|player| player.entity_index == session.arena.entities[injected_index].index)
    );
    assert_eq!(
        goat_player_targets
            .iter()
            .find(|player| player.entity_index == session.state.entity_index)
            .expect("local class-3 row")
            .position,
        session.state.position
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let goat = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("stepped Goat slot 39");
    assert_eq!(goat.action, 14);
    assert_eq!(
        goat.target_entity_index,
        Some(session.arena.entities[second_injected_index].index)
    );
    assert_eq!(goat.partner_entity_index, None);
}

#[test]
fn level_two_goat_action9_uses_source_movement_cleanup_on_same_tile_production_path() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 owner package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Goat action-9 obstruction-marker session");
    let baseline_goat_hash = session.goat_hash();
    let mut primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 40)
        .cloned()
        .expect("authored action-9 Goat slot 40");
    let original_position = primary.position;
    primary.action = 9;
    // Avoid action-9's cadence-gated acquisition; this slice isolates
    // `sub_1B8C0`'s direct same-tile movement cleanup.
    primary.phase = 1;
    primary.actual_speed = 0;
    primary.proximity_countdown = 0;
    primary.target_entity_index = None;
    primary.partner_entity_index = None;
    primary.control_flags |= 0x0004_0000;
    assert!(session.goats.replace_goat_for_test(primary));

    session.step_outer_turn(PlayerCommand::default(), 0);
    let goat = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 40)
        .expect("stepped action-9 Goat slot 40");
    assert_eq!(goat.control_flags & 0x0004_0000, 0);
    assert_eq!(goat.position.x, original_position.x);
    assert_eq!(goat.position.y, original_position.y);
    assert_eq!(goat.action, 9);

    session.reset();
    assert_eq!(session.goat_hash(), baseline_goat_hash);
}

#[test]
fn level_two_goat_dispatch_falls_back_to_peer_when_all_live_players_are_ineligible() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Goat peer-fallback session");
    let local_player_index = usize::from(session.state.entity_index);
    let injected_index = session
        .arena
        .entities
        .iter()
        .position(|entity| entity.index != 0 && !entity.active)
        .expect("inactive source row for synthetic class-3 candidate");

    let mut primary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored Goat slot 39");
    primary.action = 9;
    primary.phase = 0;
    primary.position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    primary.yaw = 0;
    primary.roll = 0;
    primary.actual_speed = 0;
    // `begin_source_turn` consumes one countdown tick before action 9's
    // cadence gate, so seed two to exercise the live fallback at one.
    primary.proximity_countdown = 2;
    primary.target_entity_index = None;
    primary.partner_entity_index = None;
    assert!(session.goats.replace_goat_for_test(primary));

    let mut peer40 = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 40)
        .cloned()
        .expect("peer Goat slot 40");
    let mut peer41 = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 41)
        .cloned()
        .expect("peer Goat slot 41");
    peer40.position = Position {
        x: 10_000,
        y: 9_400,
        z: 0,
    };
    peer41.position = Position {
        x: 10_000,
        y: 9_200,
        z: 0,
    };
    peer40.partner_entity_index = None;
    peer41.partner_entity_index = Some(66);
    assert!(session.goats.replace_goat_for_test(peer40));
    assert!(session.goats.replace_goat_for_test(peer41));

    session.state.position = Position {
        x: 10_000,
        y: 9_100,
        z: 0,
    };
    session.arena.entities[local_player_index].control_flags = 0x20;
    let local_position = session.state.position;
    session.arena.entities[local_player_index].position = local_position;
    session.arena.entities[injected_index].active = true;
    session.arena.entities[injected_index].class = 3;
    session.arena.entities[injected_index].model = 0;
    session.arena.entities[injected_index].life = 100;
    session.arena.entities[injected_index].position = Position {
        x: 10_000,
        y: 9_300,
        z: 0,
    };
    session.arena.entities[injected_index].control_flags = 0x20;
    let injected_slot = session.arena.entities[injected_index].index;
    session.arena.entities[112].next_relation = Some(injected_slot);
    session.arena.entities[112].record[4..8]
        .copy_from_slice(&(u32::from(injected_slot) + 1).to_le_bytes());
    session.arena.entities[injected_index].next_relation = None;
    session.arena.entities[injected_index].record[4..8].fill(0);

    session.step_outer_turn(PlayerCommand::default(), 0);
    let goat = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("stepped Goat slot 39");
    assert_eq!(goat.action, 11);
    assert_eq!(goat.target_entity_index, None);
    assert_eq!(goat.partner_entity_index, Some(40));
}

#[test]
fn level_two_goat_action9_peer_fallback_requires_proximity_countdown() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 owner package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 action-9 peer-fallback session");

    let configure = |session: &mut Mc2Simulation, proximity_countdown: i8| {
        let mut rows = session.goats().to_vec();
        for goat in &mut rows {
            if !matches!(goat.entity_index, 40 | 41) {
                goat.position = Position {
                    x: 30_000,
                    y: 30_000,
                    z: 0,
                };
                goat.partner_entity_index = Some(66);
            }
        }
        let primary = rows
            .iter_mut()
            .find(|goat| goat.entity_index == 40)
            .expect("authored action-9 Goat slot 40");
        primary.action = 9;
        primary.phase = 0;
        primary.position = Position {
            x: 10_000,
            y: 10_000,
            z: 0,
        };
        primary.yaw = 0;
        primary.actual_speed = 0;
        primary.proximity_countdown = proximity_countdown;
        primary.target_entity_index = None;
        primary.partner_entity_index = None;
        let peer = rows
            .iter_mut()
            .find(|goat| goat.entity_index == 41)
            .expect("authored unpaired peer slot 41");
        peer.position = Position {
            x: 10_000,
            y: 9_400,
            z: 0,
        };
        peer.partner_entity_index = None;
        for goat in rows {
            assert!(session.goats.replace_goat_for_test(goat));
        }
        for entity in session.arena.entities.iter_mut().filter(|entity| {
            entity.active && entity.class == 3 && entity.model == 0 && entity.life >= 0
        }) {
            entity.control_flags |= 0x20;
        }
    };

    // `begin_source_turn` consumes one countdown tick before the entity
    // callback, so seed two to enter action-9's nonzero source branch.
    configure(&mut session, 2);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let goat = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 40)
        .expect("stepped action-9 Goat slot 40");
    assert_eq!(goat.action, 11);
    assert_eq!(goat.partner_entity_index, Some(41));
    assert_eq!(goat.target_entity_index, None);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Goat {
            source_slot: 40,
            ..
        }
    )));

    session.reset();
    configure(&mut session, 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let gated = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 40)
        .expect("gated action-9 Goat slot 40");
    assert_eq!(gated.action, 9);
    assert_eq!(gated.partner_entity_index, None);
    assert_eq!(gated.target_entity_index, None);
}

#[test]
fn level_two_goat_action14_production_distinguishes_ordinary_and_direct_hit_tails() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 owner package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 action-14 tail session");
    let local_player_index = session.state.entity_index;
    let initial_position = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("authored Goat slot 39")
        .position;
    session.state.position = initial_position;
    session.arena.entities[usize::from(local_player_index)].position = initial_position;

    let mut ordinary = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored Goat slot 39");
    ordinary.action = 14;
    ordinary.phase = 1;
    ordinary.rng = 129;
    ordinary.actual_speed = 0;
    ordinary.target_entity_index = Some(local_player_index);
    assert!(session.goats.replace_goat_for_test(ordinary));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let ordinary_after = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("ordinary action-14 Goat");
    assert_eq!(ordinary_after.action, 14);
    assert_eq!(ordinary_after.rng, 39_424);
    assert_eq!(ordinary_after.actual_speed, ordinary_after.minimum_speed);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Goat {
            source_slot: 39,
            events,
            ..
        } if events.iter().any(|event| matches!(
            event,
            GoatStepEvent::Bleat {
                entity_index: 39,
                sound_id: 46,
                action: 14,
                ..
            }
        ))
    )));

    session.reset();
    session.state.position = initial_position;
    session.arena.entities[usize::from(local_player_index)].position = initial_position;
    let mut direct_hit = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .cloned()
        .expect("authored Goat slot 39 after reset");
    direct_hit.action = 14;
    direct_hit.phase = 1;
    direct_hit.rng = 62;
    direct_hit.target_entity_index = Some(local_player_index);
    assert!(session.goats.replace_goat_for_test(direct_hit));
    session
        .submit_goat_damage(39, 1, local_player_index)
        .expect("direct action-14 Goat hit");
    session.step_outer_turn(PlayerCommand::default(), 0);
    let hit_after = session
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("direct-hit action-14 Goat");
    assert_eq!(hit_after.action, 14);
    assert_eq!(hit_after.rng, 989);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Goat {
            source_slot: 39,
            events,
            ..
        } if events.iter().any(|event| matches!(
            event,
            GoatStepEvent::Bleat {
                entity_index: 39,
                sound_id: 46,
                action: 14,
                ..
            }
        ))
    )));
}

#[test]
fn level_two_goat_death_respects_source_burst_suppression_bit() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 suppressed Goat session");
    let goat_slot = LEVEL_TWO_GOAT_INDICES[0];
    assert!(session.goats.set_control_flags(goat_slot, 0x0010_0000));
    let attacker = session.state.entity_index.cast_signed();
    session
        .session
        .state
        .live
        .goats
        .inject_damage(goat_slot, 1_000_000, attacker)
        .expect("inject lethal Goat damage");

    let mut observed_death = false;
    for _ in 0..32 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.dispatch_events().iter().any(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Goat {
                    source_slot,
                    events,
                    ..
                } if *source_slot == goat_slot
                    && events.iter().any(|event| matches!(
                        event,
                        GoatStepEvent::ExtraManaSphereRequested { .. }
                    ))
            )
        }) {
            observed_death = true;
            break;
        }
    }
    assert!(observed_death, "suppressed Goat reached KillEntity tail");
    assert!(!session.world_objects().events().iter().any(|event| {
        matches!(event, EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                ..
            } if *parent_entity_index == goat_slot)
    }));
}

#[test]
fn level_two_goat_production_rejects_tampered_parameter_row() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut tampered = inspection.clone();
    tampered.presentation.entity_parameters[98][2] ^= 1;
    let error = tampered
        .level2_reset_session()
        .expect_err("row 98 tamper must fail closed");
    assert!(error.to_string().contains("row 98 mismatch"));
}

#[test]
fn level_two_goat_production_rejects_wrong_source_row_order() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut tampered = inspection;
    tampered.entities.swap(39, 40);
    let error = tampered
        .level2_reset_session()
        .expect_err("swapped authored Goat rows must fail closed");
    assert!(
        error
            .to_string()
            .contains("reset source slot order mismatch")
    );
}

#[test]
fn dolmen_contact_selects_high_recharge_on_the_following_player_action() {
    let (package, closure) = fixture_paths();
    let world = NativeWorld::load(package, closure).expect("validated package M");
    let dolmen = world
        .entities()
        .iter()
        .find(|entity| {
            entity.active && entity.class == 2 && entity.model == 2 && entity.action == 6
        })
        .expect("Level 1 dolmen");
    let mut session = world.session();
    session.state.position = dolmen.position;
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    session.mission.player_mana = 0;
    session.mission.player_max_mana = 10_000;

    session.step(PlayerCommand::default());
    assert_eq!(
        session.mission.player_mana,
        crate::campaign::mc2_rules::player::PLAYER_OUTDOOR_MANA_REGEN,
        "the dolmen status bit changes the next regen value after this tick's regen"
    );

    session.state.position.x = session.state.position.x.wrapping_add(4_096);
    session.step(PlayerCommand::default());
    assert_eq!(
        session.mission.player_mana,
        crate::campaign::mc2_rules::player::PLAYER_OUTDOOR_MANA_REGEN
            + crate::campaign::mc2_rules::player::PLAYER_RECHARGE_MINIMUM_MANA_REGEN,
        "the latched high recharge value is consumed once after leaving"
    );

    session.step(PlayerCommand::default());
    assert_eq!(
        session.mission.player_mana,
        crate::campaign::mc2_rules::player::PLAYER_OUTDOOR_MANA_REGEN * 2
            + crate::campaign::mc2_rules::player::PLAYER_RECHARGE_MINIMUM_MANA_REGEN,
        "the following out-of-range tick returns to outdoor recharge"
    );
}

#[test]
fn level_two_public_fireball_hits_qualified_water_without_fabricating_an_impact() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 session");
    let baseline_hash = session.campaign_state_hash();

    // The real package starts the local wizard at z=256 over type-0 ground.
    // Ordinary pitch input reaches 250 after sixteen turns; the cast turn
    // reaches251. Using the parent's actual collision FOV, the source-speed
    // 384 flyer remains above ground on its first callback and crosses it on
    // its second. Its lower slot first runs on the following source pass.
    for _ in 0..16 {
        session.step_outer_turn(
            PlayerCommand {
                pitch: 127,
                ..PlayerCommand::default()
            },
            0,
        );
    }
    assert_eq!(session.state.display_pitch, 250);
    // Replay the exact same paid source input under the old writer, so the
    // discriminator observes the water branch rather than invented counters.
    let mut historical = session.clone();
    historical.set_replay_legacy_source_results(true);
    let mut no_cast = session.clone();
    no_cast.step_outer_turn(PlayerCommand { pitch: 127, ..PlayerCommand::default() }, 0);
    let before_accuracy = (
        session.shared_spells().local_player().projectile_attempts,
        session.shared_spells().local_player().projectile_hits,
    );
    let events_before = session.shared_spells().activation_events().len();
    let flyer_slots_before = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .map(|row| row.source_entity_index)
        .collect::<BTreeSet<_>>();
    let impact_slots_before = session
        .world_objects()
        .model17_spawned_children()
        .iter()
        .map(|row| row.source_entity_index)
        .collect::<BTreeSet<_>>();
    let splash_slots_before = session
        .source_arena()
        .entities
        .iter()
        .filter(|row| row.active && (row.class, row.model) == (10, 5))
        .map(|row| row.index)
        .collect::<BTreeSet<_>>();
    let raw_impacts_before = session
        .source_arena()
        .entities
        .iter()
        .filter(|row| row.active && (row.class, row.model) == (10, 0))
        .map(|row| row.index)
        .collect::<BTreeSet<_>>();

    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 0,
            pitch: 127,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    assert_eq!(session.state.display_pitch, 251);
    let charged = session.shared_spells().player_entity();
    let uncharged = no_cast.shared_spells().player_entity();
    assert!(i64::from(charged.mana) + i64::from(charged.mana_regen.min(0))
        < i64::from(uncharged.mana) + i64::from(uncharged.mana_regen.min(0)),
        "the ordinary holder charges or queues mana relative to the same turn without casting");

    let flyer = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .find(|row| !flyer_slots_before.contains(&row.source_entity_index))
        .copied()
        .expect("public family-0 holder creates a class-9 flyer");
    assert_eq!(
        (flyer.source_class, flyer.source_model, flyer.action),
        (9, 0, 0)
    );
    assert_eq!(flyer.owner_entity_index, session.state.entity_index);
    assert_eq!(flyer.source_mana, 20, "the paid cast retains its authored projectile mana");
    assert!(flyer.source_entity_index < session.state.entity_index);
    assert!(flyer.active && !flyer.drawing_disabled);
    assert_eq!(flyer.phase, flyer.source_entity_index as u8);
    assert!(session.dispatch_events().iter().all(|event| !matches!(
        event,
        Mc2DispatchEvent::DynamicArena { source_slot, .. }
            if *source_slot == flyer.source_entity_index
    )));

    session.step_outer_turn(PlayerCommand::default(), 0);
    let first = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .find(|row| row.source_entity_index == flyer.source_entity_index)
        .copied()
        .expect("the first source visit retains the still airborne Fireball");
    assert!(first.active && !first.drawing_disabled);
    assert!(first.position.z > session.canonical_terrain().ground_height(first.position));
    let mut predicted = first.position;
    crate::move_entity(&mut predicted, first.yaw, first.pitch, first.actual_speed);
    assert!(
        predicted.z < session.canonical_terrain().ground_height(predicted),
        "the actual next source movement must cross water, without moving the player or flyer"
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    let flyer = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .find(|row| row.source_entity_index == first.source_entity_index)
        .copied()
        .expect("the contact visit retains the hidden Fireball until prepass");
    assert_eq!(
        (flyer.position.x, flyer.position.y),
        (first.position.x, first.position.y),
        "65C20 restores pre-move XY when clamping a terrain contact"
    );
    assert_eq!(
        flyer.life, first.life,
        "terrain contact does not take the free-flight lifetime branch"
    );
    assert!(
        !flyer.active && flyer.drawing_disabled,
        "water flyer={flyer:?}, player slot={}, dispatch={:?}",
        session.state.entity_index,
        session
            .dispatch_events()
            .iter()
            .filter(|event| matches!(event,
                Mc2DispatchEvent::DynamicArena { source_slot, .. }
                    | Mc2DispatchEvent::Economy { source_slot, .. }
                    if *source_slot == flyer.source_entity_index
            ) || matches!(event, Mc2DispatchEvent::Error { .. }))
            .collect::<Vec<_>>()
    );
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(flyer.source_entity_index)
    );
    assert_eq!(
        session.world_objects().source_rng[&flyer.source_entity_index],
        flyer.entity_rng,
        "the water branch never consumes an impact RNG tail"
    );
    assert!(
        session
            .world_objects()
            .model17_spawned_children()
            .iter()
            .all(|row| impact_slots_before.contains(&row.source_entity_index))
    );
    // Other source actors can emit unrelated impacts in the extra pass that
    // reaches this flyer. Check the actual caster's new effects instead.
    let new_raw_impacts = session
        .source_arena()
        .entities
        .iter()
        .filter(|row| {
            row.active
                && (row.class, row.model) == (10, 0)
                && row.source_id == flyer.owner_entity_index
                && !raw_impacts_before.contains(&row.index)
        })
        .map(|row| {
            (
                row.index,
                row.source_id,
                row.position,
                row.action,
                row.phase,
                row.life,
            )
        })
        .collect::<Vec<_>>();
    assert!(
        new_raw_impacts.is_empty(),
        "new impact rows={new_raw_impacts:?}, flyer={flyer:?}, new splashes={:?}, dispatch={:?}",
        session
            .source_arena()
            .entities
            .iter()
            .filter(|row| row.active
                && (row.class, row.model) == (10, 5)
                && !splash_slots_before.contains(&row.index))
            .map(|row| (
                row.index,
                row.source_id,
                row.position,
                row.action,
                row.phase,
                row.life
            ))
            .collect::<Vec<_>>(),
        session
            .dispatch_events()
            .iter()
            .filter(|event| matches!(
                event,
                Mc2DispatchEvent::Economy { .. } | Mc2DispatchEvent::Error { .. }
            ))
            .collect::<Vec<_>>()
    );
    let splash = session
        .source_arena()
        .entities
        .iter()
        .find(|row| {
            row.active
                && (row.class, row.model, row.action) == (10, 5, 5)
                && !splash_slots_before.contains(&row.index)
        })
        .expect("qualified type-0 water constructs the model-5 splash");
    assert_eq!(splash.source_id, session.state.entity_index);
    assert!(session.world_objects().map_chains().is_linked(splash.index));
    assert_eq!(
        (session.shared_spells().local_player().projectile_attempts,
         session.shared_spells().local_player().projectile_hits),
        before_accuracy,
        "source water splash does not reach sub_65780"
    );
    assert_eq!(session.completion_statistics().hit_accuracy_percent, 100);

    historical.step_outer_turn(PlayerCommand {
        opcode: 6, argument_1: 0, pitch: 127, flags: 0x40,
        ..PlayerCommand::default()
    }, 0);
    historical.step_outer_turn(PlayerCommand::default(), 0);
    historical.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        (historical.shared_spells().local_player().projectile_attempts,
         historical.shared_spells().local_player().projectile_hits),
        (before_accuracy.0 + 1, before_accuracy.1),
        "the actual historical writer counted this splash as a miss"
    );
    assert_eq!(historical.completion_statistics().hit_accuracy_percent, 0);

    let cast_events = &session.shared_spells().activation_events()[events_before..];
    assert!(cast_events.iter().any(|event| matches!(
        event,
        FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::FireballLaunch,
            entity_index,
            player_index: -1,
            sound_id: 9,
        } if *entity_index == session.state.entity_index
    )));
    assert!(cast_events.iter().all(|event| !matches!(
        event,
        FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::FireballImpact,
            entity_index,
            player_index: -1,
            sound_id: 3,
        } if *entity_index == flyer.source_entity_index
    )));

    // Water hides the flyer even if splash allocation fails; the normal next
    // prepass owns its unlink and slot reclamation.
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .fireball_projectiles()
            .iter()
            .all(|row| row.source_entity_index != flyer.source_entity_index)
    );
    assert!(
        !session
            .world_objects()
            .map_chains()
            .is_linked(flyer.source_entity_index)
    );
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_public_family0_fireball_reaches_authored_bee_mailbox() {
    let mut session = installed_level_two_session_with_gameplay();
    let baseline_hash = session.campaign_state_hash();
    // Fire the package's actual group-21 objective producer, then let the
    // authored Bee's 23 -> 18 -> 17 callbacks run normally.
    fire_level_two_model32_group(&mut session, 21);
    let bee_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("ordinary group-21 route materializes the authored Bee");
    let bee = drive_level_two_bee_to_action17_for_fireball(&mut session, bee_slot);
    assert_eq!(bee.action, 17);

    // The public Fireball is launched close enough for the source's
    // first non-delayed collision scan, while the player remains the
    // ordinary owner (entity 111). The Bee stays on its source callback;
    // the following callback consumes the mailbox.
    let player_position = Position {
        x: bee.position.x.wrapping_add(256),
        y: bee.position.y.wrapping_add(1024),
        z: bee.position.z.wrapping_add(1024),
    };
    session
        .set_entity_position(session.state.entity_index, player_position)
        .expect("Fireball launch position remains map-linked");
    session.state.yaw = 0;
    session.state.display_pitch = 0;
    session.state.effective_pitch = 0;
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    session.state.pitch_accumulator = 0;
    let impact_slots_before = session
        .entities()
        .iter()
        .filter(|row| row.class == 10 && row.model == 0)
        .map(|row| row.index)
        .collect::<BTreeSet<_>>();
    let mut launch_position = player_position;
    launch_position.x = launch_position.x.wrapping_sub(256);
    launch_position.z = launch_position.z.wrapping_add(session.state.entity_fov);
    let (_, fireball_pitch) =
        crate::combat::projectile::projectile_guidance_angles(launch_position, bee.position);
    let launch_auxiliary_byte = session
        .shared_spells()
        .players
        .iter()
        .find(|player| player.entity_index == session.state.entity_index)
        .and_then(PlayerSnapshot::type_str_164_auxiliary)
        .expect("local source A4 carrier")
        .byte_0x154_340;
    let launch_event_start = session.shared_spells().activation_events().len();
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 0,
            flags: 0x40,
            argument_8: fireball_pitch.cast_unsigned(),
            ..PlayerCommand::default()
        },
        0,
    );
    let projectile = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .find(|projectile| projectile.active)
        .copied()
        .expect("ordinary family-0 cast allocates a live Fireball row");
    assert_eq!(
        (
            projectile.source_class,
            projectile.source_model,
            projectile.action
        ),
        (9, 0, 0)
    );
    assert_eq!(projectile.owner_entity_index, session.state.entity_index);
    assert_eq!(projectile.holder_entity_index, 115);
    assert_eq!(projectile.source_subspell_index, 250);
    assert_eq!(projectile.source_mana, 20);
    assert_eq!(projectile.phase, projectile.source_entity_index as u8);
    assert_eq!(projectile.life, projectile.max_life);
    assert_eq!(projectile.control_flags, 0);
    assert_eq!(projectile.dword_0x10, i32::from(launch_auxiliary_byte));
    assert_eq!(
        session
            .shared_spells()
            .players
            .iter()
            .find(|player| player.entity_index == session.state.entity_index)
            .and_then(PlayerSnapshot::type_str_164_auxiliary)
            .expect("local source A4 carrier after launch")
            .byte_0x154_340,
        0,
        "sub_693F0 copies then clears the source A4 byte"
    );
    assert!(projectile.source_entity_index < projectile.holder_entity_index);
    assert!(
        session.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::FireballProjectile,
                ..
            } if *source_slot == projectile.source_entity_index
        )),
        "a lower-slot flyer is first visible on the following numeric pass"
    );
    let launch_events = &session.shared_spells().activation_events()[launch_event_start..];
    assert!(launch_events.iter().any(|event| matches!(
        event,
        FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::FireballLaunch,
            entity_index,
            player_index: -1,
            sound_id: 9,
        } if *entity_index == session.state.entity_index
    )));

    // A collision must not publish a caster target before its impact
    // allocation succeeds. Exercise that failure from the same public birth.
    let mut no_impact_capacity = session.clone();
    let owner_target_before = no_impact_capacity.entities()
        [usize::from(session.state.entity_index)]
        .source_word_96();
    let particles = no_impact_capacity.session.definition.presentation.particles.clone();
    {
        let live = &mut no_impact_capacity.session.state.live;
        live.arena.objects.exhaust_new_event_capacity_for_test();
        for row in &mut live.arena.entities {
            row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
        }
        let target_position = live.arena.objects.bee_creatures().iter()
            .find(|row| row.source_entity_index == bee_slot)
            .expect("the real Bee remains live in the allocation-failure branch")
            .position;
        let flyer = live.arena.objects.fireball_projectiles.iter_mut()
            .find(|row| row.source_entity_index == projectile.source_entity_index)
            .expect("the public flyer remains live before impact");
        flyer.position = target_position;
        flyer.actual_speed = 0;
        let failed = crate::native_world::effects::step_projectile(
            &mut live.arena,
            &mut live.terrain,
            &particles,
            projectile.source_entity_index,
            crate::native_world::source_target::Context::from_ordinary(&live.goats, &live.ordinary),
            &[],
            0,
            None,
        )
        .expect("the ordinary Fireball impact allocation may fail");
        assert_eq!(failed.collision_target, Some(bee_slot));
        assert!(failed.live && failed.impact_slot.is_none());
        assert_eq!(
            live.arena.entities[usize::from(session.state.entity_index)].source_word_96(),
            owner_target_before,
            "failed impact allocation must leave the caster target unchanged"
        );
    }
    let launch_rng = projectile.entity_rng;
    let (hit_projectile, impact) = (0..16)
        .find_map(|_| {
            session.step_outer_turn(PlayerCommand::default(), 0);
            let impact = session
                .entities()
                .iter()
                .find(|row| {
                    row.class == 10 && row.model == 0
                        && !impact_slots_before.contains(&row.index)
                        && row.source_id == session.state.entity_index
                        && row.source_word_96() == bee_slot
                })
                .cloned()?;
            let flyer = session
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|candidate| candidate.source_entity_index == projectile.source_entity_index)
                .copied()?;
            Some((flyer, impact))
        })
        .expect("ordinary flyer reaches the authored Bee and constructs its impact");
    assert!(!hit_projectile.active && hit_projectile.drawing_disabled);
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(hit_projectile.source_entity_index)
    );
    assert_eq!(
        hit_projectile.entity_rng, launch_rng,
        "the class-9 flyer never consumes the class-10 impact RNG tail"
    );
    assert_eq!(
        (impact.class, impact.model, impact.action),
        (10, 0, 0)
    );
    assert_eq!(
        (impact.source_id, impact.source_word_96()),
        (session.state.entity_index, bee_slot)
    );
    assert_eq!(impact.control_flags & 0x2, 0x2);
    assert_eq!(
        impact.source_word_2c(),
        i16::try_from(impact.entity_rng % 0x41).expect("impact RNG fits") - 32
    );
    let pending = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == bee_slot)
        .copied()
        .expect("target Bee remains live after mailbox write");
    assert_eq!(pending.pending_damage, 250);
    assert_eq!(
        session.entities()[usize::from(session.state.entity_index)].source_word_96(),
        bee_slot,
        "the real Fireball impact publishes the caster target consumed by allies"
    );
    assert_eq!(
        pending.pending_attacker_entity_index,
        session.state.entity_index
    );
    assert_eq!(pending.damage_attacker_entity_index, 0);
    assert!(
        session
            .shared_spells()
            .activation_events()
            .iter()
            .any(|event| {
                matches!(
                    event,
                    FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::FireballImpact,
                        entity_index,
                        player_index: -1,
                        sound_id: 3,
                    } if *entity_index == impact.index
                )
            })
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let consumed = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == bee_slot)
        .copied()
        .expect("target Bee remains addressable after mailbox consumption");
    assert_eq!(consumed.life, pending.life - 250);
    assert_eq!(consumed.pending_damage, 250);
    assert_eq!(consumed.pending_attacker_entity_index, 0);
    assert_eq!(
        consumed.damage_attacker_entity_index,
        session.state.entity_index
    );
    assert_eq!(consumed.kill_credit_entity_index, 0);
    assert_eq!(consumed.action, 18);
    assert_eq!(
        consumed.target_entity_index,
        Some(session.state.entity_index)
    );
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Economy {
            source_slot,
            event: EconomyEvent::DamageApplied {
                target_entity_index,
                attacker_entity_index,
                damage: 250,
                lethal: false,
            },
            ..
        } if *source_slot == bee_slot
            && *target_entity_index == bee_slot
            && *attacker_entity_index == session.state.entity_index
    )));

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert!(session.world_objects().fireball_projectiles().is_empty());
    assert!(session.world_objects().model17_spawned_children().is_empty());
}

fn drive_level_two_bee_to_action17_for_fireball(
    session: &mut Mc2Simulation,
    bee_slot: u16,
) -> BeeCreatureRuntime {
    for _ in 0..160 {
        let bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == bee_slot)
            .copied()
            .expect("production Bee remains during Fireball qualification");
        if bee.action == 17 {
            return bee;
        }
        assert!(
            !matches!(bee.action, 20 | 21),
            "Bee reached death before hit"
        );
        let player_position = if bee.action == 23 {
            let mut position = bee.position;
            crate::move_entity(&mut position, bee.yaw, 0, 1_000);
            position.z = bee.position.z;
            position
        } else {
            // Keep the real player row valid but outside both the action-18
            // awareness threshold and the next action-17 scan while the
            // source cursor lets the Bee return to its firing state. This is
            // public flight positioning, not a mutation of the Bee row.
            Position {
                x: bee.position.x.wrapping_add(20_000),
                y: bee.position.y.wrapping_add(20_000),
                z: bee.position.z,
            }
        };
        session
            .set_entity_position(session.state.entity_index, player_position)
            .expect("local player remains map-linked while qualifying Fireball");
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == bee_slot)
        .copied();
    panic!("production Bee did not return to action 17 for Fireball: {bee:?}");
}

fn cast_level_two_family0_fireball_at_bee(
    session: &mut Mc2Simulation,
    bee_slot: u16,
) -> BeeCreatureRuntime {
    let bee = drive_level_two_bee_to_action17_for_fireball(session, bee_slot);
    let expected_life = bee.life.wrapping_sub(250);
    // Reuse the qualified single-shot route's exact source launch carrier:
    // both hand directions move 256 units left at yaw zero, then the first
    // flyer callback covers the remaining 384-unit Y separation inside the
    // strict Fireball/Bee collision volumes.
    let player_position = Position {
        x: bee.position.x.wrapping_add(256),
        y: bee.position.y.wrapping_add(384),
        z: bee.position.z.wrapping_sub(session.state.entity_fov),
    };
    session
        .set_entity_position(session.state.entity_index, player_position)
        .expect("Fireball launch position remains map-linked");
    session.state.yaw = 0;
    session.state.display_pitch = 0;
    session.state.effective_pitch = 0;
    session.state.roll_accumulator = 0;
    session.state.pitch_accumulator = 0;
    session.state.roll_delta = 0;
    session.state.pitch_delta = 0;
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    session.state.strafe_speed = 0;
    session.state.recoil_speed = 0;
    session.state.impulse_x = 0;
    session.state.impulse_y = 0;
    session.state.impulse_z = 0;
    let previous_projectile_generations = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .map(|projectile| {
            (
                projectile.source_entity_index,
                session
                    .world_objects()
                    .slot_generation(projectile.source_entity_index),
            )
        })
        .collect::<Vec<_>>();
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 0,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let _projectile = session
        .world_objects()
        .fireball_projectiles()
        .iter()
        .find(|projectile| {
            let previous_generation = previous_projectile_generations
                .iter()
                .find_map(|(source_slot, generation)| {
                    (*source_slot == projectile.source_entity_index).then_some(*generation)
                })
                .unwrap_or_default();
            session
                .world_objects()
                .slot_generation(projectile.source_entity_index)
                > previous_generation
        })
        .copied()
        .expect("ordinary family-0 cast allocates a fresh Fireball generation");
    let player_entity_index = session.state.entity_index;
    let mut consumed = None;
    for _pass in 0..=16 {
        let current = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee_slot)
            .copied()
            .expect("Fireball leaves the target Bee addressable after collision");
        if current.life == expected_life
            && current.pending_damage == 250
            && current.pending_attacker_entity_index == 0
            && current.damage_attacker_entity_index == player_entity_index
            && matches!(current.action, 18 | 20)
        {
            consumed = Some(current);
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let consumed = consumed.unwrap_or_else(|| {
        let bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee_slot)
            .copied();
        panic!("Fireball mailbox missing: expected_life={expected_life}, bee={bee:?}");
    });
    assert_eq!(consumed.pending_damage, 250);
    assert_eq!(consumed.pending_attacker_entity_index, 0);
    assert_eq!(consumed.damage_attacker_entity_index, player_entity_index);
    consumed
}

#[test]
fn level_two_public_fireball_lethal_bee_waits_for_phase_zero_and_credits_kill() {
    fn observe_burst(
        session: &Mc2Simulation,
        bee_slot: u16,
        handle: &mut Option<crate::campaign::source_arena::SourceEntityHandle>,
        saw_dispatched_expiry: &mut bool,
    ) {
        if handle.is_none()
            && let Some(slot) = session.world_objects().events().iter().find_map(|event| match event {
                EconomyEvent::DeathBurstSpawned {
                    source_entity_index,
                    parent_entity_index,
                    ..
                } if *parent_entity_index == bee_slot => Some(*source_entity_index),
                _ => None,
            })
        {
            let row = &session.source_arena().entities[usize::from(slot)];
            assert_eq!((row.class, row.model, row.action), (10, 1, 1));
            *handle = Some(session.source_arena().handle(slot).unwrap());
        }
        if let Some(burst) = *handle {
            *saw_dispatched_expiry |= session.dispatch_events().iter().any(|event| matches!(
                event,
                Mc2DispatchEvent::Economy {
                    source_slot,
                    event: EconomyEvent::DeathBurstExpired {
                        source_entity_index,
                        parent_entity_index,
                    },
                    ..
                } if *source_slot == burst.source_slot
                    && *source_entity_index == burst.source_slot
                    && *parent_entity_index == bee_slot
            ));
        }
    }

    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    session
        .runtime
        .set_objective_text_selector(LEVEL2_BEE_OBJECTIVE_STAGE_INDEX);
    fire_level_two_model32_group(&mut session, 21);
    let bee_slot = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .map(|bee| bee.source_entity_index)
        .expect("ordinary reset group-21 route materializes row 229");

    // This gate owns the public lethal mailbox and death tail, not repeated
    // action-18 disengagement. Stage only the real row's life at the lethal
    // threshold; its action, phase, RNG, target and scheduler route remain
    // production-owned through the one genuine public Fireball below.
    session
        .fixture_world_objects_mut()
        .bee_creatures
        .iter_mut()
        .find(|bee| bee.source_entity_index == bee_slot)
        .expect("ordinary row 229 Bee remains live before the lethal shot")
        .life = 0;
    let lethal = cast_level_two_family0_fireball_at_bee(&mut session, bee_slot);
    assert_eq!(lethal.action, 20);
    assert_eq!(lethal.life, -250);
    assert_eq!(lethal.pending_damage, 250);
    assert_eq!(lethal.pending_attacker_entity_index, 0);
    assert_eq!(
        lethal.damage_attacker_entity_index,
        session.state.entity_index
    );
    assert_eq!(lethal.kill_credit_entity_index, session.state.entity_index);

    session.step_outer_turn(PlayerCommand::default(), 0);
    let pre_kill = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.source_entity_index == bee_slot)
        .copied()
        .expect("action-21 Bee remains before phase-gated kill");
    assert_eq!(pre_kill.action, 21);
    assert!(pre_kill.active);
    assert!(pre_kill.drawing_enabled);
    assert_eq!(
        session
            .world_objects()
            .authored_bee_kill_census(session.state.entity_index),
        1
    );
    assert_ne!(pre_kill.source_byte_3e & 7, 0);
    let output_counts = |session: &Mc2Simulation| {
        (
            session
                .world_objects()
                .events()
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        EconomyEvent::ManaSphereSpawned { source_entity_index, .. }
                            if *source_entity_index == bee_slot
                    )
                })
                .count(),
            session
                .world_objects()
                .events()
                .iter()
                .filter(|event| {
                    matches!(
                        event,
                        EconomyEvent::DeathBurstSpawned { parent_entity_index, .. }
                            if *parent_entity_index == bee_slot
                    )
                })
                .count(),
        )
    };
    assert_eq!(output_counts(&session), (0, 0));
    let mut phase_zero_callback_seen = false;
    let mut reached_reclaim = false;
    let mut burst_handle = None;
    let mut saw_dispatched_expiry = false;
    for _ in 0..10 {
        let before = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == bee_slot)
            .copied();
        let before_counts = output_counts(&session);
        session.step_outer_turn(PlayerCommand::default(), 0);
        observe_burst(
            &session,
            bee_slot,
            &mut burst_handle,
            &mut saw_dispatched_expiry,
        );
        let after = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == bee_slot)
            .copied();
        let Some(after) = after else {
            assert!(phase_zero_callback_seen);
            reached_reclaim = true;
            break;
        };
        let after_counts = output_counts(&session);
        if before
            .expect("Bee remains until the following reclaim boundary")
            .source_byte_3e
            & 7
            == 0
        {
            phase_zero_callback_seen = true;
            assert!(
                after.active,
                "drawing disable retains the source class until following-pass reclaim"
            );
            assert_eq!(
                after.life, pre_kill.life,
                "KillEntity does not rewrite the lethal life value"
            );
            assert!(session.world_objects().map_chains.is_linked(bee_slot));
            assert!(!after.drawing_enabled);
            assert_eq!(after_counts, (1, 1));
            assert_eq!(
                session.runtime().objectives[0].stage_selectors[LEVEL2_BEE_OBJECTIVE_STAGE_INDEX],
                1,
                "the hide pass still uses its frozen pass-start model-2 census"
            );
        } else {
            assert!(after.active);
            assert!(after.drawing_enabled);
            assert_eq!(after_counts, before_counts);
        }
    }
    assert!(reached_reclaim, "phase-zero Bee callback reclaims the row");
    assert!(phase_zero_callback_seen);
    assert_eq!(
        session
            .world_objects()
            .authored_bee_kill_census(session.state.entity_index),
        1
    );
    assert_eq!(
        session.runtime().objectives[0].stage_selectors[LEVEL2_BEE_OBJECTIVE_STAGE_INDEX],
        1,
        "the two surviving group-21 Bees keep the extinction objective open"
    );
    assert_eq!(
        session
            .world_objects()
            .bee_creatures()
            .iter()
            .filter_map(BeeCreatureRuntime::authored_index)
            .collect::<Vec<_>>(),
        vec![230, 231]
    );
    assert_eq!(output_counts(&session), (1, 1));

    let burst = burst_handle.expect("real Bee death created a raw burst generation");
    for _ in 0..8 {
        if saw_dispatched_expiry && session.source_arena().resolve(burst).is_none() {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        observe_burst(
            &session,
            bee_slot,
            &mut burst_handle,
            &mut saw_dispatched_expiry,
        );
    }
    assert!(
        saw_dispatched_expiry,
        "the actual burst expiry reaches the source-pass event consumer"
    );
    assert!(
        session.source_arena().resolve(burst).is_none(),
        "the next source boundary reclaims the original burst generation"
    );

    // Stage possession of the actual public-Fireball death sphere, then let
    // an ordinary stage-one Castle source visit collect it. This isolates the
    // Castle consumer; it does not pretend to exercise a Possession cast.
    let reward_slot = session
        .world_objects()
        .events()
        .iter()
        .find_map(|event| match event {
            EconomyEvent::ManaSphereSpawned {
                sphere_id,
                source_entity_index,
                ..
            } if *source_entity_index == bee_slot => u16::try_from(*sphere_id).ok(),
            _ => None,
        })
        .expect("the real Bee death published its sphere slot");
    let reward = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.active && sphere.source_entity_index == reward_slot)
        .copied()
        .expect("the public Fireball reward remains live for collection");
    let player = session.state.entity_index;
    assert!(session.fixture_world_objects_mut().claim_mana_sphere(reward_slot, player));
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(reward.position, player)
        .expect("the focused consumer setup constructs a stage-one Castle");
    for _ in 0..4 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.world_objects().events().iter().any(|event| {
            matches!(event, EconomyEvent::ManaSphereCollected {
                sphere_id, carrier_id, mana,
            } if *sphere_id == reward.id && *carrier_id == u32::from(castle_slot)
                && *mana == reward.mana)
        }) {
            break;
        }
    }
    assert!(
        session.world_objects().events().iter().any(|event| {
            matches!(event, EconomyEvent::ManaSphereCollected {
            sphere_id, carrier_id, mana,
        } if *sphere_id == reward.id && *carrier_id == u32::from(castle_slot)
            && *mana == reward.mana)
        }),
        "the scheduled Castle consumes the actual Fireball death reward"
    );
    assert!(
        session
            .world_objects()
            .castle_for_owner(player)
            .is_some_and(|castle| {
                castle.source_entity_index == castle_slot && castle.mana >= reward.mana
            })
    );
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(
        session
            .world_objects()
            .authored_bee_kill_census(session.state.entity_index),
        0
    );
}

#[test]
fn level_two_family0_fireball_rejects_invalid_producer_admission_and_capacity() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 session");
    session.select_campaign_entry_stage();

    // A public family-0 opcode without the source cast flag is a closed
    // no-op: the holder is not armed and no dynamic row or event is
    // published.
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 0,
            flags: 0,
            ..PlayerCommand::default()
        },
        0,
    );
    assert!(session.world_objects().fireball_projectiles().is_empty());
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::FireballProjectile,
            ..
        }
    )));
    session.reset();

    let source_rng_before = session.world_objects().source_rng.clone();
    let free_slots_before = session.world_objects().slots.free_slots.clone();
    macro_rules! assert_no_launch {
        () => {
            assert!(session.world_objects().fireball_projectiles().is_empty());
            assert_eq!(session.world_objects().source_rng, source_rng_before);
            assert_eq!(session.world_objects().slots.free_slots, free_slots_before);
            assert!(
                session
                    .shared_spells()
                    .activation_events()
                    .iter()
                    .all(|event| !matches!(
                        event,
                        FlightEvent::PrepareSound {
                            audio_site: crate::MissionAudioSite::FireballLaunch,
                            ..
                        }
                    ))
            );
        };
    }

    // The producer is keyed by the acquired holder's exact class/family
    // and supported tier. Wrong family, an unsupported tier, or an absent
    // holder cannot borrow a neighboring route.
    session
        .fixture_shared_spells_mut()
        .dynamic_pickups
        .retain(|holder| holder.index != 115);
    assert!(
        session
            .step_fireball_holder_source_slot(115)
            .is_none()
    );
    assert_no_launch!();
    session.reset();

    {
        let mut shared_view = session.fixture_shared_spells_mut();
        let holder = shared_view
            .dynamic_pickups
            .iter_mut()
            .find(|holder| holder.index == 115)
            .expect("materialized family-0 holder");
        holder.model = POSSESSION_SPELL_FAMILY;
        holder.active_value = holder.activation_value.cast_signed();
        holder.record[40] = POSSESSION_SPELL_FAMILY;
        holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
    }
    assert!(
        session
            .step_fireball_holder_source_slot(115)
            .is_none()
    );
    assert_no_launch!();
    session.reset();

    {
        let mut shared_view = session.fixture_shared_spells_mut();
        let holder = shared_view
            .dynamic_pickups
            .iter_mut()
            .find(|holder| holder.index == 115)
            .expect("materialized family-0 holder");
        holder.level_gate = 3;
        holder.active_value = holder.activation_value.cast_signed();
        holder.record[74] = 3;
        holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
    }
    assert!(
        session
            .step_fireball_holder_source_slot(115)
            .is_none()
    );
    assert_no_launch!();
    session.reset();

    // Fresh Fireball admission requires the source max-mana threshold;
    // failure consumes only the source holder countdown, never an arena
    // slot, NewEvent RNG draw, or launch sound.
    {
        let mut shared = session.fixture_shared_spells_mut();
        let max_mana = {
            let holder = shared
                .dynamic_pickups
                .iter_mut()
                .find(|holder| holder.index == 115)
                .expect("materialized family-0 holder");
            holder.active_value = holder.activation_value.cast_signed();
            holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
            holder.max_mana
        };
        shared.player_entity.mana = max_mana - 1;
        let mana = shared.player_entity.mana;
        shared.player_entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
    }
    // The holder reads the current fixed parent, not its shared projection.
    let player = session.state.entity_index;
    let mana = session.shared_spells().player_entity.mana;
    session.arena.entities[usize::from(player)].set_mana(mana);
    assert!(
        session
            .step_fireball_holder_source_slot(115)
            .is_none()
    );
    assert_no_launch!();
    assert_eq!(
        session
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|holder| holder.index == 115)
            .expect("family-0 holder remains after failed gate")
            .active_value,
        0
    );
    session.reset();

    // Exhausting the ordinary free stack and disabling every existing
    // replaceable carrier makes NewEvent fail before it consumes its RNG
    // or publishes a partial Fireball row.
    let mut exhausted = session.world_objects().clone();
    exhausted.slots.free_slots.clear();
    for row in &mut exhausted.castle_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.spheres {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.death_bursts {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model1 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model59_smoke_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model5_water_splashes {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model13 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model6 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model13_spawned_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model17_spawned_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model76_tail_spawns {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    let before_exhaustion = exhausted.clone();
    assert!(
        exhausted
            .spawn_fireball_projectile_with_payload(
                economy::fireball::FireballProjectileLaunchPayload {
                    origin: FireballProjectileOrigin::PlayerSpell,
                    position: Position::default(),
                    yaw: 0,
                    pitch: 0,
                    axis_position: Position::default(),
                    source_id_entity_index: 111,
                    holder_entity_index: 115,
                    source_subspell_index: 250,
                    source_mana: 20,
                    source_dword_0x10: 0,
                    target_source_entity_index: 0,
                    target_class: 0,
                    target_model: 0,
                },
                0,
            )
            .is_none()
    );
    assert_eq!(exhausted, before_exhaustion);
}

#[test]
fn level_two_wyvern_projectile_filters_collision_by_target_class_and_model() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::LEVEL2,
    )
    .expect("qualified semantic Level 2 campaign");
    let session = campaign.simulation_mut();
    session.select_campaign_entry_stage();
    fire_level_two_model32_group(session, 21);
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .copied()
        .expect("ordinary authored Bee collision target");
    let owner = session.state.entity_index;
    let terrain = session.canonical_terrain();
    for (class, model, matches) in [
        (5, 2, true),
        (3, 0, false),
        (5, 1, false),
        (u8::MAX, 0, true),
        (5, u8::MAX, true),
    ] {
        let mut economy = session.world_objects().clone();
        let slot = economy
            .spawn_fireball_projectile_with_payload(
                economy::fireball::FireballProjectileLaunchPayload {
                    origin: FireballProjectileOrigin::Wyvern,
                    position: bee.position,
                    yaw: 0,
                    pitch: 0,
                    axis_position: bee.position,
                    source_id_entity_index: owner,
                    holder_entity_index: 0,
                    source_subspell_index: 1600,
                    source_mana: 50_000,
                    source_dword_0x10: 0,
                    target_source_entity_index: 0,
                    target_class: class,
                    target_model: model,
                },
                0,
            )
            .expect("real shared flyer allocation");
        economy
            .fireball_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == slot)
            .unwrap()
            .actual_speed = 0;
        let step = economy.advance_fireball_projectile_slot(slot, terrain, &[], true);
        let retained = economy
            .fireball_projectiles
            .iter()
            .find(|projectile| projectile.source_entity_index == slot)
            .unwrap();
        assert!(retained.acquisition_attempted);
        assert_eq!(
            retained.target_source_entity_index != 0,
            matches,
            "unbound selector acquisition {class}/{model}"
        );
        assert_eq!(
            step.direct_hit_owner,
            matches.then_some(owner),
            "selectors {class}/{model}"
        );
        assert_eq!(
            step.pending_birth.is_some(),
            matches,
            "selectors {class}/{model}"
        );
    }
}

#[test]
fn level_two_fireball_collision_constructs_distinct_one_shot_impact() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::LEVEL2,
    )
    .expect("qualified semantic Level 2 campaign");
    let session = campaign.simulation_mut();
    session.select_campaign_entry_stage();
    // This is the focused callback split check. The separate production test
    // below owns the public holder -> flyer -> impact proof; here a real
    // package-authored Bee constructor supplies the collision carrier.
    fire_level_two_model32_group(session, 21);
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(229))
        .copied()
        .expect("authored Day Bee row 229");
    assert_eq!(bee.action, 23, "package Bee retains its constructor action");
    let bee_slot = bee.source_entity_index;
    let qualified_economy = session.world_objects().clone();
    let terrain = session.canonical_terrain().clone();
    let mut economy = qualified_economy;
    let source_slot = economy
        .spawn_fireball_projectile_with_payload(
            economy::fireball::FireballProjectileLaunchPayload {
                origin: FireballProjectileOrigin::PlayerSpell,
                position: bee.position,
                yaw: 0,
                pitch: 0,
                axis_position: bee.position,
                source_id_entity_index: session.state.entity_index,
                holder_entity_index: 115,
                source_subspell_index: 250,
                source_mana: 20,
                source_dword_0x10: 0,
                target_source_entity_index: 0,
                target_class: 0,
                target_model: 0,
            },
            0,
        )
        .expect("qualified Fireball has an arena slot");
    let projectile_rng = economy.source_rng[&source_slot];
    economy
        .fireball_projectiles
        .iter_mut()
        .find(|projectile| projectile.source_entity_index == source_slot)
        .expect("new Fireball row")
        .actual_speed = 0;

    // `sub_65C20` hides the class-9 flyer only after the distinct class-10
    // constructor succeeds. Exhaust the real shared arena at the collision
    // boundary, then make one slot available and prove the same flyer retries.
    let retry_slot = *economy
        .slots.free_slots
        .last()
        .expect("qualified economy retains a free retry slot");
    let mut exhausted = economy.clone();
    exhausted.slots.free_slots.clear();
    for row in &mut exhausted.castle_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.spheres {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.death_bursts {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model1 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model59_smoke_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model5_water_splashes {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model13 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.authored_model6 {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model13_spawned_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model17_spawned_children {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for row in &mut exhausted.model76_tail_spawns {
        row.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    let impacts_before_failure = exhausted.model17_spawned_children.len();
    let failed = exhausted.step_fireball_projectile_slot(source_slot, &terrain, &[]);
    assert!(failed.live && failed.impact_slot.is_none());
    let retained = exhausted
        .fireball_projectiles
        .iter()
        .find(|projectile| projectile.source_entity_index == source_slot)
        .copied()
        .expect("failed impact allocation retains the flyer");
    assert!(retained.active && !retained.drawing_disabled);
    assert_eq!(retained.entity_rng, projectile_rng);
    assert!(exhausted.map_chains.is_linked(source_slot));
    assert_eq!(
        exhausted.model17_spawned_children.len(),
        impacts_before_failure
    );
    assert_eq!(
        exhausted
            .bee_creatures
            .iter()
            .find(|target| target.source_entity_index == bee_slot)
            .expect("target Bee after failed allocation")
            .pending_damage,
        0
    );
    exhausted.slots.free_slots.push(retry_slot);
    let retried = exhausted.step_fireball_projectile_slot(source_slot, &terrain, &[]);
    assert!(!retried.live && retried.impact_slot.is_some());
    let retained = exhausted
        .fireball_projectiles
        .iter()
        .find(|projectile| projectile.source_entity_index == source_slot)
        .expect("successful retry remains reserved until cleanup");
    assert!(!retained.active && retained.drawing_disabled);

    let flyer_step = economy.step_fireball_projectile_slot(source_slot, &terrain, &[]);
    let impact_slot = flyer_step
        .impact_slot
        .expect("Bee collision constructs a distinct class-10 impact");
    let flyer = economy
        .fireball_projectiles
        .iter()
        .find(|projectile| projectile.source_entity_index == source_slot)
        .expect("hidden flyer remains reserved until source cleanup");
    assert!(!flyer.active && flyer.drawing_disabled);
    assert_eq!(flyer.entity_rng, projectile_rng);
    assert_eq!(
        economy
            .bee_creatures
            .iter()
            .find(|target| target.source_entity_index == bee_slot)
            .expect("target Bee before impact callback")
            .pending_damage,
        0,
        "the class-9 flyer never owns the damage mailbox"
    );

    let impact_before = economy
        .model17_spawned_children
        .iter()
        .find(|impact| impact.source_entity_index == impact_slot)
        .copied()
        .expect("class-10/model-0 impact row");
    assert_eq!(
        (
            impact_before.source_class,
            impact_before.model,
            impact_before.action
        ),
        (10, 0, 0)
    );
    let impact_step = economy.step_model17_spawned_child_slot(impact_slot, &terrain);
    assert!(impact_step.first_impact && impact_step.damage_pulse);
    assert!(economy.submit_authored_bee_damage(
        bee_slot,
        i32::from(impact_step.payload),
        impact_step.owner_entity_index,
    ));
    let impact_after = economy
        .model17_spawned_children
        .iter()
        .find(|impact| impact.source_entity_index == impact_slot)
        .copied()
        .expect("impact remains for its short lifetime");
    assert_ne!(
        impact_after.entity_rng, impact_before.entity_rng,
        "the distinct impact, never the flyer, owns the mandatory RNG tail"
    );
    assert_eq!(
        impact_after.source_word_2c,
        i16::try_from(impact_after.entity_rng % 65).expect("displacement fits") - 32
    );
    assert_eq!(
        economy
            .bee_creatures
            .iter()
            .find(|target| target.source_entity_index == bee_slot)
            .expect("target Bee after impact callback")
            .pending_damage,
        250
    );
    let duplicate = economy.step_model17_spawned_child_slot(impact_slot, &terrain);
    assert!(!duplicate.first_impact && !duplicate.damage_pulse);
    assert_eq!(
        economy
            .model17_spawned_children
            .iter()
            .find(|impact| impact.source_entity_index == impact_slot)
            .expect("impact after duplicate callback")
            .entity_rng,
        impact_after.entity_rng
    );
    assert!(!economy.submit_authored_bee_damage(bee_slot, 1, 0));
    assert!(!economy.submit_authored_bee_damage(999, 1, session.state.entity_index));
    assert!(!economy.submit_authored_bee_damage(bee_slot, 0, session.state.entity_index));
    assert_eq!(
        economy
            .bee_creatures
            .iter()
            .find(|target| target.source_entity_index == bee_slot)
            .expect("target Bee after invalid mailbox writes")
            .pending_damage,
        250
    );

    let mut tail_visits = 0;
    while economy
        .model17_spawned_children
        .iter()
        .any(|impact| impact.source_entity_index == impact_slot && impact.active)
    {
        let tail = economy.step_model17_spawned_child_slot(impact_slot, &terrain);
        assert!(!tail.first_impact && !tail.damage_pulse);
        tail_visits += 1;
        assert!(tail_visits <= 8, "the source impact tail is bounded");
    }
    assert_eq!(tail_visits, 8, "life 6 reaches the source -2 sentinel");
    economy.reclaim_inactive_slots();
    assert!(
        economy
            .model17_spawned_children
            .iter()
            .all(|impact| impact.source_entity_index != impact_slot),
        "the following source boundary reclaims the expired impact"
    );
}

#[test]
fn cf10_unknown_reached_selector_rolls_back_outer_turn_before_later_callbacks() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/settlement-20261105-integration/owner-closed-v6/level1");
    let mut campaign = crate::campaign::CampaignSession::open(
        &package, crate::campaign::spec::CampaignSelection::LEVEL1,
    ).expect("qualified Level 1 campaign");
    let session = campaign.simulation_mut();
    let house_slot = session.ordinary().houses().iter()
        .find(|house| house.active && house.action == 52)
        .expect("live semantic House").entity_index;
    session.fixture_ordinary_mut().house_mut(house_slot).unwrap().action = u8::MAX;

    let hash_before = session.campaign_state_hash();
    let rng_before = session.cf07_rng_observation();
    let journal_before = session.effect_journal().receipt();
    let evidence = session.step_outer_turn(PlayerCommand::default(), 0);

    assert_eq!(session.dispatch_events().len(), 1);
    assert!(matches!(
        &session.dispatch_events()[0],
        Mc2DispatchEvent::Error {
            source_slot,
            message,
            ..
        } if *source_slot == house_slot
            && message.contains("unregistered UpdateEntities selector 10:255")
    ));
    assert!(evidence.is_empty());
    assert_eq!(session.campaign_state_hash(), hash_before);
    assert_eq!(session.cf07_rng_observation(), rng_before);
    assert_eq!(session.effect_journal().receipt(), journal_before);
}
