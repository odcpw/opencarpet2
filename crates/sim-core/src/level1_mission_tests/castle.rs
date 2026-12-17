fn isolated_constructing_castle(
    root_slot: u16,
    child_slot: Option<u16>,
) -> (Level1MissionState, FlightState) {
    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.castle_stage_one_footprint = Some(CastleBuildFootprint::synthetic_stage_one());
    let mut mission = template.session(10_000, 1_000);
    let free_stack = child_slot.into_iter().collect::<Vec<_>>();
    mission.arena.pool =
        Level1SourcePool::from_free_stack(&free_stack).expect("isolated source-pool fixture");
    mission.castle_exists = true;
    mission.castle_source_entity_index = root_slot;
    mission.castle_presentation_id = 41;
    mission.castle_owner_entity_index = 152;
    mission.castle_action = CASTLE_ROOT_ACTION;
    mission.castle_build_state = 0;
    mission.castle_level = 0;
    mission.castle_position = Position {
        x: 20 << 8,
        y: 22 << 8,
        z: 0,
    };
    mission.castle_construction_anchor = mission.castle_position;
    mission.castle_life = CASTLE_ROOT_CONSTRUCTOR_LIFE;
    mission.castle_max_life = CASTLE_ROOT_CONSTRUCTOR_LIFE;
    mission.arena.pool.occupants[usize::from(root_slot)] =
        Some(SourceOccupant::CastleRoot(mission.castle_presentation_id));
    bind_dynamic_source_record(
        &mut mission.arena.slots,
        root_slot,
        SourceOccupant::CastleRoot(mission.castle_presentation_id),
        mission.global_rng,
    );
    mission.arena.slots[usize::from(root_slot)].phase = root_slot as u8;
    (
        mission,
        FlightState {
            entity_index: 152,
            position: Position {
                x: 40 << 8,
                y: 40 << 8,
                z: 2_000,
            },
            ..FlightState::default()
        },
    )
}

fn generated_castle_defense_outcomes(generated: &serde_json::Value) -> Vec<&serde_json::Value> {
    let mut rows = generated["dynamic_allocator_families"]
        .as_array()
        .expect("dynamic allocator census is an array")
        .iter()
        .filter(|row| {
            row["spawn_kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("CastleDefenseShot-"))
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| row["spawn_kind"].as_str().unwrap());
    rows.into_iter()
        .map(|row| {
            assert_eq!(row["outcome_count"], 1);
            &row["outcomes"][0]
        })
        .collect()
}

#[test]
fn castle_construction_allocation_is_atomic_and_child_cursor_order_is_exact() {
    let mut build = qualified_house_state();
    build.action = crate::house::HOUSE_BUILD_ACTION;
    build.control_flags &= !2;
    build.build_tail = 1;
    assert!(build.dispatch_build_entry(&FlatWorld));
    assert_eq!(build.occupants, 18);
    assert_eq!(build.control_flags & 2, 2);
    for _ in 1..19 {
        assert!(build.dispatch_build_entry(&FlatWorld));
    }
    assert_eq!(build.occupants, -25);
    for _ in 0..25 {
        assert!(build.dispatch_build_entry(&FlatWorld));
    }
    assert!(!build.active);

    let (mut exhausted, player) = isolated_constructing_castle(100, None);
    dispatch_isolated_source_turn(&mut exhausted, &player);
    assert_eq!(exhausted.castle_level, 0);
    assert_eq!(exhausted.castle_build_state, 0);
    assert!(exhausted.castle_construction().is_none());
    assert!(
        exhausted
            .events()
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::CastleConstructionSound { .. })),
        "a failed child allocation must not commit sound or stage state"
    );

    for (root_slot, child_slot, first_pass_same_turn, completion_turn) in
        [(100_u16, 200_u16, true, 20_u8), (200, 100, false, 21)]
    {
        let (mut mission, player) = isolated_constructing_castle(root_slot, Some(child_slot));
        dispatch_isolated_source_turn(&mut mission, &player);
        assert_eq!(
            mission
                .events()
                .iter()
                .filter(|event| matches!(
                    event,
                    Level1MissionEvent::CastleConstructionSound {
                        sound_id: CASTLE_CONSTRUCTION_SOUND,
                        source_entity_index,
                        ..
                    } if *source_entity_index == root_slot
                ))
                .count(),
            1
        );
        let child = mission
            .castle_construction()
            .expect("successful root dispatch creates the typed child");
        assert_eq!(child.source_entity_index, child_slot);
        assert_eq!(child.parent_entity_index, root_slot);
        assert_eq!(
            (
                mission.arena.slots[usize::from(child_slot)].class,
                mission.arena.slots[usize::from(child_slot)].model,
                mission.arena.slots[usize::from(child_slot)].action,
            ),
            (
                CASTLE_CONSTRUCTION_CLASS,
                CASTLE_CONSTRUCTION_MODEL,
                CASTLE_CONSTRUCTION_ACTION,
            )
        );
        let first_updates = mission.drain_castle_terrain_updates().collect::<Vec<_>>();
        assert_eq!(
            first_updates,
            if first_pass_same_turn {
                vec![CastleTerrainUpdate::ConstructionPass {
                    position: mission.castle_construction_anchor,
                    remaining: 18,
                }]
            } else {
                Vec::new()
            }
        );
        let mut observed_completion = None;
        let mut observed_stable = None;
        let mut observed_carrier = None;
        for turn in 2_u8..=24 {
            dispatch_isolated_source_turn(&mut mission, &player);
            if mission
                .drain_castle_terrain_updates()
                .any(|update| matches!(update, CastleTerrainUpdate::ConstructionCompleted { .. }))
            {
                observed_completion = Some(turn);
            }
            if observed_stable.is_none() && mission.castle_action == 4 {
                observed_stable = Some(turn);
            }
            if observed_carrier.is_none() && mission.mana_carrier().is_some() {
                observed_carrier = Some(turn);
            }
        }
        assert_eq!(observed_completion, Some(completion_turn));
        assert_eq!(observed_stable, Some(21));
        assert_eq!(
            observed_carrier,
            Some(if root_slot & 1 == 0 { 23 } else { 22 })
        );
        assert_eq!(mission.castle_build_state, 0);
        assert_eq!(mission.castle_action, 4);
    }
}

#[test]
fn stage_one_castle_creates_its_defender_immediately_and_never_retries_failure() {
    let root_slot = 100_u16;
    let child_slot = 200_u16;
    let defender_slot = 300_u16;
    let (mut mission, player) = isolated_constructing_castle(root_slot, Some(child_slot));
    mission.arena.pool.occupants[usize::from(defender_slot)] = None;
    mission.arena.pool.disabled[usize::from(defender_slot)] = false;
    mission.arena.pool.replaceable[usize::from(defender_slot)] = false;
    mission.arena.pool.free_stack.insert(0, defender_slot);
    mission.begin_source_turn_at(player.position);

    mission.step_castle_root_slot(&FlatWorld, root_slot);

    assert_eq!(
        mission.castle_construction().unwrap().source_entity_index,
        child_slot,
        "sub_60480 allocates the construction child first"
    );
    let defender = mission.castle_defense_controllers()[0];
    assert_eq!(defender.source_entity_index, defender_slot);
    assert_eq!(defender.owner_entity_index, player.entity_index);
    assert_eq!(
        defender.position,
        Position {
            x: 20 << 8,
            y: 22 << 8,
            z: 384,
        }
    );
    assert_eq!(defender.max_life, CASTLE_DEFENSE_MAX_LIFE);
    assert_eq!(defender.life, CASTLE_DEFENSE_MAX_LIFE);
    assert_eq!(defender.variant, 0);
    assert_eq!(defender.action_state, 0);
    assert_eq!(
        (
            mission.source_slots()[usize::from(defender_slot)].class,
            mission.source_slots()[usize::from(defender_slot)].model,
            mission.source_slots()[usize::from(defender_slot)].action,
        ),
        (
            CASTLE_DEFENSE_CLASS,
            CASTLE_DEFENSE_MODEL,
            CASTLE_DEFENSE_ACTION
        )
    );

    mission.dispatch_source_slot(&FlatWorld, &player, defender_slot, false, false, None);
    assert_eq!(
        mission.castle_defense_controllers()[0].action_state,
        1,
        "the ordinary ascending source dispatcher executes action 86"
    );

    let (mut failed, failed_player) = isolated_constructing_castle(root_slot, Some(child_slot));
    failed.begin_source_turn_at(failed_player.position);
    failed.step_castle_root_slot(&FlatWorld, root_slot);
    assert_eq!(failed.castle_level, CASTLE_STAGE_ONE_LEVEL);
    assert!(failed.castle_construction().is_some());
    assert!(failed.castle_defense_controllers().is_empty());
    failed.arena.pool.occupants[usize::from(defender_slot)] = None;
    failed.arena.pool.disabled[usize::from(defender_slot)] = false;
    failed.arena.pool.replaceable[usize::from(defender_slot)] = false;
    failed.arena.pool.free_stack.push(defender_slot);
    for _ in 0..24 {
        dispatch_isolated_source_turn(&mut failed, &failed_player);
        let _ = failed.drain_castle_terrain_updates().count();
    }
    assert_eq!(failed.castle_action, 4);
    assert!(failed.castle_defense_controllers().is_empty());
}

