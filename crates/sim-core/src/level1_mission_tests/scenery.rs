#[test]
fn checkpoint_emitters_and_model_thirteen_smoke_follow_source_rng_and_lifecycle() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let constructor_global_rng = mission.global_rng;
    mission.activate_group(4);

    let emitter = mission
        .actors()
        .iter()
        .find(|actor| {
            actor.kind == Level1ActorKind::CheckpointSmokeEmitter && actor.authored_index == 138
        })
        .copied()
        .unwrap();
    let constructor_rng_1 = next_rng16(
        emitter
            .source_entity_index
            .wrapping_add(constructor_global_rng as u16),
    );
    let constructor_rng_2 = next_rng16(constructor_rng_1);
    assert_eq!(
        (
            emitter.class,
            emitter.model,
            emitter.action,
            emitter.max_life,
            emitter.life,
            emitter.actual_speed,
            emitter.entity_rng,
            emitter.visible,
        ),
        (
            CHECKPOINT_EMITTER_CLASS,
            CHECKPOINT_EMITTER_MODEL,
            CHECKPOINT_EMITTER_ACTION,
            i32::from(constructor_rng_1 % 100) + CHECKPOINT_EMITTER_MIN_LIFE,
            i32::from(constructor_rng_1 % 100) + CHECKPOINT_EMITTER_MIN_LIFE,
            i16::try_from(constructor_rng_2 % 17).unwrap(),
            constructor_rng_2,
            false,
        )
    );

    let player = FlightState {
        entity_index: 152,
        ..FlightState::default()
    };
    mission.begin_source_turn();
    let global_before_emission = mission.global_rng;
    mission.clear_global_rng_trace();
    let mut exhausted = mission.clone();
    exhausted.arena.pool.free_stack.clear();
    exhausted.arena.pool.replaceable_stack.clear();
    exhausted.arena.pool.raw_replaceable_cursor = -2;
    exhausted.dispatch_source_slot(
        &FlatWorld,
        &player,
        emitter.source_entity_index,
        false,
        false,
        None,
    );
    assert!(exhausted.impacts().is_empty());
    assert!(
        matches!(
            exhausted.global_rng_trace(),
            [GlobalRngTraceEntry {
                source_slot,
                site: GlobalRngSite::CheckpointSmoke,
                before,
                after,
                ..
            }] if *source_slot == emitter.source_entity_index
                && *before == global_before_emission
                && *after == next_rng32(global_before_emission)
        ),
        "{:?}",
        exhausted.global_rng_trace()
    );
    mission.dispatch_source_slot(
        &FlatWorld,
        &player,
        emitter.source_entity_index,
        false,
        false,
        None,
    );
    assert!(
        matches!(
            mission.global_rng_trace(),
            [GlobalRngTraceEntry {
                source_slot,
                site: GlobalRngSite::CheckpointSmoke,
                before,
                after,
                ..
            }] if *source_slot == emitter.source_entity_index
                && *before == global_before_emission
                && *after == next_rng32(global_before_emission)
        ),
        "{:?}",
        mission.global_rng_trace()
    );

    let emitted = mission
        .impacts()
        .iter()
        .find(|impact| impact.model == CHECKPOINT_SMOKE_MODEL)
        .copied()
        .unwrap();
    let parent_rng_3 = next_rng16(constructor_rng_2);
    let parent_rng_4 = next_rng16(parent_rng_3);
    let parent_rng_5 = next_rng16(parent_rng_4);
    let emission_global_rng = next_rng32(global_before_emission);
    let child_rng = next_rng16(
        emitted
            .source_entity_index
            .wrapping_add(emission_global_rng as u16),
    );
    assert_eq!(
        emitted.position,
        Position {
            x: emitter.position.x.wrapping_add(parent_rng_3 % 160),
            y: emitter.position.y.wrapping_add(parent_rng_4 % 160),
            z: emitter.position.z,
        }
    );
    assert_eq!(emitted.life_ticks, CHECKPOINT_SMOKE_LIFE);
    assert_eq!(
        emitted.vertical_velocity,
        i16::try_from(child_rng % 53 + 51).unwrap()
            + emitter.actual_speed
            + i16::try_from(parent_rng_5 % 77).unwrap()
    );
    assert_eq!(
        emitted.animation_frame,
        u8::try_from(CHECKPOINT_SMOKE_FIRST_RENDER_INDEX).unwrap()
    );

    let emitted_start = emitted;
    mission.dispatch_source_slot(
        &FlatWorld,
        &player,
        emitted.source_entity_index,
        false,
        false,
        None,
    );
    let first_update = mission
        .impacts()
        .iter()
        .find(|impact| impact.id == emitted.id)
        .copied()
        .unwrap();
    let expected_vertical_speed = emitted_start
        .vertical_velocity
        .wrapping_sub(4)
        .clamp(64, 128);
    let mut expected_position = emitted_start.position;
    expected_position.z = expected_position.z.wrapping_add(expected_vertical_speed);
    move_entity(&mut expected_position, 0, 0, 30);
    assert_eq!(
        (
            first_update.position,
            first_update.vertical_velocity,
            first_update.life_ticks,
            first_update.external_target_entity_index,
            first_update.animation_frame,
        ),
        (
            expected_position,
            expected_vertical_speed,
            31,
            1,
            u8::try_from(CHECKPOINT_SMOKE_FIRST_RENDER_INDEX).unwrap(),
        )
    );

    for _ in 0..33 {
        mission.dispatch_source_slot(
            &FlatWorld,
            &player,
            emitted.source_entity_index,
            false,
            false,
            None,
        );
    }
    let finished = mission
        .impacts()
        .iter()
        .find(|impact| impact.id == emitted.id)
        .copied()
        .unwrap();
    assert!(!finished.active);
    assert_eq!(
        finished.animation_frame,
        u8::try_from(CHECKPOINT_SMOKE_FIRST_RENDER_INDEX).unwrap()
    );
}

#[test]
fn group_one_trees_preserve_constructor_rng_jitter_life_and_render_variant() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let dormant = mission
        .actors()
        .iter()
        .filter(|actor| actor.kind == Level1ActorKind::Tree)
        .map(|actor| (actor.authored_index, actor.position))
        .collect::<std::collections::BTreeMap<_, _>>();
    let constructor_global_rng = mission.global_rng;

    mission.activate_group(1);
    let trees = mission
        .actors()
        .iter()
        .filter(|actor| actor.kind == Level1ActorKind::Tree)
        .collect::<Vec<_>>();
    assert_eq!(trees.len(), 18);
    for tree in trees {
        assert!(tree.active);
        assert_eq!(
            (tree.class, tree.model, tree.action),
            (TREE_CLASS, TREE_MODEL, TREE_LIVE_ACTION)
        );
        assert_eq!((tree.max_life, tree.life), (TREE_LIFE, TREE_LIFE));
        assert_eq!(tree.state_value, i32::from(tree.source_entity_index % 11));
        let mut rng = next_rng16(
            tree.source_entity_index
                .wrapping_add(constructor_global_rng as u16),
        );
        let _discarded_life = rng % TREE_DISCARDED_LIFE_RANGE;
        rng = next_rng16(rng);
        let jitter_x = i16::try_from(rng & 0x3f).unwrap() - 32;
        rng = next_rng16(rng);
        let jitter_y = i16::try_from(rng & 0x3f).unwrap() - 32;
        rng = next_rng16(rng);
        let center = dormant[&tree.authored_index];
        assert_eq!(tree.position.x, center.x.wrapping_add_signed(jitter_x));
        assert_eq!(tree.position.y, center.y.wrapping_add_signed(jitter_y));
        assert_eq!(tree.entity_rng, rng);
        let expected = if rng & 1 == 0 {
            (
                Some(TREE_RENDER_INDEX_A),
                Some(TREE_BASE_TMAP_A),
                Some(TREE_RENDER_MODE),
                Some(TREE_LOGICAL_HEIGHT),
            )
        } else {
            (
                Some(TREE_RENDER_INDEX_B),
                Some(TREE_BASE_TMAP_B),
                Some(TREE_RENDER_MODE),
                Some(TREE_LOGICAL_HEIGHT),
            )
        };
        assert_eq!(
            (
                tree.render_parameter_index,
                tree.base_tmap,
                tree.render_mode,
                tree.logical_height,
            ),
            expected
        );
    }
}