#[test]
fn lethal_castle_retries_without_a_free_slot_then_tears_down_atomically() {
    let root_slot = 100_u16;
    let (mut mission, player) = isolated_constructing_castle(root_slot, Some(200));
    for _ in 0..24 {
        dispatch_isolated_source_turn(&mut mission, &player);
        let _ = mission.drain_castle_terrain_updates().count();
    }
    assert_eq!(mission.castle_action, 4);
    assert!(mission.mana_carrier().is_some());
    for slot in mission.arena.pool.free_stack.drain(..) {
        mission.arena.pool.occupants[usize::from(slot)] = Some(SourceOccupant::ImportedLive);
    }
    assert!(!mission.arena.pool.has_ordinary_free_slot());

    mission.castle_life = -1;
    dispatch_isolated_source_turn(&mut mission, &player);
    assert_eq!(mission.castle_action, 6);
    dispatch_isolated_source_turn(&mut mission, &player);
    assert_eq!(mission.castle_action, 4);
    assert!(mission.castle_exists);
    assert!(mission.drain_castle_terrain_updates().next().is_none());
    dispatch_isolated_source_turn(&mut mission, &player);
    assert_eq!(mission.castle_action, 6);

    let free_slot = 300_u16;
    mission.arena.pool.occupants[usize::from(free_slot)] = None;
    mission.arena.pool.free_stack.push(free_slot);
    dispatch_isolated_source_turn(&mut mission, &player);
    assert!(!mission.castle_exists);
    assert_eq!(mission.castle_level, 0);
    assert_eq!(mission.castle_owner_entity_index, 0);
    assert!(mission.mana_carrier().is_none());
    assert_eq!(
        mission.drain_castle_terrain_updates().collect::<Vec<_>>(),
        vec![CastleTerrainUpdate::StageDestroyed {
            position: mission.castle_construction_anchor,
            entity_rng: mission.arena.slots[0].entity_rng,
        }]
    );
    assert_eq!(
        mission
            .events()
            .iter()
            .filter(|event| matches!(
                event,
                Level1MissionEvent::MissionSound {
                    sound_id: CASTLE_DESTRUCTION_SOUND,
                    ..
                }
            ))
            .count(),
        1
    );
    assert!(mission.arena.pool.disabled[usize::from(root_slot)]);
}

fn enable_castle_holder(mission: &mut Level1MissionState) -> u16 {
    mission.has_castle_spell = true;
    let holder = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    holder.active = true;
    holder.collected = true;
    holder.action = 6;
    holder.state_timer = 0;
    holder.source_entity_index
}

fn enable_castle_holder_source(mission: &mut Level1MissionState) -> u16 {
    let holder_entity_index = enable_castle_holder(mission);
    if holder_entity_index != 0 {
        return holder_entity_index;
    }
    let actor_index = mission
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    let authored_index = mission.actors[actor_index].authored_index;
    let source_entity_index = mission
        .allocate_source_slot(SourceOccupant::Authored(authored_index))
        .unwrap();
    bind_dynamic_source_record(
        &mut mission.arena.slots,
        source_entity_index,
        SourceOccupant::Authored(authored_index),
        mission.global_rng,
    );
    mission.actors[actor_index].source_entity_index = source_entity_index;
    source_entity_index
}

fn castle_test_player() -> FlightState {
    FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        yaw: 0,
        ..FlightState::default()
    }
}

fn cast_castle_from_hand(
    template: &Level1MissionTemplate,
    player: &FlightState,
    source: SpellFireSource,
) -> CastleBuildProjectile {
    let mut mission = template.session(10_000, 1_000);
    let holder_entity_index = enable_castle_holder_source(&mut mission);
    let mut context = FlightContext {
        spell_fire: Some(crate::SpellFireContext::default()),
        ..FlightContext::default()
    };
    mission.sync_collected_spell_holders(&mut context);
    let fire = context.spell_fire.as_mut().unwrap();
    fire.left_holder_index = holder_entity_index;
    fire.right_holder_index = holder_entity_index;
    let mut flight_state = *player;
    let flags = match source {
        SpellFireSource::Left => 0x10,
        SpellFireSource::Right => 0x20,
        SpellFireSource::Selected => 0x40,
    };
    let evidence = crate::step_outer_turn_with_context(
        &mut flight_state,
        crate::PlayerCommand {
            flags,
            ..crate::PlayerCommand::default()
        },
        2,
        FlightProfile {
            passive_vertical_step: 0,
            ..FlightProfile::OUTDOOR
        },
        &FlatWorld,
        &mut context,
    );
    assert_eq!(evidence.len(), 8);
    assert_eq!(flight_state.position, player.position);
    assert_eq!(
        context
            .events
            .iter()
            .filter(|event| matches!(
                event,
                FlightEvent::RequestSpellActivation {
                    source: event_source,
                    holder_entity_index: event_holder,
                    ..
                } if *event_source == source && *event_holder == holder_entity_index
            ))
            .count(),
        8,
        "the production eight-pass command path retains every hand-tagged request"
    );
    // The accepted-model list is a per-latch transient. Castle hand
    // capture must be driven by the accepted holder transition plus the
    // production request journal, not by this already-consumed helper.
    context.spell_fire.as_mut().unwrap().accepted_models.clear();
    mission.capture_spell_holder_active_values(&context);
    assert_eq!(
        mission.pending_castle_cast_hand,
        Some(match source {
            SpellFireSource::Right => CastleCastHand::Right,
            SpellFireSource::Left | SpellFireSource::Selected => CastleCastHand::Left,
        })
    );
    assert!(mission.cast_accepted_initial_castle(&FlatWorld, &flight_state, 0));
    assert_eq!(mission.player_mana, 0);
    assert_eq!(
        mission.castle_holder_active_value(),
        CASTLE_HOLDER_ACTIVATION_TICKS
    );
    let Level1Projectile::CastleBuild(projectile) = mission.projectiles()[0] else {
        panic!("Castle cast must create a build projectile");
    };
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::CastleProjectileSpawned {
            audio_site: crate::MissionAudioSite::InitialCastleLaunch,
            sound_id: CASTLE_PROJECTILE_SOUND,
            source_entity_index,
            position,
            ..
        } if *source_entity_index == projectile.source_entity_index
            && *position == projectile.position
    )));
    projectile
}

fn assert_castle_hand_launch_contract(
    template: &Level1MissionTemplate,
    player: &FlightState,
) -> CastleBuildProjectile {
    let left = cast_castle_from_hand(template, player, SpellFireSource::Left);
    let right = cast_castle_from_hand(template, player, SpellFireSource::Right);
    assert_eq!(
        left.position,
        Position {
            x: 19_744,
            y: 20_000,
            z: 2_100,
        }
    );
    assert_eq!(
        right.position,
        Position {
            x: 20_256,
            y: 20_000,
            z: 2_100,
        }
    );
    assert_ne!(left.position, right.position);
    assert_eq!(
        left.target,
        Position {
            x: 20_000,
            y: 15_904,
            z: 0,
        }
    );
    assert_eq!(right.target, left.target);
    assert_eq!(left.owner_entity_index, player.entity_index);
    assert_eq!(left.speed, CASTLE_PROJECTILE_SPEED);
    assert_eq!(left.life_ticks, CASTLE_PROJECTILE_LIFETIME_TICKS);
    assert_eq!(
        legacy_sqrt(squared_wrapping_xy_distance(player.position, left.target)),
        u32::from(CASTLE_PROJECTILE_TARGET_DISTANCE.cast_unsigned())
    );

    let mut obstructed = template.session(10_000, 1_000);
    enable_castle_holder(&mut obstructed);
    assert!(obstructed.cast_initial_castle(&CastleHandProbeWorld, player, 0));
    let Level1Projectile::CastleBuild(obstructed_projectile) = obstructed.projectiles()[0] else {
        panic!("obstructed Castle cast must create a build projectile");
    };
    assert_eq!(
        obstructed_projectile.position,
        Position {
            x: 20_000,
            y: 20_000,
            z: 2_100,
        },
        "the side terrain probe runs before +100 and reverts the blocked hand offset"
    );
    left
}

fn existing_castle_mission(
    template: &Level1MissionTemplate,
    player: &FlightState,
    castle_position: Position,
    free_stack: &[u16],
) -> Level1MissionState {
    let mut mission = template.session(10_000, 1_000);
    enable_castle_holder(&mut mission);
    mission.arena.pool = Level1SourcePool::from_free_stack(free_stack).unwrap();
    let holder_index = mission
        .actors
        .iter()
        .position(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    let holder_authored_index = mission.actors[holder_index].authored_index;
    mission.actors[holder_index].source_entity_index = 600;
    mission.arena.pool.occupants[600] = Some(SourceOccupant::Authored(holder_authored_index));
    mission.arena.pool.disabled[600] = false;
    bind_dynamic_source_record(
        &mut mission.arena.slots,
        600,
        SourceOccupant::Authored(holder_authored_index),
        mission.global_rng,
    );
    for allocation in &mut mission.authored_allocations {
        allocation.consumed = true;
    }
    if let Some(allocation) = mission
        .authored_allocations
        .iter_mut()
        .find(|allocation| allocation.authored_index == holder_authored_index)
    {
        allocation.source_entity_index = 600;
        allocation.state = AuthoredAllocationState::Active;
        allocation.consumed = true;
    }
    mission.castle_exists = true;
    mission.castle_source_entity_index = 500;
    mission.castle_presentation_id = 77;
    mission.castle_owner_entity_index = player.entity_index;
    mission.castle_action = CASTLE_ROOT_ACTION;
    mission.castle_build_state = 1;
    mission.castle_level = 1;
    mission.castle_position = castle_position;
    mission.castle_life = CASTLE_STAGE_ONE_LIFE;
    mission.castle_max_life = CASTLE_STAGE_ONE_LIFE;
    mission.castle_association_owner_entity_index = 0;
    mission.castle_association_timer = 0;
    mission.arena.pool.occupants[500] =
        Some(SourceOccupant::CastleRoot(mission.castle_presentation_id));
    bind_dynamic_source_record(
        &mut mission.arena.slots,
        mission.castle_source_entity_index,
        SourceOccupant::CastleRoot(mission.castle_presentation_id),
        mission.global_rng,
    );
    mission
}

fn assert_real_castle_association_row(
    mission: &Level1MissionState,
    association: CastleAssociationEffect,
) {
    assert_eq!(
        mission.arena.pool.occupant(association.source_entity_index),
        Some(SourceOccupant::CastleAssociation(association.id))
    );
    assert_eq!(
        (
            mission.arena.slots[usize::from(association.source_entity_index)].class,
            mission.arena.slots[usize::from(association.source_entity_index)].model,
            mission.arena.slots[usize::from(association.source_entity_index)].action,
        ),
        (
            CASTLE_ASSOCIATION_CLASS,
            CASTLE_ASSOCIATION_MODEL,
            CASTLE_ASSOCIATION_ACTION,
        ),
        "10/43/45 occupies a real bounded source row, not folded Castle state"
    );
}

fn assert_castle_projectile_source_view(
    mission: &Level1MissionState,
    projectile: CastleBuildProjectile,
) {
    let view = mission
        .complete_turn_start_source_views(&[])
        .into_iter()
        .find(|view| view.source_entity_index == projectile.source_entity_index)
        .unwrap();
    assert_eq!(
        (
            view.target_entity_index,
            view.collision_half_width,
            view.collision_half_depth,
            view.collision_vertical_offset,
            view.collision_half_height,
        ),
        (
            mission.castle_source_entity_index,
            CASTLE_PROJECTILE_COLLISION_HALF_WIDTH,
            CASTLE_PROJECTILE_COLLISION_HALF_WIDTH,
            CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET,
            CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT,
        ),
        "the class-9 Castle projectile view projects word_0x96 and its type-row collision shape"
    );
}

fn assert_castle_association_source_views(
    mission: &Level1MissionState,
    player: &FlightState,
    association: CastleAssociationEffect,
) {
    let source_views = mission.complete_turn_start_source_views(&[]);
    let castle_view = source_views
        .iter()
        .find(|view| view.source_entity_index == mission.castle_source_entity_index)
        .unwrap();
    assert_eq!(castle_view.linked_entity_index, player.entity_index);
    let association_view = source_views
        .iter()
        .find(|view| view.source_entity_index == association.source_entity_index)
        .unwrap();
    assert_eq!(
        (
            association_view.owner_entity_index,
            association_view.target_entity_index,
            association_view.collision_half_width,
            association_view.collision_half_depth,
            association_view.collision_vertical_offset,
            association_view.collision_half_height,
        ),
        (
            player.entity_index,
            0,
            CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH,
            CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH,
            CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET,
            CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT,
        ),
        "10/43/45 projects its owner and collision shape without inventing a Castle target"
    );
}

fn assert_castle_association_reclaim_hash(
    mission: &mut Level1MissionState,
    association: CastleAssociationEffect,
) {
    let association_hash = mission.source_arena_hash_v1();
    let mut changed_association = mission.clone();
    changed_association.castle_association_timer -= 1;
    assert_ne!(
        changed_association.source_arena_hash_v1(),
        association_hash,
        "future-affecting live Castle association state participates in the hash"
    );
    let association_slot = association.source_entity_index;
    let mut without_dead_history = mission.clone();
    without_dead_history.castle_associations.clear();
    assert_ne!(
        without_dead_history.source_arena_hash_v1(),
        association_hash,
        "the disabled typed payload remains authoritative until next-turn reclamation"
    );
    mission.begin_source_turn();
    without_dead_history.begin_source_turn();
    assert!(mission.castle_associations().is_empty());
    assert_eq!(mission.arena.pool.occupant(association_slot), None);
    assert!(mission.arena.pool.free_stack.contains(&association_slot));
    let cleared_record = mission.arena.slots[usize::from(association_slot)];
    assert_eq!(
        (
            cleared_record.active,
            cleared_record.class,
            cleared_record.model,
            cleared_record.action,
            cleared_record.phase,
            cleared_record.entity_rng,
            cleared_record.control_flags,
        ),
        (false, 0, 0, 0, 0, 0, 0),
        "next-turn reclamation clears the disabled 10/43/45 source record"
    );
    assert!(
        mission
            .complete_turn_start_source_views(&[])
            .iter()
            .all(|view| view.source_entity_index != association_slot)
    );
    assert_eq!(
        mission.source_arena_hash_v1(),
        without_dead_history.source_arena_hash_v1(),
        "reclaimed action-45 history is hash-neutral"
    );
}

fn assert_castle_association_scheduling(
    template: &Level1MissionTemplate,
    player: &FlightState,
    castle_position: Position,
) {
    let mut later_slot = existing_castle_mission(template, player, castle_position, &[900, 200]);
    later_slot.step_with_spells(&FlatWorld, player, false, false, Some(0));
    assert!(later_slot.castle_associations().is_empty());
    let Level1Projectile::CastleBuild(first_flight) = later_slot.projectiles()[0] else {
        panic!("existing-Castle cast remains a Castle projectile in flight");
    };
    assert_eq!(
        first_flight.position,
        Position {
            x: castle_position.x,
            y: 19_616,
            z: castle_position.z,
        }
    );
    assert_ne!(first_flight.position, castle_position);
    assert_castle_projectile_source_view(&later_slot, first_flight);
    let mut collision_turn = 0;
    for turn in 2..=12 {
        later_slot.step_with_spells(&FlatWorld, player, false, false, None);
        if !later_slot.castle_associations().is_empty() {
            collision_turn = turn;
            break;
        }
    }
    assert_eq!(
        collision_turn, 7,
        "strict AABB collision follows real flight"
    );
    assert_eq!(later_slot.castle_associations().len(), 1);
    let association = later_slot.castle_associations()[0];
    assert_eq!(association.source_entity_index, 900);
    assert_eq!(association.owner_entity_index, player.entity_index);
    assert_eq!(association.position, later_slot.castle_position);
    assert_eq!(association.life, CASTLE_ASSOCIATION_LIFE - 1);
    assert_eq!(association.update_count, 1);
    assert!(association.collision_attempted);
    assert!(!association.active);
    assert_real_castle_association_row(&later_slot, association);
    assert!(
        later_slot.arena.pool.disabled[usize::from(association.source_entity_index)],
        "a higher association slot dispatches and despawns later in the same source turn"
    );
    assert_eq!(
        later_slot.castle_association_owner_entity_index,
        player.entity_index
    );
    assert_eq!(
        later_slot.castle_association_timer,
        CASTLE_ASSOCIATION_COLLISION_TIMER
    );
    assert_castle_association_source_views(&later_slot, player, association);
    assert_castle_association_reclaim_hash(&mut later_slot, association);

    let mut earlier_slot = existing_castle_mission(template, player, castle_position, &[100, 900]);
    for turn in 1..=7 {
        earlier_slot.step_with_spells(&FlatWorld, player, false, false, (turn == 1).then_some(0));
    }
    let pending = earlier_slot.castle_associations()[0];
    assert_eq!(pending.source_entity_index, 100);
    assert_eq!(pending.life, CASTLE_ASSOCIATION_LIFE);
    assert_eq!(pending.update_count, 0);
    assert!(!pending.collision_attempted);
    assert!(pending.active);
    let pending_submission = earlier_slot
        .source_sprite_dispositions(player)
        .expect("typed Castle-association source sprites")
        .into_iter()
        .find_map(|disposition| match disposition {
            SourceSpriteDisposition::Render(submission)
                if submission.source_entity_index == pending.source_entity_index =>
            {
                Some(submission)
            }
            _ => None,
        })
        .expect("live 10/43/45 reaches the production typed compositor");
    assert_eq!(
        (
            pending_submission.class,
            pending_submission.model,
            pending_submission.action,
            pending_submission.render_parameter_index,
            pending_submission.base_tmap,
            pending_submission.render_mode,
            pending_submission.logical_height,
        ),
        (10, 43, 45, 41, 54, 21, 250)
    );
    let pending_hash = earlier_slot.source_arena_hash_v1();
    let mut changed_pending = earlier_slot.clone();
    changed_pending.castle_associations[0].life -= 1;
    assert_ne!(
        changed_pending.source_arena_hash_v1(),
        pending_hash,
        "live action-45 payload remains hash-sensitive before dispatch and reclaim"
    );
    assert_eq!(earlier_slot.castle_association_owner_entity_index, 0);
    assert_eq!(earlier_slot.castle_association_timer, 0);
    assert!(
        !earlier_slot.arena.pool.disabled[usize::from(pending.source_entity_index)],
        "an association allocated behind the ascending cursor waits for the next turn"
    );
    earlier_slot.step_with_spells(&FlatWorld, player, false, false, None);
    let dispatched = earlier_slot.castle_associations()[0];
    assert_eq!(dispatched.life, CASTLE_ASSOCIATION_LIFE - 1);
    assert_eq!(dispatched.update_count, 1);
    assert!(dispatched.collision_attempted);
    assert!(!dispatched.active);
    assert_eq!(
        earlier_slot.castle_association_owner_entity_index,
        player.entity_index
    );
}

fn assert_castle_association_allocation_retry(
    template: &Level1MissionTemplate,
    player: &FlightState,
    castle_position: Position,
) {
    let mut exhausted = existing_castle_mission(template, player, castle_position, &[200]);
    for turn in 1..=7 {
        exhausted.step_with_spells(&FlatWorld, player, false, false, (turn == 1).then_some(0));
    }
    assert!(exhausted.castle_associations().is_empty());
    assert_eq!(exhausted.castle_holder_active_value(), 0);
    let Level1Projectile::CastleBuild(retrying) = exhausted.projectiles()[0] else {
        panic!("existing-Castle cast remains a Castle projectile");
    };
    assert!(retrying.active);
    assert_eq!(
        retrying.association_target_entity_index,
        exhausted.castle_source_entity_index
    );
    exhausted.arena.pool.occupants[900] = None;
    exhausted.arena.pool.disabled[900] = false;
    exhausted.arena.pool.replaceable[900] = false;
    exhausted.arena.pool.free_stack.push(900);
    exhausted.arena.slots[900].active = false;
    exhausted.step_with_spells(&FlatWorld, player, false, false, None);
    assert_eq!(
        exhausted.castle_associations().len(),
        1,
        "free stack {:?}, projectile {:?}",
        exhausted.arena.pool.free_stack,
        (
            exhausted.projectiles(),
            exhausted.arena.pool.occupant(900),
            exhausted.arena.slots[900],
        )
    );
    assert!(
        exhausted.projectiles().is_empty(),
        "the retried projectile is retired only after its association allocation succeeds"
    );
    assert_eq!(
        exhausted.castle_association_owner_entity_index,
        player.entity_index
    );
    assert_eq!(
        exhausted.castle_association_timer,
        CASTLE_ASSOCIATION_COLLISION_TIMER
    );
    assert_eq!(exhausted.castle_holder_active_value(), 0);
}

fn assert_castle_terrain_and_expiry_impacts(
    template: &Level1MissionTemplate,
    player: &FlightState,
    castle_position: Position,
) {
    let mut terrain = existing_castle_mission(template, player, castle_position, &[900, 200]);
    terrain.step_with_spells(&CastleProjectileTerrainWorld, player, false, false, Some(0));
    let terrain_association = terrain.castle_associations()[0];
    assert_eq!(
        terrain_association.position,
        Position {
            x: castle_position.x,
            y: 19_616,
            z: 2_500,
        }
    );
    assert!(terrain_association.collision_attempted);
    assert!(!terrain_association.active);
    assert_eq!(terrain.castle_association_owner_entity_index, 0);
    assert_eq!(terrain.castle_association_timer, 0);
    assert_eq!(terrain.castle_holder_active_value(), 0);

    let mut expired = existing_castle_mission(template, player, castle_position, &[900, 200]);
    assert!(expired.cast_initial_castle(&FlatWorld, player, 0));
    let Level1Projectile::CastleBuild(projectile) = &mut expired.projectiles[0] else {
        panic!("expiry fixture creates a Castle projectile");
    };
    projectile.life_ticks = 0;
    expired.step_with_spells(&FlatWorld, player, false, false, None);
    let expiry_association = expired.castle_associations()[0];
    assert_eq!(expiry_association.position.y, 19_616);
    assert!(expiry_association.collision_attempted);
    assert_eq!(expired.castle_association_owner_entity_index, 0);
    assert_eq!(expired.castle_association_timer, 0);
    assert_eq!(expired.castle_holder_active_value(), 0);
}

fn assert_castle_link_loss_falls_back(
    template: &Level1MissionTemplate,
    player: &FlightState,
    castle_position: Position,
) {
    let mut mission = existing_castle_mission(template, player, castle_position, &[900, 200]);
    assert!(mission.cast_initial_castle(&FlatWorld, player, 0));
    let Level1Projectile::CastleBuild(initial) = mission.projectiles()[0] else {
        panic!("link-loss fixture creates a Castle projectile");
    };
    mission.castle_exists = false;
    mission.step_with_spells(&FlatWorld, player, false, false, None);
    let Level1Projectile::CastleBuild(fallback) = mission.projectiles()[0] else {
        panic!("missing link falls through as a live Castle projectile");
    };
    assert_eq!(fallback.association_target_entity_index, 0);
    assert!(fallback.placement_checked);
    assert_eq!(fallback.position, initial.position);
    assert!(mission.castle_associations().is_empty());
    assert_ne!(mission.castle_holder_active_value(), 0);
    mission.step_with_spells(&FlatWorld, player, false, false, None);
    let Level1Projectile::CastleBuild(moving) = mission.projectiles()[0] else {
        panic!("ordinary Castle placement path remains active after fallback");
    };
    assert_ne!(moving.position, initial.position);
}

#[test]
fn castle_cast_uses_exact_cost_holder_and_projectile_constants() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let player = castle_test_player();

    let mut insufficient = template.session(10_000, 999);
    enable_castle_holder(&mut insufficient);
    assert!(!insufficient.cast_initial_castle(&FlatWorld, &player, 0));
    assert_eq!(insufficient.player_mana, 999);
    assert!(insufficient.projectiles().is_empty());

    let left = assert_castle_hand_launch_contract(&template, &player);
    let castle_position = Position {
        x: left.position.x,
        y: 16_000,
        z: left.position.z,
    };
    assert_castle_association_scheduling(&template, &player, castle_position);
    assert_castle_association_allocation_retry(&template, &player, castle_position);
    assert_castle_terrain_and_expiry_impacts(&template, &player, castle_position);
    assert_castle_link_loss_falls_back(&template, &player, castle_position);
}