#[test]
fn group_six_stone_uses_the_source_constructor_and_ground_clamp() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let stone = mission
        .actors()
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::Stone)
        .copied()
        .expect("Level 1 stone");
    assert!(stone.active);
    assert_eq!(
        (stone.class, stone.model, stone.action),
        (STONE_CLASS, STONE_MODEL, STONE_ACTION)
    );
    assert_eq!((stone.max_life, stone.life), (300, 300));
    assert_eq!(
        (
            stone.render_parameter_index,
            stone.base_tmap,
            stone.render_mode,
            stone.logical_height,
        ),
        (
            Some(STONE_RENDER_INDEX),
            Some(STONE_BASE_TMAP),
            Some(STONE_RENDER_MODE),
            Some(STONE_LOGICAL_HEIGHT),
        )
    );
    assert_eq!(
        (
            stone.collision_half_width,
            stone.collision_vertical_offset,
            stone.collision_half_height,
        ),
        (
            STONE_COLLISION_HALF_WIDTH,
            STONE_COLLISION_VERTICAL_OFFSET,
            STONE_COLLISION_HALF_HEIGHT,
        )
    );
    assert_eq!(stone.state_value, i32::from(stone.source_entity_index % 11));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "PLAN-25 strengthens the existing tree route through actions 6 and 14"
)]
fn tree_damage_dying_and_stump_threshold_follow_class_two_actions() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(1);
    let tree_index = mission
        .actors()
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::Tree)
        .unwrap();
    let source_slot = mission.actors[tree_index].source_entity_index;
    let live_parameter = mission.actors[tree_index].render_parameter_index;
    let tree_rng = mission.actors[tree_index].entity_rng;
    let cached_tree_z = mission.actors[tree_index].position.z;
    let changed_terrain = RaisedMaterialWorld {
        ground_height: 777,
        material_mask: 0,
    };
    assert_ne!(cached_tree_z, changed_terrain.ground_height);
    mission.actors[tree_index].pending_attacker = 77;
    mission.actors[tree_index].pending_damage = TREE_LIFE + 1;
    let source_views = mission.source_entity_views(&FlightState::default(), &[]);
    mission.step_actor_slot(
        &changed_terrain,
        &FlightState::default(),
        &source_views,
        source_slot,
    );
    let dying = mission.actors[tree_index];
    assert_eq!(dying.action, TREE_DYING_ACTION);
    let expected_tree_rng = next_rng16(tree_rng);
    let expected_life = i32::from(expected_tree_rng % GROUND_FIRE_TREE_LIFE_RANGE)
        + i32::from(GROUND_FIRE_MIN_TREE_LIFE);
    assert_eq!(
        (dying.entity_rng, dying.life),
        (expected_tree_rng, expected_life)
    );
    assert_eq!(dying.render_parameter_index, live_parameter);
    let fire = mission
        .impacts
        .iter()
        .copied()
        .find(|impact| impact.model == GROUND_FIRE_MODEL)
        .expect("lethal tree damage allocated its class-10/model-6 fire");
    assert_eq!(
        mission.arena.pool.occupant(fire.source_entity_index),
        Some(SourceOccupant::GroundFire(fire.id))
    );
    assert_eq!(
        (
            mission.arena.slots[usize::from(fire.source_entity_index)].class,
            mission.arena.slots[usize::from(fire.source_entity_index)].model,
            mission.arena.slots[usize::from(fire.source_entity_index)].action,
        ),
        (FIREBALL_IMPACT_CLASS, GROUND_FIRE_MODEL, GROUND_FIRE_ACTION)
    );
    assert_eq!(fire.owner_entity_index, 77);
    assert_eq!(fire.source_projectile_id, u32::from(source_slot));
    assert_eq!(fire.life_ticks, i16::try_from(expected_life).unwrap());
    assert_eq!(
        fire.vertical_velocity,
        i16::try_from(i32::from(TREE_COLLISION_HALF_HEIGHT) * 3 / 4).unwrap()
    );
    assert_eq!(
        fire.position.z,
        if changed_terrain.ground_height <= 128 {
            0
        } else {
            changed_terrain.ground_height - 128
        },
        "model 6 uses NewAdd0A06's current-terrain altitude, not the tree's cached z"
    );
    assert_ne!(
        mission.arena.slots[usize::from(fire.source_entity_index)].control_flags
            & SOURCE_DYNAMIC_LIGHT_FLAG,
        0
    );
    assert_eq!(mission.dynamic_light_active_count(), 1);
    assert_eq!(
        mission.dynamic_lights()[0],
        DynamicLightSlot {
            active: true,
            life_scaled: true,
            intensity: GROUND_FIRE_DYNAMIC_LIGHT_RADIUS,
            jitter_range: GROUND_FIRE_DYNAMIC_LIGHT_KIND,
            position: fire.position,
            source_entity_index: fire.source_entity_index,
            linked: true,
            history: [0; 25],
        }
    );
    let second_tree_index = mission
        .actors
        .iter()
        .position(|actor| {
            actor.kind == Level1ActorKind::Tree
                && actor.source_entity_index != source_slot
                && actor.active
        })
        .unwrap();
    let second_tree_slot = mission.actors[second_tree_index].source_entity_index;
    let mut first_free_light = mission.clone();
    assert_eq!(
        first_free_light.dynamic_lighting.admit(
            true,
            true,
            901,
            Position::default(),
            GROUND_FIRE_DYNAMIC_LIGHT_RADIUS,
            GROUND_FIRE_DYNAMIC_LIGHT_KIND,
            true,
        ),
        Some(1)
    );
    assert_eq!(
        first_free_light.dynamic_lighting.admit(
            true,
            true,
            902,
            Position::default(),
            GROUND_FIRE_DYNAMIC_LIGHT_RADIUS,
            GROUND_FIRE_DYNAMIC_LIGHT_KIND,
            true,
        ),
        Some(2)
    );
    first_free_light.dynamic_lighting.retire(1);
    first_free_light.actors[second_tree_index].pending_attacker = 77;
    first_free_light.actors[second_tree_index].pending_damage = TREE_LIFE + 1;
    let source_views = first_free_light.source_entity_views(&FlightState::default(), &[]);
    first_free_light.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        second_tree_slot,
    );
    assert_eq!(
        first_free_light
            .dynamic_lighting
            .active_slots()
            .map(|(slot, _)| slot)
            .collect::<Vec<_>>(),
        [0, 1, 2],
        "AddEvent2 takes the first inactive light-array slot"
    );

    let mut full_light_array = mission.clone();
    full_light_array.dynamic_lighting = DynamicLightingState::reset();
    for slot in 0..SOURCE_DYNAMIC_LIGHT_CAPACITY {
        assert_eq!(
            full_light_array.dynamic_lighting.admit(
                true,
                true,
                900 + u16::try_from(slot).unwrap(),
                Position::default(),
                GROUND_FIRE_DYNAMIC_LIGHT_RADIUS,
                GROUND_FIRE_DYNAMIC_LIGHT_KIND,
                true,
            ),
            Some(u8::try_from(slot).unwrap())
        );
    }
    full_light_array.actors[second_tree_index].pending_attacker = 77;
    full_light_array.actors[second_tree_index].pending_damage = TREE_LIFE + 1;
    let source_views = full_light_array.source_entity_views(&FlightState::default(), &[]);
    full_light_array.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        second_tree_slot,
    );
    let unlit_fire = full_light_array
        .impacts()
        .iter()
        .find(|candidate| candidate.source_projectile_id == u32::from(second_tree_slot))
        .unwrap();
    assert_eq!(full_light_array.dynamic_light_active_count(), 50);
    assert_eq!(
        full_light_array.arena.slots[usize::from(unlit_fire.source_entity_index)].control_flags
            & SOURCE_DYNAMIC_LIGHT_FLAG,
        0,
        "a full 50-record light array leaves the new event unlinked"
    );
    let fire_hash = mission.source_arena_hash_v1();
    let fire_hash_v2 = mission.source_arena_hash_v2();
    let mut changed_fire = mission.clone();
    changed_fire
        .impacts
        .iter_mut()
        .find(|impact| impact.id == fire.id)
        .unwrap()
        .payload += 1;
    assert_ne!(changed_fire.source_arena_hash_v1(), fire_hash);
    let mut changed_light = mission.clone();
    changed_light.dynamic_lighting.slots_mut()[0].intensity =
        changed_light.dynamic_lighting.slots()[0]
            .intensity
            .wrapping_add(1);
    assert_eq!(
        changed_light.source_arena_hash_v1(),
        fire_hash,
        "source-arena v1 retains its exact pre-lighting byte stream"
    );
    assert_ne!(changed_light.source_arena_hash_v2(), fire_hash_v2);
    assert_ne!(
        changed_light.dynamic_lighting_hash_v1(),
        mission.dynamic_lighting_hash_v1()
    );
    let mut changed_light_rng = mission.clone();
    changed_light_rng
        .dynamic_lighting
        .set_rng(changed_light_rng.dynamic_lighting.rng().wrapping_add(1));
    assert_eq!(changed_light_rng.source_arena_hash_v1(), fire_hash);
    assert_ne!(changed_light_rng.source_arena_hash_v2(), fire_hash_v2);
    let mut inactive_light = mission.clone();
    inactive_light.dynamic_lighting.retire(0);
    assert_eq!(inactive_light.source_arena_hash_v1(), fire_hash);
    assert_ne!(inactive_light.source_arena_hash_v2(), fire_hash_v2);
    let inactive_hash = inactive_light.source_arena_hash_v2();
    inactive_light.dynamic_lighting.slots_mut()[0].intensity ^= 1;
    assert_eq!(inactive_light.source_arena_hash_v1(), fire_hash);
    assert_ne!(
        inactive_light.source_arena_hash_v2(),
        inactive_hash,
        "inactive retained light payload remains future-driving v2 state"
    );
    let inactive_payload_hash = inactive_light.source_arena_hash_v2();
    inactive_light.dynamic_lighting.slots_mut()[0].history[7] ^= 1;
    assert_eq!(inactive_light.source_arena_hash_v1(), fire_hash);
    assert_ne!(
        inactive_light.source_arena_hash_v2(),
        inactive_payload_hash,
        "inactive retained light history remains future-driving v2 state"
    );
    let mut moved_light = mission.clone();
    moved_light.dynamic_lighting.slots_mut()[0].position.x = moved_light.dynamic_lighting.slots()
        [0]
    .position
    .x
    .wrapping_add(1);
    assert_eq!(moved_light.source_arena_hash_v1(), fire_hash);
    assert_ne!(moved_light.source_arena_hash_v2(), fire_hash_v2);
    let fire_index = mission
        .impacts
        .iter()
        .position(|impact| impact.id == fire.id)
        .unwrap();
    let mut ambient_player = FlightState {
        entity_index: fire.owner_entity_index,
        position: Position {
            x: fire.position.x.wrapping_add(300),
            y: fire.position.y,
            z: fire.position.z,
        },
        ambient_loop_5_distance: 1_000,
        ..FlightState::default()
    };
    mission.begin_source_turn();
    mission.dispatch_source_slot(
        &FlatWorld,
        &ambient_player,
        fire.source_entity_index,
        false,
        false,
        None,
    );
    mission.apply_pending_player_transients(&mut ambient_player);
    assert_eq!(
        (
            mission.impacts[fire_index].life_ticks,
            mission.impacts[fire_index].phase,
            mission.impacts[fire_index].animation_frame,
            mission.impacts[fire_index].external_target_entity_index,
            mission.impacts[fire_index].position.z,
        ),
        (fire.life_ticks - 1, 1, 0, 1, fire.vertical_velocity,),
        "life >= 12 ramps both dword 0x10 and word 0x5A"
    );
    assert_eq!(ambient_player.ambient_loop_5_distance, 300);
    let ground_heights = vec![0_u8; 65_536];
    let mut shading = vec![0_u8; 65_536];
    mission.service_dynamic_lighting_after_updates(
        &ambient_player,
        &[],
        &ground_heights,
        &mut shading,
    );
    assert_eq!(
        mission.dynamic_lights()[0].position,
        mission.impacts[fire_index].position,
        "the AddEvent2 light follows its linked action-6 entity"
    );
    let mut terminal = mission.clone();
    terminal.begin_source_turn();
    terminal.impacts[fire_index].life_ticks = -1;
    terminal.impacts[fire_index].active = true;
    terminal.subtract_dynamic_lighting_before_updates(&mut shading);
    let mut terminal_player = FlightState {
        ambient_loop_5_distance: 777,
        ..ambient_player
    };
    terminal.dispatch_source_slot(
        &FlatWorld,
        &terminal_player,
        fire.source_entity_index,
        false,
        false,
        None,
    );
    terminal.apply_pending_player_transients(&mut terminal_player);
    assert_eq!(terminal_player.ambient_loop_5_distance, 777);
    assert!(!terminal.impacts[fire_index].active);
    assert!(
        terminal.dynamic_lights()[0].active,
        "entity retirement cannot erase the footprint before sub_848A0"
    );
    terminal.service_dynamic_lighting_after_updates(
        &terminal_player,
        &[],
        &ground_heights,
        &mut shading,
    );
    assert!(!terminal.dynamic_lights()[0].active);
    terminal.finish_source_turn(&terminal_player);
    assert_eq!(terminal.dynamic_light_active_count(), 0);
    assert_eq!(terminal.dynamic_lights().len(), 50);

    mission.actors[tree_index].life = 60;
    let source_views = mission.source_entity_views(&FlightState::default(), &[]);
    mission.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        source_slot,
    );
    let stump = mission.actors[tree_index];
    assert_eq!((stump.action, stump.life), (TREE_DEAD_ACTION, 59));
    let expected_dead = if live_parameter == Some(TREE_RENDER_INDEX_A) {
        (Some(TREE_DEAD_RENDER_INDEX_A), Some(TREE_DEAD_BASE_TMAP_A))
    } else {
        (Some(TREE_DEAD_RENDER_INDEX_B), Some(TREE_DEAD_BASE_TMAP_B))
    };
    assert_eq!(
        (stump.render_parameter_index, stump.base_tmap),
        expected_dead
    );

    let mut exhausted = template.session(10_000, 1_000);
    exhausted.activate_group(1);
    let exhausted_tree = exhausted
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::Tree)
        .unwrap();
    let exhausted_slot = exhausted.actors[exhausted_tree].source_entity_index;
    let exhausted_rng = exhausted.actors[exhausted_tree].entity_rng;
    let exhausted_next_id = exhausted.next_effect_id;
    exhausted.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    exhausted.actors[exhausted_tree].pending_attacker = 77;
    exhausted.actors[exhausted_tree].pending_damage = TREE_LIFE + 1;
    let source_views = exhausted.source_entity_views(&FlightState::default(), &[]);
    exhausted.step_actor_slot(
        &FlatWorld,
        &FlightState::default(),
        &source_views,
        exhausted_slot,
    );
    assert_eq!(
        (
            exhausted.actors[exhausted_tree].action,
            exhausted.actors[exhausted_tree].entity_rng,
            exhausted.actors[exhausted_tree].pending_attacker,
            exhausted.next_effect_id,
        ),
        (TREE_LIVE_ACTION, exhausted_rng, 0, exhausted_next_id,),
        "allocation failure consumes the mailbox but not the tree RNG/transition"
    );
    assert!(exhausted.actors[exhausted_tree].life < 0);
    assert_eq!(exhausted.dynamic_light_active_count(), 0);
    assert!(
        exhausted
            .impacts
            .iter()
            .all(|impact| impact.model != GROUND_FIRE_MODEL)
    );

    let particle_seed = (0..=u16::MAX)
        .find(|seed| next_rng16(*seed).is_multiple_of(7))
        .expect("one u16 seed reaches the controlled particle branch");
    mission.impacts[fire_index].life_ticks = 12;
    mission.impacts[fire_index].phase = 1;
    mission.impacts[fire_index].animation_frame = 0;
    mission.impacts[fire_index].external_target_entity_index = 1;
    mission.impacts[fire_index].entity_rng = particle_seed;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: fire.position.x,
            y: fire.position.y,
            z: 350,
        },
        ..FlightState::default()
    };
    let omitted_seed = (0..=u16::MAX)
        .find(|seed| !next_rng16(*seed).is_multiple_of(7))
        .unwrap();
    let mut omitted = mission.clone();
    omitted.impacts[fire_index].entity_rng = omitted_seed;
    let omitted_ambient_count = omitted.ambient_entities().count();
    omitted.clear_global_rng_trace();
    omitted.dispatch_source_slot(
        &RaisedMaterialWorld {
            ground_height: 50,
            material_mask: 1,
        },
        &player,
        fire.source_entity_index,
        false,
        false,
        None,
    );
    assert!(omitted.global_rng_trace().is_empty());
    assert_eq!(omitted.ambient_entities().count(), omitted_ambient_count);

    let mut allocation_failure = mission.clone();
    allocation_failure.arena.pool.free_stack.clear();
    allocation_failure.arena.pool.replaceable_stack.clear();
    allocation_failure.arena.pool.raw_replaceable_cursor = -2;
    let failure_ambient_count = allocation_failure.ambient_entities().count();
    allocation_failure.clear_global_rng_trace();
    allocation_failure.dispatch_source_slot(
        &RaisedMaterialWorld {
            ground_height: 50,
            material_mask: 1,
        },
        &player,
        fire.source_entity_index,
        false,
        false,
        None,
    );
    assert_eq!(
        allocation_failure.ambient_entities().count(),
        failure_ambient_count
    );
    assert!(matches!(
        allocation_failure.global_rng_trace(),
        [GlobalRngTraceEntry {
            source_slot,
            site: GlobalRngSite::GroundFireSmoke,
            ..
        }] if *source_slot == fire.source_entity_index
    ));

    mission.clear_global_rng_trace();
    mission.dispatch_source_slot(
        &RaisedMaterialWorld {
            ground_height: 50,
            material_mask: 1,
        },
        &player,
        fire.source_entity_index,
        false,
        false,
        None,
    );
    assert!(matches!(
        mission.global_rng_trace(),
        [GlobalRngTraceEntry {
            source_slot,
            site: GlobalRngSite::GroundFireSmoke,
            ..
        }] if *source_slot == fire.source_entity_index
    ));
    let quenched = mission.impacts[fire_index];
    assert_eq!(
        (
            quenched.life_ticks,
            quenched.phase,
            quenched.animation_frame,
            quenched.external_target_entity_index,
            quenched.position.z,
            quenched.active,
        ),
        (11, 0, 0, 0, 350, false)
    );
    assert_eq!(
        (
            mission.player_pending_damage,
            mission.player_pending_attacker
        ),
        (GROUND_FIRE_DAMAGE, fire.owner_entity_index),
        "water disables the fire before its same-dispatch damage mailbox"
    );
    let smoke = mission
        .ambient_entities()
        .find(|ambient| {
            ambient.model == 14
                && ambient.parent_entity_index == fire.source_entity_index
                && ambient.source_id == fire.owner_entity_index
        })
        .expect("controlled rng%7 branch allocated factory input 14");
    assert_eq!(
        (
            smoke.life,
            smoke.search_radius,
            smoke.animation_frame,
            smoke.class,
            smoke.action,
        ),
        (15, 100, 2, FIREBALL_IMPACT_CLASS, 14)
    );
}