fn castle_defense_fixture(
    template: &Level1MissionTemplate,
    player: &FlightState,
) -> CastleDefenseFixture {
    let mut defense = template.session(10_000, 1_000);
    defense.castle_exists = true;
    defense.castle_source_entity_index = 200;
    defense.castle_owner_entity_index = player.entity_index;
    defense.castle_position = Position {
        x: 101 << 8,
        y: 100 << 8,
        z: 64,
    };
    let controller_position = Position {
        x: 100 << 8,
        y: 100 << 8,
        z: 384,
    };
    let candidate_position = Position {
        x: 99 << 8,
        y: 97 << 8,
        z: 0,
    };
    let mut candidates = Vec::new();
    for (slot, class, model, source_id) in [
        (120_u16, 5_u8, 4_u8, 120_u16),
        (121_u16, 3_u8, 0_u8, 121_u16),
    ] {
        defense.arena.pool.occupants[usize::from(slot)] = Some(SourceOccupant::ImportedLive);
        defense.arena.pool.disabled[usize::from(slot)] = false;
        let record = SourceSlot {
            index: slot,
            active: true,
            class,
            model,
            action: 0,
            phase: u8::try_from(slot).expect("focused castle source slot fits u8"),
            entity_rng: slot,
            control_flags: 8,
        };
        defense.arena.slots[usize::from(slot)] = record;
        let mut view = SourceEntityView::imported_record(record);
        view.source_id = source_id;
        view.position = candidate_position;
        view.life = 100;
        view.max_life = 100;
        candidates.push(view);
        defense
            .arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: candidate_position.x,
                y: candidate_position.y,
            })
            .unwrap();
    }
    let controller_slot = defense
        .spawn_castle_defense_controller(controller_position, player.entity_index)
        .unwrap();
    CastleDefenseFixture {
        defense,
        candidates,
        controller_slot,
        controller_position,
        candidate_position,
    }
}

fn exercise_castle_defense_positive_path(fixture: &mut CastleDefenseFixture, player: &FlightState) {
    let defense = &mut fixture.defense;
    defense.begin_source_turn_at(player.position);
    defense.arena.slots[usize::from(fixture.controller_slot)].phase = 0;
    defense
        .castle_defense_controllers
        .iter_mut()
        .find(|controller| controller.source_entity_index == fixture.controller_slot)
        .unwrap()
        .action_state = 3;
    defense.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        &fixture.candidates,
        fixture.controller_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let controller = defense.castle_defense_controllers()[0];
    assert_eq!(
        controller.target_entity_index, 121,
        "action 86 keeps the map-chain head although numeric/list/distance order disagrees"
    );
    assert_eq!(controller.action_state, 4);
    assert_eq!(
        &castle_defense_search_offsets()[..4],
        &[(-1, -3), (0, -3), (1, -3), (2, -3)],
        "SEARCH.DAT class three starts in decompressed row-major order"
    );
    for _ in 0..4 {
        defense.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            player,
            &fixture.candidates,
            fixture.controller_slot,
            false,
            false,
            None,
            0,
            0,
        );
    }
    defense.arena.pool.free_stack.clear();
    defense.arena.pool.replaceable_stack.clear();
    defense.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        &fixture.candidates,
        fixture.controller_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(defense.castle_defense_controllers()[0].action_state, 8);
    assert!(defense.castle_defense_shots().is_empty());
    defense.arena.pool.occupants[900] = None;
    defense.arena.pool.disabled[900] = false;
    defense.arena.pool.replaceable[900] = false;
    defense.arena.pool.free_stack.push(900);
    defense.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        &fixture.candidates,
        fixture.controller_slot,
        false,
        false,
        None,
        0,
        0,
    );
    let shot = defense.castle_defense_shots()[0];
    assert_eq!(shot.source_entity_index, 900);
    assert_eq!(shot.target_entity_index, 121);
    assert!(matches!(
        (shot.spell_family, shot.subspell),
        (0, 1 | 2) | (7, 0 | 1) | (9, 0)
    ));
    assert!(defense.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::CastleDefenseShot {
            controller_entity_index,
            target_entity_index: 121,
            projectile_entity_index: 900,
            ..
        } if *controller_entity_index == fixture.controller_slot
    )));
}

fn assert_castle_defense_choice_profiles_reach_production_dispatch(
    template: &Level1MissionTemplate,
    player: &FlightState,
) {
    let generated = generated_source_sprite_census();
    for (ordinal, expected) in generated_castle_defense_outcomes(&generated)
        .into_iter()
        .enumerate()
    {
        let spell_family = u8::try_from(generated_i64(expected, "spell_family")).unwrap();
        let subspell = u8::try_from(generated_i64(expected, "subspell")).unwrap();
        let entity_class = u8::try_from(generated_i64(expected, "entity_class")).unwrap();
        let entity_model = u8::try_from(generated_i64(expected, "entity_model")).unwrap();
        let entity_action = u8::try_from(generated_i64(expected, "entity_action")).unwrap();
        let xclass = u8::try_from(generated_i64(expected, "xclass")).unwrap();
        let xmodel = u8::try_from(generated_i64(expected, "xmodel")).unwrap();
        let source_life_ticks =
            i16::try_from(generated_i64(expected, "source_life_ticks")).unwrap();
        let source_variant_byte =
            u8::try_from(generated_i64(expected, "source_variant_byte")).unwrap();
        let source_subspell_index =
            u16::try_from(generated_i64(expected, "source_subspell_index")).unwrap();
        let entity_parameter_index =
            u16::try_from(generated_i64(expected, "entity_parameter_index")).unwrap();
        let particle_parameter_index =
            u16::try_from(generated_i64(expected, "particle_parameter_index")).unwrap();
        let base_tmap = u16::try_from(generated_i64(expected, "base_tmap")).unwrap();
        let render_mode = u8::try_from(generated_i64(expected, "render_mode")).unwrap();
        let logical_height = u16::try_from(generated_i64(expected, "logical_height")).unwrap();
        let movement_speed = i16::try_from(generated_i64(expected, "movement_speed")).unwrap();
        let mut fixture = castle_defense_fixture(template, player);
        let defense = &mut fixture.defense;
        let projectile_slot = 900_u16 + u16::try_from(ordinal).expect("five shot profiles fit u16");
        defense.arena.pool.free_stack.clear();
        defense.arena.pool.replaceable_stack.clear();
        defense.arena.pool.occupants[usize::from(projectile_slot)] = None;
        defense.arena.pool.disabled[usize::from(projectile_slot)] = false;
        defense.arena.pool.replaceable[usize::from(projectile_slot)] = false;
        defense.arena.pool.free_stack.push(projectile_slot);
        defense.begin_source_turn_at(player.position);
        {
            let controller = defense
                .castle_defense_controllers
                .iter_mut()
                .find(|controller| controller.source_entity_index == fixture.controller_slot)
                .unwrap();
            controller.action_state = 7;
            controller.target_entity_index = 121;
            controller.shot_family = spell_family;
            controller.shot_subspell = subspell;
            controller.shots_remaining = 1;
        }
        let views = defense.source_entity_views(player, &fixture.candidates);
        defense.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            player,
            &views,
            fixture.controller_slot,
            false,
            false,
            None,
            0,
            0,
        );

        let shot = defense
            .castle_defense_shots()
            .first()
            .copied()
            .expect("qualified action-86 allocation produces one concrete shot");
        assert_eq!(
            (
                shot.source_entity_index,
                shot.target_entity_index,
                shot.spell_family,
                shot.subspell,
                shot.entity_class,
                shot.entity_model,
                shot.entity_action,
                shot.xclass,
                shot.xmodel,
            ),
            (
                projectile_slot,
                121,
                spell_family,
                subspell,
                entity_class,
                entity_model,
                entity_action,
                xclass,
                xmodel,
            ),
            "choice ({}, {}) must keep the constructor tuple separate from xclass/xmodel",
            spell_family,
            subspell
        );
        assert_eq!(
            (
                shot.source_life_ticks,
                shot.source_variant_byte,
                shot.source_subspell_index,
                shot.entity_parameter_index,
            ),
            (
                source_life_ticks,
                source_variant_byte,
                source_subspell_index,
                entity_parameter_index,
            ),
            "choice ({}, {}) must retain lifetime/subspell/constructor parameters",
            spell_family,
            subspell
        );
        assert_eq!(
            (
                shot.particle_parameter_index,
                shot.base_tmap,
                shot.render_mode,
                shot.logical_height,
                shot.speed,
            ),
            (
                particle_parameter_index,
                base_tmap,
                render_mode,
                logical_height,
                movement_speed,
            ),
            "choice ({}, {}) must retain its complete sprite-data profile",
            spell_family,
            subspell
        );
        let submission = defense
            .source_sprite_dispositions(player)
            .expect("typed castle-defense source sprites")
            .into_iter()
            .find_map(|disposition| match disposition {
                SourceSpriteDisposition::Render(submission)
                    if submission.source_entity_index == projectile_slot =>
                {
                    Some(submission)
                }
                _ => None,
            })
            .expect("concrete action-86 shot reaches the production typed compositor");
        assert_eq!(
            (
                submission.class,
                submission.model,
                submission.action,
                submission.xclass,
                submission.xmodel,
                submission.render_parameter_index,
                submission.base_tmap,
                submission.render_mode,
                submission.logical_height,
            ),
            (
                entity_class,
                entity_model,
                entity_action,
                xclass,
                xmodel,
                particle_parameter_index,
                base_tmap,
                render_mode,
                logical_height,
            ),
            "choice ({spell_family}, {subspell}) must preserve its real allocation tuple through production presentation"
        );
        if ordinal == 0 {
            let source_hash = defense.source_arena_hash_v1();
            let mut changed_xmodel = defense.clone();
            changed_xmodel.castle_defense_shots[0].xmodel ^= 1;
            assert_ne!(
                changed_xmodel.source_arena_hash_v1(),
                source_hash,
                "future compositor input xmodel must remain authoritative-hash sensitive"
            );
        }
        let record = defense.source_slots()[usize::from(projectile_slot)];
        assert_eq!(
            (
                record.active,
                record.class,
                record.model,
                record.action,
                record.control_flags,
            ),
            (true, entity_class, entity_model, entity_action, 8,)
        );
        let source_view = defense
            .source_entity_views(player, &fixture.candidates)
            .into_iter()
            .find(|view| view.source_entity_index == projectile_slot)
            .expect("concrete shot projects into the complete source arena");
        assert_eq!(
            (
                source_view.class,
                source_view.model,
                source_view.action,
                source_view.life,
                source_view.max_life,
                source_view.actual_speed,
                source_view.owner_entity_index,
                source_view.target_entity_index,
            ),
            (
                entity_class,
                entity_model,
                entity_action,
                i32::from(source_life_ticks),
                i32::from(source_life_ticks),
                movement_speed,
                player.entity_index,
                121,
            )
        );
        assert!(
            defense
                .arena
                .map_chains
                .entity_chain(
                    fixture.controller_position.x.to_le_bytes()[1],
                    fixture.controller_position.y.to_le_bytes()[1],
                )
                .contains(&projectile_slot),
            "the concrete shot must join the source map chain"
        );
        assert!(defense.events().iter().any(|event| matches!(
            event,
            Level1MissionEvent::CastleDefenseShot {
                projectile_entity_index,
                spell_family: event_spell_family,
                subspell: event_subspell,
                ..
            } if *projectile_entity_index == projectile_slot
                && *event_spell_family == spell_family
                && *event_subspell == subspell
        )));
        let sound_index = defense
            .events()
            .iter()
            .position(|event| {
                matches!(
                    event,
                    Level1MissionEvent::MissionSound {
                        audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                        sound_id,
                        source_entity_index,
                        position,
                        ..
                    } if *sound_id == u16::try_from(generated_i64(expected, "sound_id")).unwrap()
                        && *source_entity_index == defense.castle_source_entity_index
                        && *position == defense.castle_position
                )
            })
            .expect("first action-86 shot emits from its Castle root");
        let shot_index = defense
            .events()
            .iter()
            .position(|event| {
                matches!(
                    event,
                    Level1MissionEvent::CastleDefenseShot {
                        projectile_entity_index,
                        ..
                    } if *projectile_entity_index == projectile_slot
                )
            })
            .unwrap();
        assert!(
            sound_index < shot_index,
            "source emits sound before journaling the typed shot"
        );
    }
}