fn ambient_plan18_source_contract() {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    let template = world.level1_mission();
    let reset = template.ambient_entities().copied().collect::<Vec<_>>();
    let slots = |model, action| {
        reset
            .iter()
            .filter(|entity| (entity.model, entity.action) == (model, action))
            .map(|entity| entity.source_entity_index)
            .collect::<Vec<_>>()
    };
    assert_eq!(slots(60, 65), (113_u16..=121).collect::<Vec<_>>());
    assert_eq!(slots(1, 1), (122_u16..=129).collect::<Vec<_>>());
    assert_eq!(slots(14, 14), (155_u16..=163).collect::<Vec<_>>());
    assert_eq!(slots(0, 0), (164_u16..=177).collect::<Vec<_>>());
    assert_eq!(
        reset
            .iter()
            .filter(|entity| entity.model == 14)
            .map(|entity| entity.parent_entity_index)
            .collect::<Vec<_>>(),
        (113_u16..=121).collect::<Vec<_>>()
    );
    assert_eq!(
        (122_u16..=129)
            .map(|parent| reset
                .iter()
                .filter(|entity| { entity.model == 0 && entity.parent_entity_index == parent })
                .count())
            .collect::<Vec<_>>(),
        [2, 3, 1, 1, 1, 1, 3, 2]
    );
    assert!(
        reset
            .iter()
            .filter(|entity| entity.model == 60)
            .all(|entity| !entity.map_linked && entity.render_parameter_index == 0)
    );
    assert!(
        reset
            .iter()
            .filter(|entity| entity.model == 1)
            .all(|entity| entity.map_linked && entity.render_parameter_index == 41)
    );
    assert!(
        reset
            .iter()
            .filter(|entity| entity.model == 14)
            .all(|entity| entity.map_linked && entity.render_parameter_index == 9)
    );
    assert!(
        reset
            .iter()
            .filter(|entity| entity.model == 0)
            .all(|entity| entity.map_linked && entity.render_parameter_index == 7)
    );

    let mut ordered_rng = template.session(10_000, 2_000);
    assert_eq!(
        ordered_rng.global_rng, 0xad6e_67d9,
        "qualified Level 1 runtime reset RNG"
    );
    let mut actual_draws = Vec::new();
    let before_update = ordered_rng.global_rng;
    ordered_rng.begin_source_turn();
    actual_draws.push((
        "UpdateEntities_57730",
        0_u16,
        before_update,
        ordered_rng.global_rng,
    ));
    for source_slot in 1_u16..u16::try_from(ENTITY_POOL_SIZE).unwrap() {
        let before_dispatch = ordered_rng.global_rng;
        ordered_rng.dispatch_source_slot(
            &FlatWorld,
            &FlightState::default(),
            source_slot,
            false,
            false,
            None,
        );
        if ordered_rng.global_rng != before_dispatch {
            actual_draws.push((
                "SetParticleSmoke3C_4EA20",
                source_slot,
                before_dispatch,
                ordered_rng.global_rng,
            ));
        }
    }
    assert_eq!(
        actual_draws,
        [
            ("UpdateEntities_57730", 0, 0xad6e_67d9, 0x9909_f858),
            ("SetParticleSmoke3C_4EA20", 113, 0x9909_f858, 0xa631_b437,),
            ("SetParticleSmoke3C_4EA20", 114, 0xa631_b437, 0x829a_3776,),
            ("SetParticleSmoke3C_4EA20", 115, 0x829a_3776, 0xd2c9_9e15,),
            ("SetParticleSmoke3C_4EA20", 116, 0xd2c9_9e15, 0xeb07_8414,),
            ("SetParticleSmoke3C_4EA20", 117, 0xeb07_8414, 0xde4d_0573,),
            ("SetParticleSmoke3C_4EA20", 118, 0xde4d_0573, 0xa334_be32,),
            ("SetParticleSmoke3C_4EA20", 119, 0xa334_be32, 0x0eea_ca51,),
            ("SetParticleSmoke3C_4EA20", 120, 0x0eea_ca51, 0x661c_c5d0,),
            ("SetParticleSmoke3C_4EA20", 121, 0x661c_c5d0, 0x43e9_ccaf,),
        ],
        "first mismatch identifies the exact stored draw site, source slot, and transition"
    );

    let mut omitted_emitter = template.session(10_000, 2_000);
    let omitted_rng = omitted_emitter.ambient_entities[115]
        .as_mut()
        .expect("source slot 115 is a model-60 emitter");
    omitted_rng.life = -1;
    let mut omitted_draws = Vec::new();
    omitted_emitter.begin_source_turn();
    omitted_draws.push((0_u16, omitted_emitter.global_rng));
    for source_slot in 1_u16..u16::try_from(ENTITY_POOL_SIZE).unwrap() {
        let before_dispatch = omitted_emitter.global_rng;
        omitted_emitter.dispatch_source_slot(
            &FlatWorld,
            &FlightState::default(),
            source_slot,
            false,
            false,
            None,
        );
        if omitted_emitter.global_rng != before_dispatch {
            omitted_draws.push((source_slot, omitted_emitter.global_rng));
        }
    }
    assert_eq!(
        omitted_draws,
        [
            (0, 0x9909_f858),
            (113, 0xa631_b437),
            (114, 0x829a_3776),
            (116, 0xd2c9_9e15),
            (117, 0xeb07_8414),
            (118, 0xde4d_0573),
            (119, 0xa334_be32),
            (120, 0x0eea_ca51),
            (121, 0x661c_c5d0),
        ],
        "a terminal emitter omits exactly its source-ordered draw and shifts later values"
    );

    let mut first = template.session(10_000, 2_000);
    let mut second = template.session(10_000, 2_000);
    assert_eq!(first.source_arena_hash_v1(), second.source_arena_hash_v1());
    first.begin_source_turn();
    second.begin_source_turn();
    for slot in 1..ENTITY_POOL_SIZE {
        let slot = u16::try_from(slot).unwrap();
        first.dispatch_source_slot(
            &FlatWorld,
            &FlightState::default(),
            slot,
            false,
            false,
            None,
        );
        second.dispatch_source_slot(
            &FlatWorld,
            &FlightState::default(),
            slot,
            false,
            false,
            None,
        );
    }
    first.finish_source_turn(&FlightState::default());
    second.finish_source_turn(&FlightState::default());
    assert_eq!(first.source_arena_hash_v1(), second.source_arena_hash_v1());
    assert_eq!(
        first.ambient_entities().copied().collect::<Vec<_>>(),
        second.ambient_entities().copied().collect::<Vec<_>>()
    );
    assert!(first.ambient_entities().all(|entity| entity.model != 14));
    assert!(
        first
            .ambient_entities()
            .filter(|entity| entity.model == 60)
            .all(|entity| entity.life == entity.max_life - 2)
    );
    assert!(
        first
            .ambient_entities()
            .filter(|entity| entity.model == 1)
            .all(|entity| entity.life == -1)
    );
    assert!(
        first
            .ambient_entities()
            .filter(|entity| (164..=177).contains(&entity.source_entity_index))
            .all(|entity| entity.life == 6 && entity.animation_frame == 2)
    );

    let mut timing = template.session(10_000, 2_000);
    timing.step_ambient_slot(&FlatWorld, 122);
    assert_eq!(timing.ambient_entities[122].unwrap().life, -1);
    timing.step_ambient_slot(&FlatWorld, 122);
    assert!(timing.ambient_entities[122].is_none());
    assert_eq!(timing.arena.pool.occupant(122), None);
    timing.step_ambient_slot(&FlatWorld, 155);
    assert!(timing.ambient_entities[155].is_none());
    assert_eq!(timing.arena.pool.occupant(155), None);

    let mut emitter = template.session(10_000, 2_000);
    let emitter_before = emitter.ambient_entities[113].unwrap();
    let global_before = emitter.global_rng;
    emitter.clear_global_rng_trace();
    emitter.step_ambient_slot(&FlatWorld, 113);
    let emitter_after = emitter.ambient_entities[113].unwrap();
    let child = emitter.ambient_entities[178].unwrap();
    let parent_rng_1 = next_rng16(emitter_before.entity_rng);
    let parent_rng_2 = next_rng16(parent_rng_1);
    let parent_rng_3 = next_rng16(parent_rng_2);
    let global_after = next_rng32(global_before);
    assert!(matches!(
        emitter.global_rng_trace(),
        [GlobalRngTraceEntry {
            source_slot: 113,
            site: GlobalRngSite::Model60Smoke,
            before,
            after,
            ..
        }] if *before == global_before && *after == global_after
    ));
    assert_eq!(emitter.global_rng, global_after);
    assert_eq!(emitter_after.entity_rng, parent_rng_3);
    assert_eq!(
        child.position,
        Position {
            x: emitter_before.position.x.wrapping_add(parent_rng_1 % 160),
            y: emitter_before.position.y,
            z: emitter_before
                .position
                .z
                .wrapping_add((parent_rng_2 % 160) as i16),
        }
    );
    assert_eq!(child.parent_entity_index, 113);
    assert_eq!(
        (child.max_life, child.life, child.model, child.action),
        (32, 32, 14, 14)
    );
    assert_eq!(
        child.entity_rng,
        next_rng16(178_u16.wrapping_add(global_after as u16))
    );

    let mut terminal = template.session(10_000, 2_000);
    let mut terminal_emitter = terminal.ambient_entities[113].unwrap();
    terminal_emitter.life = -1;
    let terminal_entity_rng = terminal_emitter.entity_rng;
    terminal.clear_global_rng_trace();
    assert!(terminal.step_ambient_emitter(&mut terminal_emitter));
    assert!(terminal.global_rng_trace().is_empty());
    assert_eq!(terminal.global_rng, 0xad6e_67d9);
    assert_eq!(terminal_emitter.entity_rng, terminal_entity_rng);

    let mut replaceable = template.session(10_000, 2_000);
    replaceable.arena.pool.free_stack.clear();
    replaceable.arena.pool.replaceable_stack.clear();
    replaceable.arena.pool.replaceable[122] = true;
    replaceable.arena.pool.replaceable_stack.push(122);
    replaceable.arena.pool.raw_replaceable_cursor = 0;
    let replaceable_before = replaceable.ambient_entities[113].unwrap();
    replaceable.clear_global_rng_trace();
    replaceable.step_ambient_slot(&FlatWorld, 113);
    let replaceable_after = replaceable.ambient_entities[113].unwrap();
    let replaced_child = replaceable.ambient_entities[122].unwrap();
    assert_eq!(
        replaceable.global_rng, 0x9909_f858,
        "model60 consumes its stored draw before replaceable allocation"
    );
    assert_eq!(
        replaceable_after.entity_rng,
        next_rng16(next_rng16(next_rng16(replaceable_before.entity_rng)))
    );
    assert_eq!(
        (
            replaced_child.source_entity_index,
            replaced_child.parent_entity_index,
            replaced_child.model,
            replaced_child.action,
        ),
        (122, 113, 14, 14)
    );
    assert_eq!(replaceable.ambient_entities().count(), 40);
    assert_eq!(
        replaceable.global_rng_trace()[0].site,
        GlobalRngSite::Model60Smoke
    );

    let mut exhausted = template.session(10_000, 2_000);
    exhausted.arena.pool.free_stack.clear();
    exhausted.arena.pool.replaceable_stack.clear();
    let exhausted_before = exhausted.ambient_entities[113].unwrap();
    exhausted.clear_global_rng_trace();
    exhausted.step_ambient_slot(&FlatWorld, 113);
    let exhausted_after = exhausted.ambient_entities[113].unwrap();
    assert_eq!(
        exhausted.global_rng, 0x9909_f858,
        "model60 consumes its stored draw before total NewEvent failure"
    );
    assert_eq!(
        exhausted_after.entity_rng,
        next_rng16(next_rng16(exhausted_before.entity_rng)),
        "failed NewEvent skips only the post-allocation third entity draw"
    );
    assert_eq!(exhausted.ambient_entities().count(), 40);
    assert_eq!(
        exhausted.global_rng_trace()[0].site,
        GlobalRngSite::Model60Smoke
    );

    let seed = (0..=u16::MAX)
        .find(|seed| {
            let mut rng = *seed;
            let mut accepted = 0;
            for _ in 0..4 {
                rng = next_rng16(rng);
                if rng % 157 >= 79 {
                    accepted += 1;
                    rng = next_rng16(next_rng16(rng));
                }
            }
            accepted >= 2
        })
        .expect("a fire seed accepts at least two SEARCH pixels");
    let mut partial = template.session(10_000, 2_000);
    partial.arena.pool.free_stack.truncate(1);
    partial.arena.pool.replaceable_stack.clear();
    let fire = partial.ambient_entities[122].as_mut().unwrap();
    fire.entity_rng = seed;
    fire.life = 0;
    let before_count = partial.ambient_entities().count();
    let mut expected_rng = seed;
    for _ in 0..4 {
        expected_rng = next_rng16(expected_rng);
        if expected_rng % 157 >= 79 {
            expected_rng = next_rng16(next_rng16(expected_rng));
        }
    }
    partial.step_ambient_slot(&FlatWorld, 122);
    assert_eq!(partial.ambient_entities().count(), before_count + 1);
    assert_eq!(
        partial.ambient_entities[122].unwrap().entity_rng,
        expected_rng
    );
    assert_eq!(
        partial
            .ambient_entities()
            .filter(|entity| entity.parent_entity_index == 122)
            .count(),
        3,
        "the one successful live allocation is retained after later NewEvent failures"
    );

    let mut material = template.session(10_000, 2_000);
    let mut child_sound = template.session(10_000, 2_000);
    let child_slot = 164_usize;
    child_sound.ambient_entities[child_slot]
        .as_mut()
        .unwrap()
        .control_flags &= !2;
    child_sound.ambient_entities[child_slot]
        .as_mut()
        .unwrap()
        .search_radius &= !3;
    child_sound.step_ambient_slot(&FlatWorld, child_slot as u16);
    assert!(child_sound.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: 3,
            source_entity_index,
            ..
        } if *source_entity_index == child_slot as u16
    )));
    child_sound.events.clear();
    child_sound.step_ambient_slot(&FlatWorld, child_slot as u16);
    assert!(child_sound.events().iter().all(|event| !matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: 3,
            source_entity_index,
            ..
        } if *source_entity_index == child_slot as u16
    )));
    for (mask, expected) in [
        (0x0001_0000, Some(20)),
        (0x0010_0000, Some(21)),
        (0x0020_0000, Some(22)),
    ] {
        let child = material.ambient_entities[164].as_mut().unwrap();
        child.control_flags &= !2;
        child.life = 7;
        let effect_position = child.position;
        let in_type = child.control_flags.to_le_bytes()[2];
        material.step_ambient_slot(
            &UniformMaterialWorld {
                material_mask: mask,
            },
            164,
        );
        let child = material.ambient_entities[164].unwrap();
        assert_eq!(child.last_material_effect, expected);
        assert!(!child.collision_probe_ran);
        assert_eq!(
            material.drain_castle_terrain_updates().collect::<Vec<_>>(),
            vec![CastleTerrainUpdate::AmbientMaterial {
                position: effect_position,
                in_type,
                target_type: expected.unwrap(),
            }]
        );
    }
    let child = material.ambient_entities[164].as_mut().unwrap();
    child.control_flags &= !2;
    child.life = 7;
    child.position.z = 64;
    let collision_position = child.position;
    let collision_rng = next_rng16(child.entity_rng);
    material.step_ambient_slot(&UniformMaterialWorld { material_mask: 2 }, 164);
    assert!(material.ambient_entities[164].unwrap().collision_probe_ran);
    assert_eq!(
        material.drain_castle_terrain_updates().collect::<Vec<_>>(),
        vec![CastleTerrainUpdate::AmbientCollision {
            position: collision_position,
            height_delta: -((collision_rng % 7) as i8),
        }]
    );
    assert_eq!(next_rng16(0), 9_439);
    assert_eq!(next_rng16(u16::MAX), 62);
}