fn assert_castle_defense_unknown_choice_is_atomic(
    template: &Level1MissionTemplate,
    player: &FlightState,
) {
    let mut fixture = castle_defense_fixture(template, player);
    let mut controller = fixture.defense.castle_defense_controllers[0];
    controller.action_state = 8;
    controller.target_entity_index = 121;
    controller.shot_family = 7;
    controller.shot_subspell = 2;
    controller.shots_remaining = 1;

    let before_state = fixture.defense.clone();
    let before_controller = controller;
    assert_eq!(
        fixture
            .defense
            .fire_castle_defense_shot(&mut controller)
            .unwrap_err(),
        CastleDefenseShotError::UnknownChoice {
            spell_family: 7,
            subspell: 2,
        }
    );
    assert_eq!(
        fixture.defense, before_state,
        "unknown castle choice must not mutate the source pool/slots/map chain, shots, events, RNG, or next ID"
    );
    assert_eq!(
        controller, before_controller,
        "unknown castle choice must not mutate the firing controller"
    );

    fixture.defense.castle_defense_controllers[0] = controller;
    let before_dispatch = fixture.defense.clone();
    fixture
        .defense
        .step_castle_defense_slot(&FlatWorld, fixture.controller_slot);
    assert_eq!(
        fixture.defense, before_dispatch,
        "the production action-86 caller must treat an unknown choice as an atomic no-op"
    );
}

fn assert_castle_defense_rejects_invalid_targets(
    fixture: &CastleDefenseFixture,
    player: &FlightState,
) {
    for (life, control_flags, label) in [
        (-1, 0_u32, "dead target"),
        (100, SOURCE_DISABLED_FLAG, "disabled target"),
    ] {
        let mut invalid = fixture.defense.clone();
        let before_shots = invalid.castle_defense_shots().len();
        let mut invalid_views = fixture.candidates.clone();
        let target = invalid_views
            .iter_mut()
            .find(|view| view.source_entity_index == 121)
            .unwrap();
        target.life = life;
        target.control_flags = control_flags;
        invalid.refresh_source_turn_entity(player, 121, Some(*target));
        invalid.castle_defense_controllers[0].action_state = 8;
        invalid.castle_defense_controllers[0].target_entity_index = 121;
        invalid.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            player,
            &invalid_views,
            fixture.controller_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert_eq!(
            (
                invalid.castle_defense_controllers()[0].action_state,
                invalid.castle_defense_controllers()[0].target_entity_index,
                invalid.castle_defense_shots().len(),
            ),
            (1, 0, before_shots),
            "{label} fails the production action-86 firing validation"
        );
    }
}

fn assert_castle_defense_rejects_unqualified_candidates(
    template: &Level1MissionTemplate,
    player: &FlightState,
    controller_position: Position,
    candidate_position: Position,
) {
    let mut no_target = template.session(10_000, 1_000);
    let no_target_slot = no_target
        .spawn_castle_defense_controller(controller_position, player.entity_index)
        .unwrap();
    let mut rejected_views = Vec::new();
    for (slot, class, model, source_id, active, position) in [
        (130_u16, 3_u8, 2_u8, 130_u16, true, candidate_position),
        (131, 5, 22, 131, true, candidate_position),
        (132, 3, 0, player.entity_index, true, candidate_position),
        (133, 3, 0, 133, false, candidate_position),
        (
            134,
            3,
            0,
            134,
            true,
            Position {
                x: controller_position.x.wrapping_add(20 << 8),
                ..candidate_position
            },
        ),
    ] {
        no_target.arena.pool.occupants[usize::from(slot)] = Some(SourceOccupant::ImportedLive);
        no_target.arena.pool.disabled[usize::from(slot)] = false;
        let record = SourceSlot {
            index: slot,
            active: true,
            class,
            model,
            action: 0,
            phase: u8::try_from(slot).expect("focused castle source slot fits u8"),
            entity_rng: slot,
            control_flags: 8,
        };
        no_target.arena.slots[usize::from(slot)] = record;
        let mut view = SourceEntityView::imported_record(record);
        view.source_id = source_id;
        view.active = active;
        view.position = position;
        view.life = 100;
        view.max_life = 100;
        rejected_views.push(view);
        no_target
            .arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .unwrap();
    }
    no_target.begin_source_turn_at(player.position);
    no_target.arena.slots[usize::from(no_target_slot)].phase = 0;
    no_target.castle_defense_controllers[0].action_state = 3;
    no_target.dispatch_source_slot_with_views_and_look(
        &FlatWorld,
        player,
        &rejected_views,
        no_target_slot,
        false,
        false,
        None,
        0,
        0,
    );
    assert_eq!(no_target.castle_defense_controllers()[0].action_state, 3);
    assert_eq!(
        no_target.castle_defense_controllers()[0].target_entity_index,
        0
    );
}

#[test]
fn accepted_castle_activation_reaches_the_handler_with_its_reset_timer() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.has_castle_spell = true;
    let holder = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    holder.active = true;
    holder.collected = true;
    holder.action = 6;
    holder.state_value = i32::from(CASTLE_HOLDER_ACTIVATION_TICKS);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        ..FlightState::default()
    };

    mission.step_with_spells(&FlatWorld, &player, false, false, Some(0));

    assert!(matches!(
        mission.projectiles().first(),
        Some(Level1Projectile::CastleBuild(_))
    ));
    assert_eq!(mission.player_mana, 0);

    let mut fixture = castle_defense_fixture(&template, &player);
    exercise_castle_defense_positive_path(&mut fixture, &player);
    assert_castle_defense_choice_profiles_reach_production_dispatch(&template, &player);
    assert_castle_defense_unknown_choice_is_atomic(&template, &player);

    assert_castle_defense_rejects_invalid_targets(&fixture, &player);
    assert_castle_defense_rejects_unqualified_candidates(
        &template,
        &player,
        fixture.controller_position,
        fixture.candidate_position,
    );
}

#[test]
fn castle_defense_first_shot_audio_covers_every_profile_and_second_shots_are_silent() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        ..FlightState::default()
    };
    for (spell_family, subspell, sound_id) in [
        (0_u8, 1_u8, 9_u16),
        (7, 0, 23),
        (7, 1, 9),
        (0, 2, 9),
        (9, 0, 15),
    ] {
        let mut fixture = castle_defense_fixture(&template, &player);
        let defense = &mut fixture.defense;
        defense.arena.pool.free_stack.clear();
        defense.arena.pool.replaceable_stack.clear();
        for slot in [900_u16, 901_u16] {
            defense.arena.pool.occupants[usize::from(slot)] = None;
            defense.arena.pool.disabled[usize::from(slot)] = false;
            defense.arena.pool.replaceable[usize::from(slot)] = false;
            defense.arena.pool.free_stack.push(slot);
        }
        defense.begin_source_turn_at(player.position);
        let controller = defense
            .castle_defense_controllers
            .iter_mut()
            .find(|controller| controller.source_entity_index == fixture.controller_slot)
            .unwrap();
        controller.action_state = 7;
        controller.target_entity_index = 121;
        controller.shot_family = spell_family;
        controller.shot_subspell = subspell;
        controller.shots_remaining = 2;
        let views = defense.source_entity_views(&player, &fixture.candidates);

        defense.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            fixture.controller_slot,
            false,
            false,
            None,
            0,
            0,
        );
        let first_events = defense.events().to_vec();
        let sound_index = first_events
            .iter()
            .position(|event| {
                matches!(
                    event,
                    Level1MissionEvent::MissionSound {
                        audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                        sound_id: event_sound,
                        source_entity_index,
                        position,
                        ..
                    } if *event_sound == sound_id
                        && *source_entity_index == defense.castle_source_entity_index
                        && *position == defense.castle_position
                )
            })
            .expect("first shot emits from the Castle root");
        let shot_index = first_events
            .iter()
            .position(|event| matches!(event, Level1MissionEvent::CastleDefenseShot { .. }))
            .unwrap();
        assert!(sound_index < shot_index);

        defense.events.clear();
        defense.dispatch_source_slot_with_views_and_look(
            &FlatWorld,
            &player,
            &views,
            fixture.controller_slot,
            false,
            false,
            None,
            0,
            0,
        );
        assert!(defense.events().iter().all(|event| !matches!(
            event,
            Level1MissionEvent::MissionSound {
                audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                ..
            }
        )));
    }
}

#[test]
fn castle_root_resamples_deformed_ground_during_and_after_construction() {
    let mut boundary_20_rng = 3;
    assert_eq!(
        crate::native_world::reduce_house_height(100, 10, &mut boundary_20_rng),
        90
    );
    assert_eq!(boundary_20_rng, 37_570);
    let mut boundary_21_rng = 20;
    assert_eq!(
        crate::native_world::reduce_house_height(100, 10, &mut boundary_21_rng),
        108
    );
    assert_eq!(
        boundary_21_rng, 14_898,
        "21 consumes the source branch's second RNG draw"
    );

    let mut terrain_remove = qualified_house_state();
    terrain_remove.action = crate::house::HOUSE_TERRAIN_REMOVE_ACTION;
    terrain_remove.life = 1;
    assert!(terrain_remove.dispatch_build_entry(&FlatWorld));
    assert!(!terrain_remove.active);

    let mut terrain_to_neutral_house = qualified_house_state();
    terrain_to_neutral_house.action = crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION;
    terrain_to_neutral_house.life = 1;
    terrain_to_neutral_house.owner_entity_index = 0;
    terrain_to_neutral_house.control_flags &= !1;
    assert!(
        terrain_to_neutral_house.dispatch_build_entry(&RaisedMaterialWorld {
            ground_height: 736,
            material_mask: 0,
        })
    );
    assert_eq!(
        terrain_to_neutral_house.action,
        crate::house::HOUSE_LIVE_ACTION
    );
    assert_eq!(terrain_to_neutral_house.control_flags & 1, 1);
    assert_eq!(terrain_to_neutral_house.position.z, 736);

    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.castle_exists = true;
    mission.castle_source_entity_index = 50;
    mission.castle_position = Position {
        x: 20_000,
        y: 20_000,
        z: 0,
    };
    mission.castle_action = CASTLE_ROOT_ACTION;
    mission.castle_build_state = 4;
    mission.step_castle_root_slot(
        &RaisedMaterialWorld {
            ground_height: 640,
            material_mask: 0,
        },
        50,
    );
    assert_eq!(mission.castle_position.z, 640);

    mission.castle_action = 4;
    mission.castle_level = 0;
    mission.step_castle_root_slot(
        &RaisedMaterialWorld {
            ground_height: 896,
            material_mask: 0,
        },
        50,
    );
    assert_eq!(mission.castle_position.z, 896);
}

#[test]
fn castle_even_phase_absorbs_only_the_first_overlapping_owned_sphere() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    let castle = mission.castle_position;
    let neutral = mission
        .spawn_mana_sphere_from_death(&FlatWorld, 50, castle, 0, 50, 100, 0)
        .unwrap();
    let first_owned = mission
        .spawn_mana_sphere_from_death(&FlatWorld, 51, castle, 0, 51, 200, 152)
        .unwrap();
    let second_owned = mission
        .spawn_mana_sphere_from_death(&FlatWorld, 52, castle, 0, 52, 300, 152)
        .unwrap();
    mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
    mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
    assert_eq!(mission.castle_mana, 200);
    assert!(
        mission
            .mana_spheres
            .iter()
            .find(|sphere| sphere.id == first_owned)
            .unwrap()
            .pending_delete
    );
    for retained in [neutral, second_owned] {
        assert!(
            !mission
                .mana_spheres
                .iter()
                .find(|sphere| sphere.id == retained)
                .unwrap()
                .pending_delete
        );
    }
}

#[test]
fn castle_overflow_splits_floor_shares_and_keeps_the_integer_remainder() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        152,
    );
    mission.castle_mana = mission.castle_mana_capacity + 2_401;
    mission.arena.slots[usize::from(mission.castle_source_entity_index)].phase = 2;
    mission.step_castle_root_slot(&FlatWorld, mission.castle_source_entity_index);
    assert_eq!(mission.castle_mana, mission.castle_mana_capacity + 1);
    let overflow = mission
        .mana_spheres
        .iter()
        .filter(|sphere| sphere.active)
        .collect::<Vec<_>>();
    assert_eq!(overflow.len(), 2);
    assert!(overflow.iter().all(|sphere| {
        sphere.mana == 1_200
            && sphere.owner_entity_index == 152
            && sphere.velocity_x == 0
            && sphere.velocity_y == 0
            && sphere.phase == sphere.source_entity_index as u8
    }));
}

#[test]
fn invalid_castle_footprint_rejects_without_creating_a_structure() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.has_castle_spell = true;
    let holder = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    holder.active = true;
    holder.collected = true;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 2_000,
        },
        ..FlightState::default()
    };
    assert!(mission.cast_initial_castle(&InvalidCastleTileWorld, &player, 0));
    mission.step_projectiles(&InvalidCastleTileWorld, &player);
    assert!(!mission.castle_exists);
    assert_eq!(mission.castle_holder_active_value(), 0);
    assert!(
        mission
            .events()
            .iter()
            .any(|event| matches!(event, Level1MissionEvent::CastlePlacementRejected { .. }))
    );
}

fn assert_castle_blocker_order_wrap_and_boundary() {
    let candidate = Position {
        x: 0,
        y: 10_000,
        z: 500,
    };
    let castle = CastlePlacementBlocker {
        source_entity_index: 12,
        position: Position {
            x: 65_535,
            y: 10_000,
            z: -2_000,
        },
        half_x: 0,
        half_y: 0,
    };
    let building = CastlePlacementBlocker {
        source_entity_index: 34,
        position: candidate,
        half_x: 0,
        half_y: 0,
    };
    assert_eq!(
        castle_placement_rejection(&InvalidCastleTileWorld, candidate, &[castle], &[building]),
        Some(CastlePlacementRejection::CastleRoot(12))
    );
    assert_eq!(
        castle_placement_rejection(&InvalidCastleTileWorld, candidate, &[], &[building]),
        Some(CastlePlacementRejection::Building(34))
    );

    let inclusive = CastlePlacementBlocker {
        position: Position {
            x: candidate.x.wrapping_add(2_560),
            ..candidate
        },
        ..building
    };
    assert!(castle_blocker_overlaps(candidate, inclusive));
    let outside = CastlePlacementBlocker {
        position: Position {
            x: candidate.x.wrapping_add(2_561),
            ..candidate
        },
        ..building
    };
    assert!(!castle_blocker_overlaps(candidate, outside));
    let half_world = CastlePlacementBlocker {
        position: Position {
            x: 32_768,
            ..candidate
        },
        half_x: i16::MAX,
        ..building
    };
    assert!(castle_blocker_overlaps(candidate, half_world));
}

fn assert_historical_castle_landing_rejections(
    mission: &Level1MissionState,
    world: &crate::native_world::NativeWorld,
) {
    let old_landing = Position {
        x: 50_291,
        y: 43_928,
        z: 356,
    };
    let west_landing = Position {
        x: 48_249,
        y: 43_901,
        z: 356,
    };
    // The two ordinary-input probes reached different proximity switches
    // and therefore different source-slot assignments. Derive both house
    // footprints from their authored groups, then retain the observed
    // live source order so the regression identifies the exact blocker.
    let historical_blockers = [
        authored_house_blocker(mission, world, 19, 79),
        authored_house_blocker(mission, world, 17, 87),
    ];
    assert_eq!(
        castle_placement_rejection(world, old_landing, &[], &historical_blockers),
        Some(CastlePlacementRejection::Building(79))
    );
    assert_eq!(
        castle_placement_rejection(world, west_landing, &[], &historical_blockers),
        Some(CastlePlacementRejection::Building(87))
    );
}

fn chosen_castle_landing(world: &crate::native_world::NativeWorld) -> Position {
    Position {
        x: 49_920,
        y: 40_960,
        z: world.ground_height(Position {
            x: 49_920,
            y: 40_960,
            z: 0,
        }),
    }
}

fn assert_chosen_castle_landing_margin(
    mission: &Level1MissionState,
    world: &crate::native_world::NativeWorld,
    chosen_landing: Position,
) {
    assert_eq!(
        castle_placement_rejection(
            world,
            chosen_landing,
            &mission.initial_castle_blockers,
            &mission.initial_building_blockers,
        ),
        None
    );

    // The autopilot begins the accepted cast inside 700 world units and
    // at most two ordinary flight turns (64 units) can intervene. Prove a
    // conservative square around that origin remains outside every live
    // blocker and every signed map-angle rejection tile.
    for blocker in &mission.initial_building_blockers {
        let x_clearance = i32::from(
            blocker
                .position
                .x
                .wrapping_sub(chosen_landing.x)
                .cast_signed(),
        )
        .abs()
            - CAST_ORIGIN_SLOP
            - i32::from(blocker.half_x)
            - CASTLE_PLACEMENT_MARGIN;
        let y_clearance = i32::from(
            blocker
                .position
                .y
                .wrapping_sub(chosen_landing.y)
                .cast_signed(),
        )
        .abs()
            - CAST_ORIGIN_SLOP
            - i32::from(blocker.half_y)
            - CASTLE_PLACEMENT_MARGIN;
        assert!(
            x_clearance > 0 || y_clearance > 0,
            "chosen Castle origin lacks blocker margin: blocker={blocker:?} \
             x_clearance={x_clearance} y_clearance={y_clearance}"
        );
    }
    let slop = u16::try_from(CAST_ORIGIN_SLOP).unwrap();
    let min_tile_x = chosen_landing.x.wrapping_sub(slop).to_be_bytes()[0];
    let max_tile_x = chosen_landing.x.wrapping_add(slop).to_be_bytes()[0];
    let min_tile_y = chosen_landing.y.wrapping_sub(slop).to_be_bytes()[0];
    let max_tile_y = chosen_landing.y.wrapping_add(slop).to_be_bytes()[0];
    for tile_y in min_tile_y..=max_tile_y {
        for tile_x in min_tile_x..=max_tile_x {
            let representative = Position {
                x: u16::from(tile_x) << 8,
                y: u16::from(tile_y) << 8,
                z: chosen_landing.z,
            };
            assert_eq!(
                castle_placement_rejection(world, representative, &[], &[]),
                None,
                "chosen Castle origin reaches rejected terrain at {representative:?}"
            );
        }
    }
}

fn assert_castle_creation_from_chosen_landing(
    mission: &mut Level1MissionState,
    world: &crate::native_world::NativeWorld,
    chosen_landing: Position,
) {
    mission.has_castle_spell = true;
    let holder = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .expect("Level 1 Castle holder");
    holder.active = true;
    holder.collected = true;
    holder.action = 6;
    holder.state_value = i32::from(CASTLE_HOLDER_ACTIVATION_TICKS);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            z: chosen_landing.z.wrapping_add(1_200),
            ..chosen_landing
        },
        ..FlightState::default()
    };
    mission.step_with_spells(world, &player, false, false, Some(0));
    assert!(matches!(
        mission.projectiles().first(),
        Some(Level1Projectile::CastleBuild(_))
    ));
    for _ in 0..128 {
        if mission.castle_exists {
            break;
        }
        mission.step(world, &player);
    }
    assert!(mission.castle_exists);
}

#[test]
fn castle_placement_preserves_blocker_pass_order_wrap_and_inclusive_boundary() {
    assert_castle_blocker_order_wrap_and_boundary();
    let private = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load_with_owner_cache(
        private.join("generated/level1-export-m"),
        private.join("generated/level1-asset-closure.json"),
        private.join("generated/level1-unity-asset-cache"),
    )
    .expect("validated owner Level 1 package and cache");
    let mut mission = world.level1_mission().session(10_000, 50_000);
    assert_historical_castle_landing_rejections(&mission, &world);
    mission.activate_group(19);
    let chosen_landing = chosen_castle_landing(&world);
    assert_chosen_castle_landing_margin(&mission, &world, chosen_landing);
    assert_castle_creation_from_chosen_landing(&mut mission, &world, chosen_landing);
}

#[test]
fn castle_terrain_scan_is_asymmetric_wrapped_row_major_and_angle_only() {
    let candidate = Position {
        x: 4 << 8,
        y: 3 << 8,
        z: 0,
    };
    let first = Tile { x: 253, y: 251 };
    let later = Tile { x: 252, y: 252 };
    let world = CastleAngleWorld {
        first,
        second: later,
    };
    assert_eq!(
        castle_placement_rejection(&world, candidate, &[], &[]),
        Some(CastlePlacementRejection::Terrain(first))
    );
    // Material and height do not participate in sub_11CB0 outdoors; only
    // the signed map-angle byte does.
    assert!(castle_placement_valid(
        &UniformMaterialWorld {
            material_mask: u32::MAX,
        },
        candidate,
        &[],
        &[]
    ));
}

#[test]
fn valid_castle_projectile_builds_exact_stage_one_stats_and_snap() {
    let mut template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    template.castle_stage_one_footprint = Some(CastleBuildFootprint::synthetic_stage_one());
    let mut mission = template.session(10_000, 1_000);
    mission.has_castle_spell = true;
    let holder = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .unwrap();
    holder.active = true;
    holder.collected = true;
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_123,
            y: 20_321,
            z: 2_000,
        },
        ..FlightState::default()
    };
    assert!(mission.cast_initial_castle(&FlatWorld, &player, 0));
    for _ in 0..32 {
        mission.step_projectiles(&FlatWorld, &player);
        if mission.castle_exists {
            break;
        }
    }
    assert!(mission.castle_exists);
    assert_eq!(mission.castle_level, 0);
    assert_eq!(mission.castle_life, CASTLE_ROOT_CONSTRUCTOR_LIFE);
    assert_eq!(mission.castle_mana_capacity, 0);
    for _ in 0..24 {
        if mission.castle_action == 4 && mission.mana_carrier().is_some() {
            break;
        }
        mission.step(&FlatWorld, &player);
    }
    assert_eq!(mission.castle_level, CASTLE_STAGE_ONE_LEVEL);
    assert_eq!(mission.castle_action, 4);
    assert_eq!(mission.castle_build_state, 0);
    assert_eq!(mission.castle_life, CASTLE_STAGE_ONE_LIFE);
    assert_eq!(mission.castle_max_life, CASTLE_STAGE_ONE_LIFE);
    assert_eq!(mission.castle_mana_capacity, CASTLE_STAGE_ONE_MANA_CAPACITY);
    assert_eq!(mission.castle_experience, 1);
    assert_eq!(mission.castle_tier, 0);
    assert_eq!(mission.castle_position.x & 0x00ff, 0);
    assert_eq!(mission.castle_position.y & 0x00ff, 0);
    assert_eq!(
        ((mission.castle_position.x >> 8) + (mission.castle_position.y >> 8)) & 1,
        0
    );
    assert_ne!(mission.castle_source_entity_index, 0);
    assert_eq!(
        mission
            .arena
            .pool
            .occupant(mission.castle_source_entity_index),
        Some(SourceOccupant::CastleRoot(mission.castle_presentation_id))
    );
    let castle_record = mission.arena.slots[usize::from(mission.castle_source_entity_index)];
    assert_eq!(
        (
            castle_record.class,
            castle_record.model,
            castle_record.action
        ),
        (CASTLE_ROOT_CLASS, CASTLE_ROOT_MODEL, CASTLE_ROOT_ACTION)
    );
    assert_ne!(
        mission
            .mana_carrier()
            .expect("stage-one carrier")
            .source_entity_index,
        mission.castle_source_entity_index
    );
}

#[test]
fn stage_one_castle_shelter_uses_strict_source_aabb_and_preflight_position() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let owner = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        ..FlightState::default()
    };
    mission.install_stable_stage_one_fixture(&FlatWorld, owner.position, owner.entity_index);
    let castle = mission.castle_position;
    let inside = Position {
        x: castle.x.wrapping_add(1_784),
        y: castle.y,
        z: castle.z,
    };
    let boundary = Position {
        x: castle.x.wrapping_add(1_785),
        ..inside
    };
    assert!(mission.player_inside_stage_one_castle(inside));
    assert!(!mission.player_inside_stage_one_castle(boundary));

    mission.set_external_collision_targets([CollisionTarget {
        entity_index: 10,
        position: Position {
            x: castle.x.wrapping_sub(1_000),
            y: castle.y,
            z: castle.z,
        },
        collision_half_width: 85,
        collision_vertical_offset: 100,
        collision_half_height: 51,
        active: true,
    }]);
    mission.submit_player_damage(i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage), 10);
    let postflight_player = FlightState {
        position: Position {
            x: castle.x.wrapping_add(5_000),
            ..inside
        },
        ..owner
    };

    mission.begin_source_turn_at(inside);
    mission.dispatch_source_slot(
        &FlatWorld,
        &postflight_player,
        owner.entity_index,
        false,
        false,
        None,
    );

    assert_eq!(mission.player_life, 10_000);
    assert_eq!(mission.player_pending_damage, 0);
    assert_eq!(mission.player_pending_attacker, 0);
    assert_eq!(mission.player_damage_suppression, 1);
    assert_eq!(
        mission.castle_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(mission.castle_pending_attacker, 10);

    mission.dispatch_source_slot(
        &FlatWorld,
        &postflight_player,
        mission.castle_source_entity_index,
        false,
        false,
        None,
    );
    assert_eq!(
        mission.castle_life,
        CASTLE_STAGE_ONE_LIFE - i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(mission.castle_pending_damage, 0);
    assert_eq!(mission.castle_pending_attacker, 0);
    assert_eq!(mission.castle_owner_hit_feedback, 4);
}

#[test]
fn fireball_impact_writes_and_castle_slot_consumes_its_own_mailbox() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 0,
        },
        ..FlightState::default()
    };
    mission.install_stable_stage_one_fixture(
        &FlatWorld,
        Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        },
        player.entity_index,
    );
    let impact_id = 80;
    let impact_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireballImpact(impact_id))
        .unwrap();
    mission.impacts.push(FireballImpact {
        id: impact_id,
        source_entity_index: impact_slot,
        source_projectile_id: 79,
        owner_entity_index: 10,
        external_target_entity_index: 0,
        model: FIREBALL_IMPACT_MODEL,
        position: mission.castle_position,
        payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
        life_ticks: 8,
        entity_rng: 123,
        vertical_velocity: 0,
        phase: 0,
        animation_frame: 0,
        damage_submitted: false,
        active: true,
    });

    mission.begin_source_turn_at(player.position);
    mission.dispatch_source_slot(&FlatWorld, &player, impact_slot, false, false, None);
    assert_eq!(
        mission.castle_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    mission.dispatch_source_slot(
        &FlatWorld,
        &player,
        mission.castle_source_entity_index,
        false,
        false,
        None,
    );
    assert_eq!(
        mission.castle_life,
        CASTLE_STAGE_ONE_LIFE - i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
}
