/// Find a declared firing pose using the current source Cave planes; neither
/// the selected sphere nor the projectile is moved or staged by this check.
pub(crate) fn paid_sphere_firing_pose_for_test(
    game: &crate::game_session::GameSession<crate::campaign::backend::Mc2CampaignBackend>,
    sphere: crate::world::mana::ManaSphere,
) -> Option<(Position, i16, i16)> {
    use crate::FlightWorld;
    let state = game.backend().compatibility_campaign().simulation();
    let target = state.possession_guidance_target_top_for_test(sphere.source_entity_index)?;
    let fov = state.shared_spells().player_entity().array_fov();
    let terrain = state.canonical_terrain();
    for dx in [2048_i16, -2048] {
        let mut hand = Position { x: target.x.wrapping_add_signed(dx), y: target.y,
            z: target.z.checked_add(512)? };
        let yaw = crate::combat::projectile::projectile_guidance_angles(hand, target).0;
        let hand_yaw = yaw.wrapping_sub(state.shared_spells().beyond_sight_auxiliary().next_entity).wrapping_sub(512);
        let mut origin = Position { z: hand.z.checked_sub(fov)?, ..hand };
        crate::move_entity(&mut origin, hand_yaw.wrapping_add(1024), 0, 256);
        origin.z = origin.z.max(terrain.ground_height(origin).wrapping_add(state.profile().ground_clearance))
            .max(terrain.ground_height(hand).wrapping_add(crate::spells::fireball::FIREBALL_COLLISION_HALF_HEIGHT).wrapping_sub(fov));
        hand.z = origin.z.wrapping_add(fov);
        if terrain.cave_collision_blocked(origin) { continue; }
        if let Some(ceiling) = terrain.ceiling_height(origin)
            && origin.z > ceiling.wrapping_sub(state.profile().ceiling_clearance) { continue; }
        if let Some(ceiling) = terrain.ceiling_height(hand)
            && hand.z > ceiling.wrapping_sub(crate::spells::possession::POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT) { continue; }
        let delta_x = i32::from(target.x.wrapping_sub(hand.x) as i16);
        let delta_y = i32::from(target.y.wrapping_sub(hand.y) as i16);
        let delta_z = i32::from(target.z) - i32::from(hand.z);
        let clear = (0..=8).all(|part| {
            let position = Position {
                x: hand.x.wrapping_add_signed((delta_x * part / 8) as i16),
                y: hand.y.wrapping_add_signed((delta_y * part / 8) as i16),
                z: (i32::from(hand.z) + delta_z * part / 8) as i16,
            };
            !terrain.cave_collision_blocked(position)
                && terrain.ground_height(position) <= position.z
                && terrain.ceiling_height(position).is_none_or(|ceiling|
                    position.z <= ceiling.wrapping_sub(crate::spells::possession::POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT))
        });
        if !clear { continue; }
        let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(hand, target);
        return Some((origin, yaw, pitch));
    }
    None
}

/// Drive one real paid Possession claim through the same sphere generation's
/// collector and Castle credit, starting from a disclosed below-goal bank.
pub(crate) fn deliver_paid_sphere_for_test(
    game: &mut crate::game_session::GameSession<crate::campaign::backend::Mc2CampaignBackend>,
    castle: u16,
    sphere: crate::world::mana::ManaSphere,
    spawn: Position,
    goal: i32,
    mut on_step: impl FnMut(&crate::game_session::GameSession<crate::campaign::backend::Mc2CampaignBackend>),
) {
    use crate::campaign::backend::Mc2CampaignBackend;
    use crate::game_session::{GameCommand, GameSession};
    use crate::native_world::{EconomyEvent, Mc2DispatchEvent};
    use crate::FlightWorld;

    type Game = GameSession<Mc2CampaignBackend>;
    fn sim(game: &Game) -> &Mc2Simulation { game.backend().compatibility_campaign().simulation() }
    fn sim_mut(game: &mut Game) -> &mut Mc2Simulation {
        game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut()
    }
    fn step(game: &mut Game, command: GameCommand) {
        game.advance(game.identity().guard(), command).unwrap();
        assert!(sim(game).dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "paid sphere source dispatch: {:?}", sim(game).dispatch_events());
    }
    fn percent(game: &Game, player: u16) -> i32 {
        let economy = sim(game).world_objects();
        let total = economy.owner_mana_global();
        assert!(total > 0);
        economy.castle_for_owner(player).map_or(0, |castle|
            100 * economy.owner_mana_aggregate(player).saturating_add(castle.mana) / total)
    }
    assert!((1..100).contains(&goal));
    let player = sim(game).state.entity_index;
    let owner = usize::from(sim(game).state.player_color_index);
    let sphere_handle = sim(game).source_arena().handle(sphere.source_entity_index)
        .expect("the selected source sphere has a live generation");
    let total = i64::from(sim(game).world_objects().owner_mana_global());
    let aggregate = i64::from(sim(game).world_objects().owner_mana_aggregate(player));
    let threshold_numerator = total.checked_mul(i64::from(goal)).and_then(|n| aggregate.checked_mul(100).and_then(|a| n.checked_sub(a)))
        .expect("actual source census fits the percentage calculation").max(0);
    let divisor = i64::from(100 - goal);
    let threshold = (threshold_numerator + divisor - 1) / divisor;
    let bank = i32::try_from(threshold - i64::from(sphere.mana)).expect("actual sphere supports a prior bank");
    assert!(bank >= 0 && sphere.mana > 0);
    let capacity = i32::try_from(aggregate + i64::from(bank) + i64::from(sphere.mana)).unwrap();
    assert!(capacity <= i32::MAX / 100);
    assert!(sim_mut(game).fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, capacity));
    assert!(sim_mut(game).fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, bank));
    let castle_handle = sim(game).source_arena().handle(castle).unwrap();
    step(game, GameCommand::default());
    assert_eq!(i64::from(sim(game).world_objects().owner_mana_global()), total + i64::from(bank));
    assert!(percent(game, player) < goal);
    assert_eq!(sim(game).runtime().objectives[owner].stage_selectors[0], 1);

    let current_sphere = sim(game).world_objects().spheres().iter().find(|row| row.id == sphere.id && row.active).copied();
    assert_eq!(sim(game).source_arena().handle(sphere.source_entity_index), Some(sphere_handle),
        "the same source sphere generation must survive the scheduled bank step: initial={sphere:?}, current={current_sphere:?}");
    let current_sphere = current_sphere.expect("the same source sphere still has its typed carrier");
    assert!(current_sphere.active && !current_sphere.pending_delete && current_sphere.player_entity_index == 0
        && current_sphere.owner_entity_index == 0 && current_sphere.mana == sphere.mana,
        "the same sphere must remain active, neutral and retain its payload: initial={sphere:?}, current={current_sphere:?}");
    let sphere = current_sphere;
    let (origin, yaw, pitch) = paid_sphere_firing_pose_for_test(game, sphere)
        .unwrap_or_else(|| {
            let state = sim(game);
            let target = state.possession_guidance_target_top_for_test(sphere.source_entity_index);
            let terrain = state.canonical_terrain();
            let geometry = [-2048_i16, 0, 2048].map(|dx| {
                let position = Position { x: sphere.position.x.wrapping_add_signed(dx), ..sphere.position };
                (position, terrain.ground_height(position), terrain.ceiling_height(position),
                    terrain.cave_collision_blocked(position))
            });
            panic!("the current source sphere admits no Cave-safe paid firing pose: sphere={sphere:?}, target={target:?}, geometry={geometry:?}")
        });
    let state = sim_mut(game);
    state.set_entity_position(player, origin).unwrap();
    state.state.actual_speed = 0;
    state.state.target_speed = 0;
    state.set_level2_player_aim_for_test(yaw, pitch);
    let holder = sim(game).shared_spells().local_player().enabled_spell_holders[1];
    let holder_handle = sim(game).source_arena().handle(holder).unwrap();
    let cost = sim(game).shared_spells().pickup(holder).unwrap().max_mana;
    let player_handle = sim(game).source_arena().handle(player).unwrap();
    assert!(cost > 0 && sim(game).shared_spells().player_entity().mana >= cost);
    let mut event_cursor = sim(game).world_objects().events().len();
    let mut paid_launch = false;
    let mut paid_debit = false;
    let mut claimed = false;
    let mut collected = None;
    let mut credited = false;
    let mut retreated = false;
    let mut census_changes = std::collections::VecDeque::new();
    let mut mana_events = std::collections::VecDeque::new();
    let mut shot_samples = Vec::new();
    let castle_position = sim(game).world_objects().castle_at(castle).unwrap().position;
    let bound = 32 + 2 * (crate::distance_3d_wrapped(sphere.position, castle_position) as usize).div_ceil(48) + 256;
    for turn in 0..bound {
        if claimed && !retreated {
            assert!(sim(game).canonical_player_life_for_test() >= 0);
            let mut position = spawn;
            let terrain = sim(game).canonical_terrain();
            let minimum = terrain.ground_height(position).wrapping_add(sim(game).profile().ground_clearance);
            position.z = position.z.max(minimum);
            if let Some(ceiling) = terrain.ceiling_height(position) {
                position.z = position.z.min(ceiling.wrapping_sub(sim(game).profile().ceiling_clearance));
            }
            sim_mut(game).set_entity_position(player, position).unwrap();
            retreated = true;
        }
        let before = (sim(game).world_objects().owner_mana_global(), sim(game).world_objects().owner_mana_aggregate(player),
            sim(game).world_objects().castle_at(castle).map(|row| (row.mana, row.mana_capacity)), percent(game, player));
        step(game, GameCommand { cast_selected: turn == 0, ..GameCommand::default() });
        let state = sim(game);
        if turn < 16 {
            shot_samples.push((turn, state.world_objects().possession_projectiles().iter()
                .filter(|row| row.source_id_entity_index == player).copied().collect::<Vec<_>>(),
                state.world_objects().spheres().iter().find(|row| row.id == sphere.id && row.active).copied()));
        }
        let after = (state.world_objects().owner_mana_global(), state.world_objects().owner_mana_aggregate(player),
            state.world_objects().castle_at(castle).map(|row| (row.mana, row.mana_capacity)), percent(game, player));
        if before != after {
            if census_changes.len() == 32 { census_changes.pop_front(); }
            census_changes.push_back((turn, before, after));
        }
        paid_debit |= state.cf10_production_schedule_receipts().into_iter().any(|receipt| match receipt {
            crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                slot, original, current: crate::campaign::schedule::CurrentOccupant::Known { selector, .. }, ..
            } if slot == player => original.observed_player_resources().zip(selector.observed_player_resources())
                .is_some_and(|(before, after)| before.0 == player_handle && after.0 == player_handle
                    && before.2 <= -cost && after.1 == before.1.wrapping_add(before.2).clamp(0, before.3)
                    && before.1.saturating_sub(after.1) >= cost),
            _ => false,
        });
        if turn == 0 {
            let launched = state.world_objects().possession_projectiles().iter().any(|row|
                row.source_id_entity_index == player && row.holder_entity_index == holder_handle.source_slot
                    && state.source_arena().handle(row.source_entity_index).is_some());
            let charged = state.cf10_production_schedule_receipts().into_iter().any(|receipt| match receipt {
                crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                    slot, original, current: crate::campaign::schedule::CurrentOccupant::Known { selector, .. }, ..
                } if slot == holder => original.observed_player_resources().zip(selector.observed_player_resources())
                    .is_some_and(|(before, after)| before.0 == player_handle && after.0 == player_handle
                        && before.1 >= cost && after.2 == if before.2 >= 0 { -cost } else { before.2.wrapping_sub(cost) }),
                _ => false,
            });
            paid_launch = launched && charged;
            assert!(paid_launch, "public Possession launches and queues its real holder cost");
        }
        assert_eq!(state.source_arena().handle(castle), Some(castle_handle));
        for event in &state.world_objects().events()[event_cursor..] {
            if matches!(event, EconomyEvent::ManaSphereSpawned { .. }
                | EconomyEvent::ManaSphereClaimed { .. }
                | EconomyEvent::ManaSpheresMerged { .. }
                | EconomyEvent::ManaSphereCollected { .. }
                | EconomyEvent::CastleDefenderCollectedSphere { .. })
                || matches!(event, EconomyEvent::CastleDefenderArrived { mana, .. } if *mana != 0)
            {
                if mana_events.len() == 32 { mana_events.pop_front(); }
                mana_events.push_back((turn, format!("{event:?}"), before, after));
            }
            match *event {
                EconomyEvent::ManaSphereClaimed { sphere_id, owner_entity_index }
                    if sphere_id == sphere.id && owner_entity_index == player => {
                        assert_eq!(state.source_arena().handle(sphere.source_entity_index), Some(sphere_handle),
                            "the accepted claim targets the same selected source sphere generation");
                        claimed = true;
                    }
                EconomyEvent::CastleDefenderCollectedSphere { defender_slot, sphere_id, mana }
                    if sphere_id == sphere.id => {
                        assert!(claimed && mana == sphere.mana);
                        collected = Some((state.source_arena().handle(defender_slot).unwrap(), mana));
                    }
                EconomyEvent::CastleDefenderArrived { defender_slot, castle_id, mana }
                    if castle_id == castle && collected.is_some_and(|(handle, payload)| handle.source_slot == defender_slot && payload == mana) => {
                        assert_eq!(state.source_arena().handle(defender_slot), Some(collected.unwrap().0));
                        assert!(percent(game, player) >= goal,
                            "actual collector credit must earn the percentage crossing: turn={turn}, before={before:?}, after={after:?}, seeded=(total={total}, aggregate={aggregate}, bank={bank}, capacity={capacity}, sphere={sphere:?}), collector={collected:?}, objective={:?}, census_changes={census_changes:?}, mana_events={mana_events:?}",
                            state.runtime().objectives[owner]);
                        credited = true;
                    }
                _ => {}
            }
        }
        event_cursor = state.world_objects().events().len();
        on_step(game);
        if !credited {
            assert!(percent(game, player) < goal, "the prior bank must remain below the objective until the actual credit");
            assert_eq!(state.runtime().objectives[owner].stage_selectors[0], 1);
        }
        if credited { break; }
    }
    assert!(paid_launch && paid_debit && claimed && retreated && collected.is_some() && credited,
        "actual paid claim and collector credit must cross the configured source percentage: paid={paid_launch}/{paid_debit}, claim={claimed}, collected={collected:?}, credit={credited}, bank={bank}, total={total}, sphere={sphere:?}, origin={origin:?}, aim=({yaw},{pitch}), shots={shot_samples:?}, objective={:?}", sim(game).runtime().objectives[owner]);
}


/// Complete the actual source30 goal with an earned final mana increment.
/// The caller supplies the arriving secret session/carry; this helper never
/// chooses or alters its parent-return route.
pub(crate) fn complete_karakir_earned_mana_and_exit(
    game: &mut crate::game_session::GameSession<crate::campaign::backend::Mc2CampaignBackend>,
) -> u8 {
    use crate::campaign::backend::Mc2CampaignBackend;
    use crate::game_session::{GameCommand, GameCompletionStatus, GameSession};
    use crate::level_definition::ObjectiveCondition;
    use crate::native_world::{EconomyEvent, Mc2DispatchEvent, area_damage};
    use crate::FlightWorld;

    type Game = GameSession<Mc2CampaignBackend>;
    fn sim(game: &Game) -> &Mc2Simulation {
        game.backend().compatibility_campaign().simulation()
    }
    fn sim_mut(game: &mut Game) -> &mut Mc2Simulation {
        game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut()
    }
    fn step(game: &mut Game, command: GameCommand) {
        game.advance(game.identity().guard(), command).unwrap();
        assert!(sim(game).dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Karakir source dispatch: {:?}", sim(game).dispatch_events());
    }
    fn percent(game: &Game, player: u16) -> i32 {
        let economy = sim(game).world_objects();
        let total = economy.owner_mana_global();
        assert!(total > 0);
        economy.castle_for_owner(player).map_or(0, |castle|
            100 * economy.owner_mana_aggregate(player).saturating_add(castle.mana) / total)
    }

    let goals = game.definition().level_definition().unwrap().objectives();
    assert_eq!(goals.len(), 1);
    assert!(matches!(goals[0].condition(), ObjectiveCondition::CastleManaPercent(85)));
    let player = sim(game).state.entity_index;
    let owner = usize::from(sim(game).state.player_color_index);
    let spawn = sim(game).state.position;
    let gate = &sim(game).entities()[31];
    assert_eq!((gate.class, gate.model, gate.action, gate.source_id), (11, 4, 4, 1));
    let gate_handle = sim(game).source_arena().handle(31).unwrap();
    assert_eq!(sim(game).runtime().objectives[owner].stage_selectors[0], 1);
    assert_ne!(sim(game).shared_spells().local_player().enabled_spell_holders[1], 0,
        "the explicitly declared arrival carry must include Possession");
    step(game, GameCommand {
        select_spell: Some(crate::game_definition::SemanticId::parse("spell.possession").unwrap()),
        ..GameCommand::default()
    });
    // The later firing pose enters reset switch33's broad area. Admit that
    // real producer first: authored104 publishes group10, including its
    // five 512-mana spheres and authored195's nested group11 switch.
    let trigger = &sim(game).entities()[33];
    assert_eq!((trigger.class, trigger.model, trigger.action, trigger.source_id), (11, 0, 0, 10));
    let trigger_handle = sim(game).source_arena().handle(33).unwrap();
    let mut trigger_position = trigger.position;
    let floor = sim(game).canonical_terrain().ground_height(trigger_position);
    trigger_position.z = floor.wrapping_add(sim(game).profile().ground_clearance);
    if let Some(ceiling) = sim(game).canonical_terrain().ceiling_height(trigger_position) {
        assert!(trigger_position.z <= ceiling.wrapping_sub(sim(game).profile().ceiling_clearance));
    }
    sim_mut(game).set_entity_position(player, trigger_position).unwrap();
    let mut event_cursor = sim(game).world_objects().events().len();
    let mut wave = Vec::new();
    let mut group10 = false;
    let mut group11 = false;
    for _ in 0..64 {
        let prior_trigger = sim(game).source_arena().handle(33);
        step(game, GameCommand::default());
        let state = sim(game);
        for event in state.dispatch_events() {
            match event {
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 33, group: 10, authored_indices, .. } => {
                    assert_eq!(prior_trigger, Some(trigger_handle));
                    assert!([101, 110, 111, 112, 113, 114, 115, 121, 194, 195]
                        .iter().all(|index| authored_indices.contains(index)));
                    group10 = true;
                }
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 11, authored_indices, .. } => {
                    assert!(authored_indices.contains(&196));
                    let nested = state.world_objects().authored_switch_producers().iter()
                        .find(|row| row.authored_index == 195).expect("group10 constructs the real nested switch195");
                    assert_eq!(*source_slot, nested.source_entity_index);
                    assert!(state.source_arena().handle(*source_slot).is_some());
                    group11 = true;
                }
                _ => {}
            }
        }
        for event in &state.world_objects().events()[event_cursor..] {
            if let EconomyEvent::ManaSphereSpawned { sphere_id, source_entity_index: 33, mana: 512 } = *event {
                let slot = u16::try_from(sphere_id).unwrap();
                wave.push(state.source_arena().handle(slot).expect("group10 sphere has a real generation"));
            }
        }
        event_cursor = state.world_objects().events().len();
        if group10 && group11 { break; }
    }
    assert!(group10 && group11 && wave.len() == 5,
        "actual switch33/group10 and nested switch195/group11 must run before the prior-bank boundary: group10={group10}, group11={group11}, spheres={wave:?}");
    let retained_wave = wave.iter().filter_map(|handle| {
        let state = sim(game);
        (state.source_arena().handle(handle.source_slot) == Some(*handle)).then(||
            state.world_objects().spheres().iter().find(|row| row.active && row.source_entity_index == handle.source_slot)
                .map(|row| (*handle, row.mana))).flatten()
    }).collect::<Vec<_>>();
    assert!(!retained_wave.is_empty());
    WorldObjectState::start_owner_mana_projection_trace();
    step(game, GameCommand::default());
    let publications = WorldObjectState::take_owner_mana_projection_trace();
    let census = &publications.first().expect("following real source census").1;
    for (handle, mana) in retained_wave {
        assert!(census.iter().any(|row| row.source_entity_index == handle.source_slot
            && row.source_class == 10 && row.source_model == 39 && row.mana == mana),
            "the next source census must include actual group10 sphere {handle:?}");
    }
    assert!(sim(game).canonical_player_life_for_test() >= 0);
    let firefly = {
        use crate::campaign::source_arena::SourceEntityView;
        let state = sim(game);
        let census = state.creature_runtime_census();
        census.roots_of_kind(crate::level_definition::CreatureKind::Firefly)
            .find(|root| root.living && match state.source_arena().resolve(root.handle) {
                Some(SourceEntityView::Imported(row)) =>
                    row.active && row.class == 5 && row.model == 19 && row.life > 0 && row.mana > 0,
                Some(SourceEntityView::Dynamic(ArenaObjectKind::AuthoredClass5)) =>
                    state.world_objects().authored_class5().iter().any(|row| row.active && row.model == 19
                        && row.source_entity_index == root.handle.source_slot && row.life > 0 && row.mana > 0),
                _ => false,
            }).expect("actual source30 retains a live mana-bearing Firefly generation").handle
    };
    // Selected arrived contact targets the real Firefly. Its source death,
    // sphere allocation, motion, claim and collection remain scheduled.
    area_damage::contact(sim_mut(game).source_arena_mut(), None, firefly.source_slot, u16::MAX, player).unwrap();
    let mut event_cursor = sim(game).world_objects().events().len();
    let mut produced = std::collections::BTreeSet::new();
    let mut sphere = None;
    for _ in 0..384 {
        step(game, GameCommand::default());
        let state = sim(game);
        for event in &state.world_objects().events()[event_cursor..] {
            if let EconomyEvent::ManaSphereSpawned { sphere_id, source_entity_index, mana } = *event
                && source_entity_index == firefly.source_slot && mana > 0 { produced.insert(sphere_id); }
        }
        event_cursor = state.world_objects().events().len();
        sphere = state.world_objects().spheres().iter().find(|row|
            produced.contains(&row.id) && row.active && !row.pending_delete && row.player_entity_index == 0
                && row.control_flags & 8 != 0 && row.control_flags & 0x0020_0000 == 0
                && row.vertical_velocity == 0 && row.mana > 0).copied();
        if sphere.is_some() { break; }
    }
    let sphere = sphere.expect("actual Firefly death must produce a settled neutral source sphere");
    let sphere_handle = sim(game).source_arena().handle(sphere.source_entity_index).unwrap();

    // A declared prior Castle and bank isolate the last earned increment;
    // the bank remains strictly below 85% and is not claimed as earned play.
    let castle = {
        let state = sim_mut(game);
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            state.fixture_world_objects_mut().set_castle_stage_footprint(stage, footprint);
        }
        let site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x| Position { x: x * 2048, y: y * 2048, z: 0 }))
            .map(|mut position| { position.z = state.canonical_terrain().ground_height(position); position })
            .filter(|position| {
                let dx = i32::from(position.x.wrapping_sub(sphere.position.x) as i16).abs();
                let dy = i32::from(position.y.wrapping_sub(sphere.position.y) as i16).abs();
                dx.max(dy) >= 4096 && !state.world_objects().castle_projectile_site_blocked(
                    *position, state.entities(), state.canonical_terrain())
            }).min_by_key(|position| crate::distance_3d_wrapped(*position, sphere.position))
            .expect("the real terrain admits the declared prior Castle outside the sphere overlap");
        state.fixture_world_objects_mut().build_castle(site, player).unwrap()
    };
    step(game, GameCommand::default());
    assert_eq!(sim(game).source_arena().handle(sphere_handle.source_slot), Some(sphere_handle));
    assert!(sim(game).world_objects().spheres().iter().any(|row| row.id == sphere.id && row.active
        && !row.pending_delete && row.player_entity_index == 0 && row.mana == sphere.mana));
    let mut group1 = false;
    deliver_paid_sphere_for_test(game, castle, sphere, spawn, 85, |game| {
        group1 |= sim(game).dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 31, group: 1, authored_indices, .. }
                if authored_indices.contains(&64) && authored_indices.contains(&65)));
    });
    for _ in 0..128 {
        if group1 { break; }
        step(game, GameCommand::default());
        group1 |= sim(game).dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 31, group: 1, authored_indices, .. }
                if authored_indices.contains(&64) && authored_indices.contains(&65)));
    }
    assert!(group1, "the actual source completion gate must publish Karakir group1");
    assert_eq!(sim(game).runtime().objectives[owner].stage_selectors[0], 2);
    assert_eq!(sim(game).runtime().objectives[owner].is_level_end, 1);
    for _ in 0..8 {
        if sim(game).source_arena().handle(31) != Some(gate_handle) { break; }
        step(game, GameCommand::default());
    }
    assert_ne!(sim(game).source_arena().handle(31), Some(gate_handle), "the real gate hides and reclaims after publishing");
    let exit = *sim(game).world_objects().authored_switch_producers().iter()
        .find(|row| row.active && row.authored_index == 65 && row.model == 12 && row.action == 12)
        .expect("the actual group1 exit65");
    assert!(sim(game).world_objects().authored_class14().iter().any(|row| row.active && row.authored_index == 64 && row.model == 3));
    assert!(sim(game).canonical_player_life_for_test() >= 0, "a real living player must enter the exit");
    sim_mut(game).set_entity_position(player, exit.position).unwrap();
    for _ in 0..700 {
        if matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }) { break; }
        step(game, GameCommand::default());
    }
    assert!(matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }));
    sim(game).source_exit_result_byte()
}

#[test]
fn karakir_earned_final_mana_credit_opens_direct_revisit_exit() {
    use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
    use crate::game_session::GameSession;
    let package = std::env::var_os("MC_SECRET30_PACKAGE").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-paj2-source30-campaign-package"));
    let definition = load_mc2_campaign(&package, &crate::game_definition::default_catalog().unwrap()).unwrap();
    let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition), 2230,
        Mc2CampaignInputs::new(&package)).unwrap();
    // Declared prior carry; acquisition and outcome remain source-owned.
    game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut()
        .apply_carried_spell_families(&[1], Some(1)).unwrap();
    assert_eq!(complete_karakir_earned_mana_and_exit(&mut game), 0x0a);
}

#[test]
fn cresidan_two_source_absence_objectives_produce_waves_and_exit() {
    use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
    use crate::campaign::source_arena::{CreatureRootOrigin, SourceEntityHandle};
    use crate::game_session::{GameCommand, GameCompletionStatus, GameSession};
    use crate::level_definition::{CreatureKind, ObjectiveCondition};
    use crate::native_world::{Mc2DispatchEvent, RuntimeRelation, area_damage};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    type Game = GameSession<crate::campaign::backend::Mc2CampaignBackend>;
    #[derive(Default)]
    struct Receipts {
        wave: Vec<SourceEntityHandle>,
        group21: u32,
        group24: u32,
        exit: Option<(Position, SourceEntityHandle)>,
    }
    fn sim(game: &Game) -> &crate::native_world::Mc2Simulation {
        game.backend().compatibility_campaign().simulation()
    }
    fn sim_mut(game: &mut Game) -> &mut crate::native_world::Mc2Simulation {
        game.backend_mut().compatibility_campaign_mut_for_test().simulation_mut()
    }
    fn step(game: &mut Game, receipt: &mut Receipts) {
        game.advance(game.identity().guard(), GameCommand::default()).unwrap();
        let state = sim(game);
        for event in state.dispatch_events() {
            match event {
                Mc2DispatchEvent::Error { .. } => panic!("Cresidan source dispatch: {event:?}"),
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 99, group: 21, authored_indices, .. } => {
                    let expected = state.mission().authored_features().iter()
                        .filter(|row| row.index != 0 && row.kind != 0 && row.activation_group == 21)
                        .map(|row| row.index).collect::<Vec<_>>();
                    assert_eq!(expected.len(), 29);
                    assert_eq!(authored_indices.as_ref(), expected);
                    receipt.group21 += 1;
                    let roots = state.creature_runtime_census().roots_of_kind(CreatureKind::Creature26)
                        .filter_map(|root| match root.origin {
                            CreatureRootOrigin::AuthoredRecord { authored_record }
                                if expected.contains(&authored_record) => Some((authored_record, root.handle)),
                            _ => None,
                        }).collect::<Vec<_>>();
                    assert_eq!(roots.len(), 20, "all real group21 Spell Thieves must allocate");
                    assert!(roots.iter().any(|(row, _)| *row == 867));
                    receipt.wave.extend(roots.into_iter().map(|(_, handle)| handle));
                }
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 100, group: 24, authored_indices, .. } => {
                    assert_eq!(authored_indices.as_ref(), [493, 494, 746, 907, 908]);
                    receipt.group24 += 1;
                    let trigger = state.world_objects().authored_switch_producers().iter()
                        .find(|row| row.active && row.authored_index == 493 && (row.model, row.action) == (12, 12))
                        .expect("the real level-complete group publishes exit493");
                    assert!(state.world_objects().authored_class14().iter().any(|row| row.active && row.authored_index == 494));
                    receipt.exit = Some((trigger.position, state.source_arena().handle(trigger.source_entity_index).unwrap()));
                }
                _ => {}
            }
        }
    }
    fn hit(game: &mut Game, player: u16, handle: SourceEntityHandle) {
        area_damage::contact(sim_mut(game).source_arena_mut(), None, handle.source_slot, u16::MAX, player).unwrap();
    }

    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let package = std::env::var_os("MC_LEVEL21_PACKAGE").map(PathBuf::from)
        .unwrap_or_else(|| generated.join("mc-bhq6-ordinary-20261025-zclu5fjj/level21"));
    let cache = std::env::var_os("MC_LEVEL21_OWNER_CACHE").map(PathBuf::from)
        .unwrap_or_else(|| crate::campaign::test_fixtures::installed_owner_cache(20));
    let definition = load_mc2_campaign(&package, &crate::game_definition::default_catalog().unwrap()).unwrap();
    let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition), 2221,
        Mc2CampaignInputs::with_owner_cache(&package, &cache)).unwrap();
    let goals = game.definition().level_definition().unwrap().objectives();
    assert_eq!(goals.len(), 2);
    assert!(matches!(goals[0].condition(), ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature24)));
    assert!(matches!(goals[1].condition(), ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature26)));
    let player = sim(&game).state.entity_index;
    let owner = usize::from(sim(&game).state.player_color_index);
    assert_eq!((sim(&game).runtime().stages[0].relation, sim(&game).runtime().stages[1].relation),
        (RuntimeRelation::Scalar(24), RuntimeRelation::Scalar(26)));
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [1, 1]);
    for (slot, selector, group) in [(99, 32, 21), (100, 4, 24)] {
        let row = &sim(&game).entities()[slot];
        assert_eq!((row.class, row.model, row.action, row.source_id), (11, selector, selector, group));
    }
    let initial24 = sim(&game).source_arena().rebuilt_class5_model_slots()[24].iter()
        .map(|slot| sim(&game).source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
    let initial26 = sim(&game).source_arena().rebuilt_class5_model_slots()[26].iter()
        .map(|slot| sim(&game).source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
    assert_eq!(initial24.len(), 24);
    assert_eq!(initial26.len(), 18);
    let survivor = *initial24.last().unwrap();
    let mut seen24 = initial24;
    let mut seen26 = initial26;
    let mut struck24 = BTreeSet::new();
    let mut receipt = Receipts::default();
    // Selected arrived contacts leave one genuine living objective root.
    // No actor, health, stage, timer or scheduler state is fabricated.
    for leave_one in [true, false] {
        for _ in 0..2048 {
            let roots = sim(&game).source_arena().rebuilt_class5_model_slots()[24].iter()
                .map(|slot| sim(&game).source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
            if leave_one && roots == [survivor] { break; }
            for handle in roots {
                if !seen24.contains(&handle) { seen24.push(handle); }
                if leave_one && handle == survivor { continue; }
                if struck24.insert((handle.source_slot, handle.generation)) { hit(&mut game, player, handle); }
            }
            step(&mut game, &mut receipt);
            if leave_one {
                assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[0], 1);
                assert_eq!(receipt.group21, 0, "one live model24 blocks the real objective gate");
            } else if receipt.group21 != 0 { break; }
        }
        if leave_one {
            assert_eq!(sim(&game).source_arena().rebuilt_class5_model_slots()[24], [survivor.source_slot]);
            assert_eq!(sim(&game).source_arena().handle(survivor.source_slot), Some(survivor));
        }
    }
    assert_eq!(receipt.group21, 1, "the actual stage0 gate publishes group21");
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [2, 1]);
    assert!(sim(&game).source_arena().rebuilt_class5_model_slots()[24].is_empty());
    for handle in &receipt.wave { if !seen26.contains(handle) { seen26.push(*handle); } }
    let mut struck26 = BTreeSet::new();
    for _ in 0..2048 {
        let roots = sim(&game).source_arena().rebuilt_class5_model_slots()[26].iter()
            .map(|slot| sim(&game).source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
        for handle in roots {
            if !seen26.contains(&handle) { seen26.push(handle); }
            if struck26.insert((handle.source_slot, handle.generation)) { hit(&mut game, player, handle); }
        }
        step(&mut game, &mut receipt);
        if receipt.group24 != 0 && seen24.iter().chain(&seen26)
            .all(|handle| sim(&game).source_arena().resolve(*handle).is_none()) { break; }
    }
    assert_eq!(receipt.group24, 1);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [2, 2]);
    assert_eq!(sim(&game).runtime().objectives[owner].is_level_end, 1);
    assert!(sim(&game).source_arena().rebuilt_class5_model_slots()[26].is_empty());
    assert!(seen24.iter().chain(&seen26).all(|handle| sim(&game).source_arena().resolve(*handle).is_none()),
        "actual initial and produced creature generations reclaim naturally");
    let (position, trigger) = receipt.exit.expect("real level-complete group24 exit");
    let sequence = sim(&game).level_exit_sequence();
    if !sequence.active && !sequence.complete {
        assert!(sim(&game).source_arena().resolve(trigger).is_some());
        sim_mut(&mut game).set_entity_position(player, position).unwrap();
    }
    for _ in 0..700 {
        if matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }) { break; }
        step(&mut game, &mut receipt);
    }
    assert!(matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }));
    assert_eq!(sim(&game).source_exit_result_byte(), 0x0a);
}

fn authored_status_reward_prerequisite(
    session: &mut Mc2Simulation,
    family: u8,
) -> SpellPickupSource {
    let feature = session
        .mission()
        .authored_features()
        .iter()
        .copied()
        .find(|feature| feature.kind == 15 && feature.subtype == i16::from(family))
        .expect("current Level2 authored ordinary status row");
    assert_eq!(feature.stage_tag, 1, "the source is an ordinary pickup");
    // Completing the objective creates BUILD21 vaults; it does not instantly
    // deliver their rewards. Isolate this spell lifecycle at the real vault
    // reward-group boundary, retaining the authored constructor and normal
    // collision acquisition rather than gifting a held/starting spell.
    session
        .activate_authored_group_prerequisite_for_test(
            u16::try_from(feature.activation_group).expect("authored reward group"),
        )
        .expect("real authored reward group constructor");
    session
        .world_objects()
        .spell_pickups()
        .iter()
        .find(|source| source.authored_index == feature.index)
        .copied()
        .expect("ordinary status source from authored reward")
}

// Keep the existing controlled remote-owner checks on the physical acquired
// holder. These are callback controls, not autonomous rival gameplay proof.
fn activate_status_source_for_test(session: &mut Mc2Simulation, source_slot: u16) {
    let live = &mut session.session.state.live;
    let mut source = live.shared_spells.pickup(source_slot).unwrap().clone();
    let declared_parent = live
        .shared_spells
        .player_entities
        .iter()
        .find(|parent| parent.index == source.source_spell_parent_entity_index())
        .unwrap()
        .clone();
    let mut parent = live.arena.entities[usize::from(declared_parent.index)].clone();
    // Mana is the declared control input; actor class/model and identity
    // remain those of the current numeric owner (including an actual AI).
    parent.set_mana(declared_parent.mana);
    assert_eq!((source.class, parent.class), (15, 3));
    let mut caster = crate::spell_activation::SpellCasterState {
        entity_index: parent.index,
        model: parent.model,
        mana: parent.mana,
        control_flags: parent.control_flags,
        ..Default::default()
    };
    let mut holder = crate::spell_activation::SpellActivationHolder {
        entity_index: source_slot,
        model: source.model,
        level_gate: source.level_gate,
        active_value: source.active_value,
        activation_value: source.activation_value,
        mana_cost: source.max_mana,
        action_marker: source.font_type_index.cast_signed(),
    };
    assert!(crate::spell_activation::activate_spell(
        &mut caster,
        Some(&mut holder),
        256,
        false,
        &mut Vec::new(),
    ));
    source.active_value = holder.active_value;
    source.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
    parent.set_mana(parent.mana);
    parent.set_control_flags(caster.control_flags);
    live.shared_spells.sync_player_entity_from_authority(&parent);
    let parent_slot = parent.index;
    live.arena.entities[usize::from(parent_slot)] = parent;
    live.shared_spells.sync_pickup_from_authority(&source);
    live.arena.entities[usize::from(source_slot)] = source;
}

#[test]
fn level_two_qualified_area_exit_hides_after_inverse_overlap_success() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    let drive_exit = |session: &mut Mc2Simulation| {
        let feature = session
            .mission()
            .authored_features()
            .iter()
            .find(|feature| feature.index == 41)
            .copied()
            .expect("qualified AreaExit row41");
        assert_eq!(
            (feature.kind, feature.subtype, feature.stage_tag),
            (11, 1, 2)
        );
        let terrain = session.canonical_terrain().clone();
        let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
        let root = session
            .fixture_world_objects_mut()
            .allocate_authored_switch_producer(
                feature.index,
                1,
                2,
                i16::try_from(feature.word_10).expect("source overlap extent"),
                position,
                &terrain,
            )
            .expect("real qualified AreaExit constructor");
        let generation = session.world_objects().slot_generation(root.source_entity_index);
        assert!(generation > 0);
        assert_eq!((root.source_class, root.model, root.action), (11, 1, 1));
        // An ordinary overlapping visit must leave the real inverse trigger live.
        for _ in 0..level_two_switch_turns_until_cadence(root.phase) {
            session
                .set_entity_position(session.state.entity_index, root.position)
                .expect("authoritative overlapping player carrier");
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                !session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 2, .. }
                    if *source_slot == root.source_entity_index))
            );
        }
        let overlapping = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.source_entity_index == root.source_entity_index)
            .copied()
            .expect("overlap retains the actual AreaExit occurrence");
        assert!(!overlapping.fired && overlapping.drawing_enabled);
        let mut exit_position = root.position;
        exit_position.x = exit_position.x.wrapping_add(0x8000);
        let mut receipts = Vec::new();
        for _ in 0..16 {
            session
                .set_entity_position(session.state.entity_index, exit_position)
                .expect("authoritative player leaves the inverse-overlap extent");
            session.step_outer_turn(PlayerCommand::default(), 0);
            receipts.extend_from_slice(session.dispatch_events());
            if session.dispatch_events().iter().any(|event| {
                matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 2, .. }
                    if *source_slot == root.source_entity_index)
            }) {
                break;
            }
        }
        assert_eq!(
            receipts
                .iter()
                .filter(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 2, .. }
                if *source_slot == root.source_entity_index))
                .count(),
            1,
            "AREA_EXIT_REFUSAL root_before={root:?} root_after={:?} gen={generation}->{} player={:?} model0={:?} errors={:?} root_schedule={:?}",
            session
                .world_objects()
                .authored_switch_producers()
                .iter()
                .find(|source| source.source_entity_index == root.source_entity_index),
            session.world_objects().slot_generation(root.source_entity_index),
            session.state,
            session
                .entities()
                .iter()
                .filter(|entity| entity.active && entity.class == 3 && entity.model == 0)
                .map(|entity| (
                    entity.index,
                    entity.life,
                    entity.position,
                    i16::from_le_bytes(entity.record_bytes()[88..90].try_into().expect("width")),
                    i16::from_le_bytes(entity.record_bytes()[90..92].try_into().expect("depth"))
                ))
                .collect::<Vec<_>>(),
            receipts
                .iter()
                .filter(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
                .take(8)
                .collect::<Vec<_>>(),
            session
                .cf10_production_schedule_receipts()
                .iter()
                .filter(|receipt| matches!(receipt,
                crate::campaign::schedule::ScheduleReceipt::SlotResolved { slot, .. }
                | crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, .. }
                | crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted { slot, .. }
                    if *slot == root.source_entity_index))
                .collect::<Vec<_>>()
        );
        let hidden = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|source| source.source_entity_index == root.source_entity_index)
            .expect("AreaExit remains through its callback pass");
        assert!(hidden.fired && !hidden.drawing_enabled);
        assert_eq!(
            session.world_objects().slot_generation(root.source_entity_index),
            generation
        );
        assert!(
            session
                .world_objects()
                .map_chains()
                .is_linked(root.source_entity_index)
        );
        assert!(session.cf10_production_schedule_receipts().iter().any(|receipt| matches!(receipt,
            crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, selector, .. }
                if *slot == root.source_entity_index
                    && selector.registry_key().selector == crate::campaign::spec::BehaviorSelector::ClassAction {
                        class: 11, action: 1,
                    })));
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            !session
                .world_objects()
                .authored_switch_producers()
                .iter()
                .any(|source| source.source_entity_index == root.source_entity_index)
        );
        assert!(
            !session
                .world_objects()
                .map_chains()
                .is_linked(root.source_entity_index)
        );
        assert!(
            !session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 2, .. }
                if *source_slot == root.source_entity_index))
        );
        receipts
    };
    let first_receipts = drive_exit(&mut session);
    let first_hash = session.campaign_state_hash();
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(drive_exit(&mut session), first_receipts);
    assert_eq!(session.campaign_state_hash(), first_hash);
}

fn fire_spheres_for_placement(session: &Mc2Simulation, authored_index: u16) -> Option<&AuthoredModel76Source> {
    let placement = session.mission().authored_features().iter()
        .find(|feature| feature.index == authored_index && (feature.kind, feature.subtype) == (10, 76))?
        .world_position(0);
    session.world_objects().authored_model76().iter()
        .find(|root| root.active && (root.position.x, root.position.y) == (placement.x, placement.y))
}

#[test]
fn level_two_model76_producers_activate_rows_116_120_124_only() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();

    assert!(session.world_objects().authored_model76().is_empty());
    let mut source_trace = Vec::new();
    for (group, authored_index) in [(12_u16, 116), (14, 120), (16, 124)] {
        let root = session
            .imported_switch_roots
            .iter()
            .find(|root| root.target_group == group)
            .copied()
            .expect("package model-0 producer for each model-76 group");
        assert_eq!(root.model, 0);
        for _ in 0..level_two_switch_turns_until_cadence(root.phase) {
            session
                .set_entity_position(session.state.entity_index, root.position)
                .expect("public player input enters the actual source producer overlap");
            session.step_outer_turn(PlayerCommand::default(), 0);
            source_trace.extend_from_slice(session.dispatch_events());
        }
        assert!(fire_spheres_for_placement(&session, authored_index).is_some(),
            "group {group} must spawn its effect at authored placement {authored_index}");
    }

    assert!(!source_trace.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
    )));
    assert!(source_trace.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated {
            group: 12,
            authored_indices,
            ..
        } if authored_indices.as_ref() == [116]
    )));
    assert!(source_trace.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated {
            group: 14,
            authored_indices,
            ..
        } if authored_indices.as_ref() == [120]
    )));
    assert!(source_trace.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated {
            group: 16,
            authored_indices,
            ..
        } if authored_indices.as_ref() == [124]
    )));
    assert!(source_trace.iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel76,
            ..
        }
    )));
    assert!(
        !source_trace.iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::Economy {
                source_slot: 25,
                event: EconomyEvent::PreparedSound { sound_id: 41, .. },
                ..
            }
        )),
        "source model-0 switches activate silently"
    );

    session.reset();
    assert!(session.world_objects().authored_model76().is_empty());
    assert!(session.world_objects().model76_children().is_empty());
    assert!(session.world_objects().model76_tail_spawns().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_model76_switch25_stays_latent_without_overlap() {
    let mut session = level_two_campaign_session();
    let switch = session
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    assert_eq!(switch.source_slot, 25);
    assert_eq!(switch.phase, 26);
    assert!(
        fire_spheres_for_placement(&session, 112).is_none()
    );

    session.step_outer_turn(PlayerCommand::default(), 0);

    assert!(
        fire_spheres_for_placement(&session, 112).is_none()
    );
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
    )));
    let live_switch = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.index == 25)
        .expect("live switch slot 25");
    assert!(!live_switch.drawing_disabled());
}

#[test]
fn level_two_model76_switch25_rejects_far_and_strict_boundary_positions() {
    let mut far = level_two_campaign_session();
    let switch = far
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    let activation_turns = level_two_model76_switch25_activation_turns(switch.phase);
    far.set_entity_position(
        far.state.entity_index,
        Position {
            x: switch.position.x.wrapping_add(4_096),
            y: switch.position.y,
            z: switch.position.z,
        },
    )
    .expect("fixture player position updates the authoritative row and map link");
    for _ in 0..activation_turns {
        far.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        far.world_objects()
            .authored_model76()
            .iter()
            .all(|source| source.authored_index != 112)
    );
    assert!(!far.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
    )));

    let mut boundary = level_two_campaign_session();
    let switch = boundary
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    let activation_turns = level_two_model76_switch25_activation_turns(switch.phase);
    let switch_half_depth = i16::from_le_bytes(
        boundary.arena.entities()[usize::from(switch.source_slot)].record_bytes()[90..92]
            .try_into()
            .expect("source switch half-depth"),
    );
    let player_half_depth = i16::from_le_bytes(
        boundary.arena.entities()[usize::from(boundary.state.entity_index)].record_bytes()
            [90..92]
            .try_into()
            .expect("source player half-depth"),
    );
    let boundary_distance =
        u16::try_from(i32::from(switch_half_depth) + i32::from(player_half_depth))
            .expect("qualified positive overlap boundary");
    assert!(boundary_distance > 0 && boundary_distance < 0x8000);
    boundary
        .set_entity_position(
            boundary.state.entity_index,
            Position {
                x: switch.position.x,
                y: switch.position.y.wrapping_add(boundary_distance),
                z: switch.position.z,
            },
        )
        .expect("fixture player position updates the authoritative row and map link");
    for _ in 0..activation_turns {
        boundary.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(
        fire_spheres_for_placement(&boundary, 112).is_none()
    );
    assert!(!boundary.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
    )));
}

#[test]
fn level_two_model76_switch25_activates_row112_once_and_enters_cursor() {
    let mut session = level_two_campaign_session();
    let switch = session
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    let activation_turns = level_two_model76_switch25_activation_turns(switch.phase);
    assert_eq!(switch.phase, 26);

    for _ in 0..activation_turns {
        session.set_entity_position(session.state.entity_index, switch.position)
            .expect("live player overlaps the group-10 producer");
        session.step_outer_turn(PlayerCommand::default(), 0);
    }

    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated {
            source_slot,
            group,
            authored_indices,
            ..
        } if *source_slot == 25 && *group == 10 && authored_indices.as_ref() == [112]
    )));
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel76,
            ..
        }
    )));
    assert!(
        fire_spheres_for_placement(&session, 112).is_some(),
        "slot 25 must materialize row 112 on overlap"
    );
    assert!(session.level2_group10_switch25.is_none());
    let live_switch = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.index == 25)
        .expect("live switch slot 25");
    assert!(live_switch.drawing_disabled());

    session.step_outer_turn(PlayerCommand::default(), 0);

    assert_eq!(
        session
            .dispatch_events()
            .iter()
            .filter(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
            ))
            .count(),
        0,
        "slot 25 must not emit a second group-10 activation"
    );
}

#[test]
fn level_two_model76_switch25_allocation_failure_consumes_row_and_hides() {
    let mut session = level_two_campaign_session();
    let switch = session
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    let activation_turns = level_two_model76_switch25_activation_turns(switch.phase);
    let switch_handle = session.source_arena().handle(switch.source_slot)
        .expect("qualified switch generation");
    assert!(session.fixture_world_objects_mut().exhaust_new_event_capacity_for_test().is_some());
    for _ in 0..activation_turns {
        session.set_entity_position(session.state.entity_index, switch.position)
            .expect("live player overlaps the exhausted group-10 producer");
        session.step_outer_turn(PlayerCommand::default(), 0);
    }

    assert!(session.world_objects().authored_model76().is_empty());
    assert!(session.world_objects().model76_children().is_empty());
    assert!(session.world_objects().model76_tail_spawns().is_empty());
    assert!(
        session
            .session
            .state
            .live
            .activation.consumed
            .contains(&112),
        "sub_4A1E0 consumes row 112 even when its constructor cannot allocate"
    );
    assert!(session.level2_group10_switch25.is_none());
    let hidden_switch = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.index == 25)
        .expect("reserved switch slot 25");
    assert!(hidden_switch.drawing_disabled());
    assert!(hidden_switch.active);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::AuthoredGroupActivated {
            source_slot: 25,
            group: 10,
            authored_indices,
            ..
        } if authored_indices.as_ref() == [112]
    )));
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::Error {
            source_slot: 25,
            ..
        }
    )));

    session.step_outer_turn(PlayerCommand::default(), 0);

    assert!(session.source_arena().resolve(switch_handle).is_none(),
        "the following pass reclaims the fired switch generation");
    assert!(session.world_objects().authored_model76().is_empty());
    assert_eq!(
        session
            .dispatch_events()
            .iter()
            .filter(|event| matches!(
                event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 10, .. }
            ))
            .count(),
        0,
        "consumed row 112 must not retry on a later pass"
    );
}

#[test]
fn level_two_model76_switch25_reset_restores_hash_and_live_switch_state() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    let switch = session
        .level2_group10_switch25
        .expect("live group-10 switch slot 25");
    let activation_turns = level_two_model76_switch25_activation_turns(switch.phase);

    for _ in 0..activation_turns {
        session.set_entity_position(session.state.entity_index, switch.position)
            .expect("live player overlaps the group-10 producer");
        session.step_outer_turn(PlayerCommand::default(), 0);
    }

    assert!(session.level2_group10_switch25.is_none());
    assert!(
        fire_spheres_for_placement(&session, 112).is_some()
    );

    session.reset();

    let switch = session
        .level2_group10_switch25
        .expect("reset live group-10 switch slot 25");
    assert_eq!(switch.source_slot, 25);
    assert_eq!(switch.phase, 26);
    assert!(session.world_objects().authored_model76().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_authored_model76_builds_full_cluster_then_spawns_tail_on_expiry() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 constructor session");
    let baseline_hash = session.campaign_state_hash();

    let source = session
        .allocate_authored_model76(112)
        .expect("authored model-76 row 112");
    assert_eq!(
        (
            source.entity_id,
            source.source_class,
            source.model,
            source.action,
            source.max_life,
            source.life,
            source.subspell_index,
            source.actual_speed,
            source.minimum_speed,
            source.maximum_speed,
            source.word_0x2c,
            source.font_type_index,
        ),
        (
            source.source_entity_index,
            10,
            76,
            83,
            80,
            80,
            70,
            40,
            480,
            192,
            192,
            18,
        )
    );
    assert_eq!((source.shift_rot_x, source.shift_rot_y), (640, 640));
    assert_eq!(source.target_entity_index, 0);
    assert_eq!(session.world_objects().model76_children().len(), 25);
    assert!(
        session
            .world_objects()
            .model76_children()
            .iter()
            .enumerate()
            .all(|(index, child)| {
                child.parent_entity_index == source.source_entity_index
                    && child.parent_entity_id == source.entity_id
                    && child.entity_id == source.entity_id
                    && child.chain_index == u8::try_from(index).expect("index fits")
                    && child.row_index == u8::try_from(index / 5).expect("row fits")
                    && child.column_index == u8::try_from(index % 5).expect("column fits")
                    && (child.source_class, child.model, child.action) == (10, 77, 84)
            })
    );

    let first_child = session.world_objects().model76_children()[0];
    session
        .fixture_world_objects_mut()
        .authored_model76
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-76 root for callback")
        .life = 1;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model76_slot(source.source_entity_index)
    );
    let stepped = session
        .world_objects()
        .authored_model76()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .copied()
        .expect("model-76 root survives first callback");
    assert_eq!(stepped.life, 0);
    assert_eq!(stepped.state, 2);
    assert_eq!(stepped.phase, source.phase.wrapping_add(1));
    assert_ne!(
        session
            .world_objects()
            .model76_children()
            .iter()
            .find(|candidate| candidate.source_entity_index == first_child.source_entity_index)
            .expect("linked child remains live")
            .position,
        first_child.position
    );

    let mut economy_view = session.fixture_world_objects_mut();
    let root = economy_view
        .authored_model76
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-76 root for terminal countdown");
    root.word_0x2c = 8;
    root.font_type_index = 18;
    root.state = 2;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model76_slot(source.source_entity_index)
    );
    assert_eq!(session.world_objects().model76_tail_spawns().len(), 1);
    let tail = session.world_objects().model76_tail_spawns()[0];
    assert_eq!(
        (
            tail.parent_entity_index,
            tail.parent_entity_id,
            tail.source_class,
            tail.model,
            tail.action,
            tail.subspell_index,
            tail.max_life,
            tail.life,
            tail.shift_rot_x,
            tail.shift_rot_y,
            tail.particle_index,
        ),
        (
            source.source_entity_index,
            source.entity_id,
            10,
            0,
            0,
            400,
            8,
            8,
            128,
            128,
            7,
        )
    );
    assert!(
        session
            .world_objects()
            .authored_model76()
            .iter()
            .find(|candidate| candidate.source_entity_index == source.source_entity_index)
            .is_some_and(|candidate| !candidate.active)
    );
    assert!(
        session
            .world_objects()
            .model76_children()
            .iter()
            .all(|child| !child.active)
    );
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    assert!(
        session
            .world_objects()
            .authored_model76()
            .iter()
            .all(|candidate| candidate.source_entity_index != source.source_entity_index)
    );
    assert!(session.world_objects().model76_children().is_empty());
    assert!(session.world_objects().live_arena_slots().contains(&(
        tail.source_entity_index,
        ArenaObjectKind::Model76TailSpawn
    )));
    let views = session.campaign_entity_presentations(0).unwrap();
    let view = views.iter().find(|row| row.entity_index == tail.source_entity_index)
        .expect("the terminal impact survives its fire sphere group");
    assert_eq!((view.source_id, view.position, view.render_parameter_index),
        (tail.parent_entity_id, tail.position, tail.particle_index));

    session.reset();
    assert!(session.world_objects().authored_model76().is_empty());
    assert!(session.world_objects().model76_children().is_empty());
    assert!(session.world_objects().model76_tail_spawns().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_production_model76_terminal_return_advances_the_retained_raw_phase() {
    let mut session = level_two_campaign_session();
    session.activate_authored_group_prerequisite_for_test(10)
        .expect("group 10 uses the real Fire Spheres constructor");
    let source = *fire_spheres_for_placement(&session, 112).expect("live effect from placement 112");
    let original = session.source_arena().handle(source.source_entity_index)
        .expect("effect root owns a live source slot");
    {
        let mut economy = session.fixture_world_objects_mut();
        let root = economy
            .authored_model76
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == source.source_entity_index)
            .expect("model-76 terminal root");
        root.state = 2;
        root.word_0x2c = 8;
        root.font_type_index = 18;
    }
    let phase_before = source.phase;

    let evidence = session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !evidence.is_empty(),
        "production model-76 terminal pass failed: {:?}",
        session.dispatch_events()
    );
    let retired = session
        .world_objects()
        .authored_model76()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-76 tombstone remains through its callback pass");
    assert!(retired.active, "the hidden effect stays allocated through this pass");
    assert!(!retired.drawing_enabled);
    assert_ne!(retired.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(
        retired.phase,
        phase_before.wrapping_add(1),
        "UpdateEntities advances byte 0x3E after the terminal callback disables the row"
    );
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(
                receipt,
                crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                    slot,
                    original,
                    current: crate::campaign::schedule::CurrentOccupant::Known { selector, .. },
                    ..
                } if *slot == source.source_entity_index
                    && selector.registry_key() == original.registry_key()
                    && original.registry_key().selector
                        == crate::campaign::spec::BehaviorSelector::ClassAction {
                            class: 10,
                            action: 83,
                        }
            ))
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.source_arena().resolve(original).is_none(),
        "the following source pass reclaims the hidden effect generation");

}

#[test]
fn level_two_model76_callback_snaps_to_live_target_cache() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 target session");
    let source = session
        .allocate_authored_model76(112)
        .expect("authored model-76 row 112");
    let target_slot = session.state.entity_index;
    let target_index = usize::from(target_slot);
    let target_xy = Position {
        x: source.position.x.wrapping_add(1_024),
        y: source.position.y.wrapping_add(2_048),
        z: 0,
    };
    let ground = session.canonical_terrain().ground_height(target_xy);
    let target_position = Position {
        z: ground.wrapping_add(512),
        ..target_xy
    };
    let target_pitch = 300_i16;
    let target_height_offset = 64_i16;
    session.arena.entities[target_index].position = target_position;
    session.arena.entities[target_index].control_flags = 0;
    session.arena.entities[target_index].life = 500;
    session.arena.entities[target_index].record[86..88]
        .copy_from_slice(&target_height_offset.to_le_bytes());
    session.arena.entities[target_index].record[88..90]
        .copy_from_slice(&target_pitch.to_le_bytes());
    {
        // `sub_4A310` leaves the authored Level 2 producer untargeted in
        // this bounded slice; seed the callback state directly so the
        // retained `sub_33C70` branch stays covered without claiming the
        // producer already supplies that relation.
        let mut economy_view = session.fixture_world_objects_mut();
        let root = economy_view
            .authored_model76
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == source.source_entity_index)
            .expect("model-76 root");
        root.target_entity_index = target_slot;
    }

    session.sync_model76_targets_from_entities();
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model76_slot(source.source_entity_index)
    );

    let stepped = session
        .world_objects()
        .authored_model76()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .copied()
        .expect("stepped model-76 root");
    assert_eq!(stepped.state, 1);
    assert_eq!(stepped.target_entity_index, target_slot);
    assert_eq!(stepped.position.x, target_position.x);
    assert_eq!(stepped.position.y, target_position.y);
    assert_eq!(
        stepped.position.z,
        target_position.z.wrapping_add(target_height_offset)
    );
    assert_eq!(stepped.maximum_speed, 150);
    assert_eq!(stepped.minimum_speed, 450);
}

#[test]
fn level_two_model76_callback_enters_terminal_state_for_dead_target() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 dead-target session");
    let source = session
        .allocate_authored_model76(112)
        .expect("authored model-76 row 112");
    let target_slot = session.state.entity_index;
    let target_index = usize::from(target_slot);
    let child_before = session
        .world_objects()
        .model76_children()
        .iter()
        .find(|child| child.parent_entity_index == source.source_entity_index)
        .map(|child| child.position)
        .expect("model-76 child before terminal state");
    session.arena.entities[target_index].life = -1;
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let root = economy_view
            .authored_model76
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == source.source_entity_index)
            .expect("model-76 root");
        root.target_entity_index = target_slot;
    }

    session.sync_model76_targets_from_entities();
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model76_slot(source.source_entity_index)
    );

    let stepped = session
        .world_objects()
        .authored_model76()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .copied()
        .expect("terminal model-76 root");
    assert_eq!(stepped.state, 2);
    assert_eq!(stepped.word_0x2c, 174);
    let child_after = session
        .world_objects()
        .model76_children()
        .iter()
        .find(|child| child.parent_entity_index == source.source_entity_index)
        .map(|child| child.position)
        .expect("model-76 child after terminal state");
    assert_eq!(child_after, child_before);
}

#[test]
fn level_two_model76_generic_collision_callback_is_exact() {
    // Pinned bitmap_pos_struct_t::data is uint8_t*. sub_10C80 compares its
    // uncast byte with -1, so even 0xff accepts. This is distinct from the
    // signed-cell CollisionMaskBank API; package admission still pins masks.
    let mask_bank = |width: u16, height: u16, occupied: bool| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"MCM1");
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&20_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u32.to_le_bytes());
        bytes.extend_from_slice(&12_u32.to_le_bytes());
        bytes.extend_from_slice(&64_u16.to_le_bytes());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        let count = usize::from(width) * usize::from(height);
        bytes.extend_from_slice(&(u32::try_from(count).unwrap() * 2).to_le_bytes());
        let mut pixels = vec![-1_i16; count];
        if occupied {
            pixels[0] = 0;
        }
        for pixel in pixels {
            bytes.extend_from_slice(&pixel.to_le_bytes());
        }
        CollisionMaskBank::parse(&bytes).expect("bounded model-45 mask")
    };
    assert!(model76_model45_occupancy(&mask_bank(4, 5, true), 64));
    assert!(model76_model45_occupancy(&mask_bank(4, 5, false), 64));
    // Day2 selector26 is 2x1. Its old signed-index interpretation rejected
    // odd tile parity; the actual unsigned-byte predicate has no such gate.
    assert!(model76_model45_occupancy(&mask_bank(2, 1, false), 64));
    assert!(!model76_model45_occupancy(&mask_bank(2, 1, false), 65));

    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");

    // A production allocator with no admitted target must not invent a
    // mailbox write or sound. The v4 package correctly supplies model-45
    // authority, so make target absence explicit instead of relying on the
    // historical v3 carrier omission.
    let mut no_collision = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 no-collision session");
    let no_collision_root = no_collision
        .allocate_authored_model76(112)
        .expect("authored model-76 no-collision root");
    no_collision
        .activation.model76
        .extend([116_u16, 120, 124]);
    for entity in &mut no_collision.arena.entities {
        entity.active = false;
    }
    let no_collision_rng = no_collision
        .world_objects()
        .model76_children()
        .iter()
        .filter(|child| child.parent_entity_index == no_collision_root.source_entity_index)
        .map(|child| (child.source_entity_index, child.entity_rng))
        .collect::<Vec<_>>();
    no_collision.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !no_collision.world_objects().events().iter().any(|event| {
            matches!(
                event,
                EconomyEvent::FireSphereCollisionSound {
                    source_entity_index,
                    ..
                } if *source_entity_index == no_collision_root.source_entity_index
            )
        }),
        "no-collision root emitted events: {:?}",
        no_collision.world_objects().events()
    );
    assert_eq!(
        no_collision_rng,
        no_collision
            .world_objects()
            .model76_children()
            .iter()
            .filter(|child| { child.parent_entity_index == no_collision_root.source_entity_index })
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>()
    );

    // Reach row 112 through the ordinary descriptor-backed campaign and its
    // imported switch. The export-only reset above lacks semantic bindings;
    // it remains an explicit allocator control, not the gameplay entry.
    // The local class-3/model-0 player is a genuine generic-map target.
    let run_positive = || {
        let mut session = level_two_campaign_session();
        assert!(session.semantic_level_definition().is_some());
        let baseline_hash = session.campaign_state_hash();
        let current_root_handles = |session: &Mc2Simulation| {
            session
                .world_objects()
                .live_arena_cursor_rows()
                .into_iter()
                .filter(|cursor| cursor.kind == ArenaObjectKind::AuthoredModel76)
                .map(|cursor| {
                    let view = crate::native_world::source_target::read(
                        session.source_arena(),
                        crate::native_world::source_target::Context {
                            collision_shapes: session.session.definition.collision_shapes(),
                            ..Default::default()
                        },
                        cursor.source_slot,
                    )
                    .expect("read the current typed Fire Spheres carrier")
                    .expect("the live Fire Spheres cursor retains its source occupant");
                    assert!(view.active);
                    assert_eq!((view.class, view.model), (10, 76));
                    let handle = session.source_arena().handle(cursor.source_slot).unwrap();
                    assert_eq!(handle.generation, cursor.generation);
                    handle
                })
                .collect::<Vec<_>>()
        };
        let mut pre_pass_roots = current_root_handles(&session);
        assert_eq!(
            session
                .mission()
                .authored_features()
                .iter()
                .filter(|row| row.activation_group == 10 && row.kind != 0)
                .map(|row| (row.index, row.kind, row.subtype))
                .collect::<Vec<_>>(),
            [(112, 10, 76)],
            "the switch group has one actual Fire Spheres constructor"
        );
        let switch = session
            .level2_group10_switch25
            .expect("live group-10 switch slot 25");
        let local_player = session.state.entity_index;
        assert_eq!(
            (
                session.arena.entities[usize::from(local_player)].class,
                session.arena.entities[usize::from(local_player)].model
            ),
            (3, 0)
        );
        session
            .set_entity_position(local_player, switch.position)
            .expect("move local player through the public Level 2 carrier");
        for _ in 0..level_two_model76_switch25_activation_turns(switch.phase) {
            pre_pass_roots = current_root_handles(&session);
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "ordinary model76 switch dispatch: {:?}",
                session.dispatch_events()
            );
        }
        assert!(session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 25, group: 10, authored_indices, .. }
                    if authored_indices.as_ref() == [112])));
        assert!(
            session
                .session
                .state
                .live
                .activation.consumed
                .contains(&112)
        );
        // The shared effect constructor owns this source carrier; its
        // compatibility authored_index is not an authored-record link.
        // Join the sole published constructor to its new current handle.
        let new_roots = current_root_handles(&session)
            .into_iter()
            .filter(|handle| !pre_pass_roots.contains(handle))
            .collect::<Vec<_>>();
        assert_eq!(
            new_roots.len(),
            1,
            "one new current root from group10 row112"
        );
        let root_handle = new_roots[0];
        let root = session
            .world_objects()
            .authored_model76()
            .iter()
            .find(|source| source.active && source.source_entity_index == root_handle.source_slot)
            .copied()
            .expect("switch production route publishes its canonical Fire Spheres root");
        let mut preview = session.clone();
        preview.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(
            preview.source_arena().handle(root_handle.source_slot),
            Some(root_handle)
        );
        let child = preview
            .world_objects()
            .model76_children()
            .iter()
            .find(|child| {
                child.parent_entity_index == root.source_entity_index && child.column_index == 0
            })
            .copied()
            .expect("preview retains a column-zero child");
        let child_handle = preview
            .source_arena()
            .handle(child.source_entity_index)
            .unwrap();
        let positive_position = child.position;
        session
            .set_entity_position(local_player, positive_position)
            .expect("move local player to the deterministic collision point");
        let target_before = session.arena.entities[usize::from(local_player)].clone();
        let root_before = root;
        let sound_sequence = session
            .effect_journal()
            .records()
            .last()
            .map(|row| row.sequence);
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(
            session.source_arena().handle(root_handle.source_slot),
            Some(root_handle)
        );
        assert_eq!(
            session.source_arena().handle(child_handle.source_slot),
            Some(child_handle)
        );
        let root = session
            .world_objects()
            .authored_model76()
            .iter()
            .find(|source| source.active && source.source_entity_index == root_handle.source_slot)
            .copied()
            .expect("row 112 remains live for the collision turn");
        assert_eq!(root.life, root_before.life.wrapping_sub(1));
        assert_eq!(root.phase, root_before.phase.wrapping_add(1));
        let target = &session.arena.entities[usize::from(local_player)];
        let payload_delta = target
            .source_wind_spell_payload()
            .wrapping_sub(target_before.source_wind_spell_payload());
        assert!(payload_delta > 0);
        assert_eq!(payload_delta % i32::from(root.subspell_index), 0);
        let hit_children = usize::try_from(payload_delta / i32::from(root.subspell_index))
            .expect("positive model-76 hit count fits usize");
        assert_eq!(target.source_wind_spell_owner(), root.entity_id);
        assert_eq!(target.entity_rng, target_before.entity_rng);
        assert_eq!(target.class, 3);
        assert_eq!(target.model, 0);

        let sounds = session
            .effect_journal()
            .records()
            .iter()
            .filter(|row| sound_sequence.is_none_or(|sequence| row.sequence > sequence))
            .filter_map(|row| match &row.effect {
                crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                    entity_index,
                    audio_site: crate::MissionAudioSite::FireSphereCollision,
                    sound_id,
                    ..
                }) if *entity_index == root.source_entity_index => Some((*entity_index, *sound_id)),
                _ => None,
            })
            .collect::<Vec<_>>();
        // The local-player payload counts that one target's hits. Sound 3
        // is broader: source sub_33C00 emits once for every column-zero
        // child that hits any admitted target, including v4 model-45
        // targets now backed by the qualified collision-mask carrier.
        let sound_children = session
            .world_objects()
            .model76_children()
            .iter()
            .filter(|child| {
                child.parent_entity_index == root.source_entity_index && child.column_index == 0
            })
            .count();
        assert_eq!(sounds.len(), sound_children);
        assert!(sounds.len() >= hit_children);
        assert!(
            sounds
                .iter()
                .all(|sound| { *sound == (root.source_entity_index, 3) })
        );
        let state_hash = session.campaign_state_hash();
        let event_hash = session.dispatch_observability_hash();
        session.reset();
        assert_eq!(session.campaign_state_hash(), baseline_hash);
        assert!(session.world_objects().authored_model76().is_empty());
        (state_hash, event_hash, hit_children)
    };

    let first = run_positive();
    let replay = run_positive();
    assert_eq!(first, replay);
    assert_eq!(first.2, 1);
}

#[test]
fn level_two_model76_column_zero_owner_reaches_model2_mailbox_on_production_turn() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 collision session");
    let baseline_hash = session.campaign_state_hash();
    let source = session
        .allocate_authored_model76(112)
        .expect("authored model-76 row 112");
    // The qualified reset does not carry a live model-2 target. Reuse the
    // local class-3 player row as an explicit diagnostic fixture for the
    // source's model-2 mailbox branch; the cursor and owner code remain
    // the production path, while reset reachability stays a residual.
    let target_slot = session.state.entity_index;
    let target_index = usize::from(target_slot);
    session.arena.entities[target_index].model = 2;
    session.arena.entities[target_index].active = true;
    session.arena.entities[target_index].life = 500;
    let target = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.index == target_slot)
        .expect("model-2 target");
    assert_eq!((target.class, target.model), (3, 2));
    let first_column_zero = session
        .world_objects()
        .model76_children()
        .iter()
        .find(|child| child.parent_entity_index == source.source_entity_index)
        .copied()
        .expect("model-76 column-zero child");
    assert!(first_column_zero.column_index == 0);
    assert!(first_column_zero.collision_pitch > 0);
    assert!(first_column_zero.collision_fov > 0);
    let particle = inspection
        .presentation()
        .particles
        .get(340)
        .expect("source SetEntityIndexAndRot particle 340");
    assert_eq!((particle.speed, particle.rotation_speed), (97, 100));
    let expected_axes = (
        i16::try_from(particle.rotation_speed / 2).expect("source collision yaw"),
        i16::try_from(particle.speed / 2).expect("source collision pitch"),
        i16::try_from(particle.speed / 2).expect("source collision roll"),
        i16::try_from(particle.rotation_speed / 2).expect("source collision FOV"),
    );
    assert_eq!(expected_axes, (50, 48, 48, 50));
    assert!(
        session
            .world_objects()
            .model76_children()
            .iter()
            .filter(|child| child.parent_entity_index == source.source_entity_index)
            .all(|child| (
                child.collision_yaw,
                child.collision_pitch,
                child.collision_roll,
                child.collision_fov,
            ) == expected_axes),
        "every constructed child retains the actual source particle axes in release builds"
    );
    // Keep the production turn focused on the explicitly allocated root;
    // the reset's independent class-11 producer rows would otherwise
    // activate their own model-76 families on this same pass.
    session
        .activation.model76
        .extend([116_u16, 120_u16, 124_u16]);
    let expected_hits = session
        .world_objects()
        .model76_children()
        .iter()
        .filter(|child| child.column_index == 0)
        .count();

    // Use a state-1 row with a one-tick life so the production callback
    // moves the child, probes collision, then transitions the root to
    // state 2. Widen only this diagnostic target's axes so the test does
    // not depend on an unqualified reset target's orbit position.
    session
        .set_entity_position(session.state.entity_index, first_column_zero.position)
        .expect("fixture player position updates the authoritative row and map link");
    session
        .set_entity_position(target_slot, first_column_zero.position)
        .expect("model-2 target position");
    session.arena.entities[target_index].record[86..88].copy_from_slice(&0_i16.to_le_bytes());
    session.arena.entities[target_index].record[88..90].copy_from_slice(&i16::MAX.to_le_bytes());
    session.arena.entities[target_index].record[90..92].copy_from_slice(&i16::MAX.to_le_bytes());
    session.arena.entities[target_index].record[92..94].copy_from_slice(&i16::MAX.to_le_bytes());
    session.arena.entities[target_index].record[98..102].copy_from_slice(&9_i32.to_le_bytes());
    session.arena.entities[target_index].record[102..104].copy_from_slice(&7_u16.to_le_bytes());
    session
        .fixture_world_objects_mut()
        .authored_model76
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-76 root")
        .life = 1;

    session.step_outer_turn(PlayerCommand::default(), 0);

    let target = session
        .arena
        .entities()
        .iter()
        .find(|entity| entity.index == target_slot)
        .expect("model-2 target after owner callback");
    assert_eq!(
        target.source_wind_spell_payload(),
        9 + 70 * expected_hits as i32
    );
    assert_eq!(
        target.source_wind_spell_owner(),
        first_column_zero.entity_id
    );
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredModel76,
            source_slot,
            ..
        } if *source_slot == source.source_entity_index
    )));

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert!(session.world_objects().authored_model76().is_empty());
    assert!(session.world_objects().model76_children().is_empty());
}

#[test]
fn level_two_model76_allocation_failure_rolls_back_partial_family() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-76 rollback session");
    let baseline_live = session.world_objects().live_arena_slots();
    let crafted_free_slots = vec![
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 0, 906, 905, 904, 903,
        902, 901,
    ];
    session.fixture_world_objects_mut().slots.free_slots = crafted_free_slots.clone();

    assert!(session.allocate_authored_model76(112).is_none());
    assert!(session.world_objects().authored_model76().is_empty());
    assert!(session.world_objects().model76_children().is_empty());
    assert!(session.world_objects().model76_tail_spawns().is_empty());
    assert_eq!(session.world_objects().slots.free_slots, crafted_free_slots);
    assert_eq!(session.world_objects().live_arena_slots(), baseline_live);
}

#[test]
fn level_two_shield_active_holder_ticks_through_outer_turn_and_reset() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.shared_spells().reset_hash();
    let source = authored_status_reward_prerequisite(&mut session, 6);
    assert_eq!(source.authored_index, 155);
    session
        .set_entity_position(session.state.entity_index, source.position)
        .expect("move the authoritative player to the real Shield reward");
    let acquired = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 6,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("authored family-6 acquisition");
    let cold = session
        .shared_spells()
        .shield_state()
        .expect("family-6 acquisition seeds Shield state");
    assert_eq!(cold.holder_entity_index, outcome.source_slot);
    assert_eq!(cold.active_value, 0);
    // Player slot 111 activates the selected holder before the later
    // dynamic family-6 source row. The same outer pass therefore includes
    // Shield's first active pulse rather than deferring it one turn.
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 6,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let active = session
        .shared_spells()
        .shield_state()
        .expect("selected family-6 Shield state");
    assert_eq!(active.active_value, active.activation_value - 1);
    assert_ne!(session.shared_spells().reset_hash(), baseline_hash);

    session.step_outer_turn(PlayerCommand::default(), 0);
    let stepped = session
        .shared_spells()
        .shield_state()
        .expect("Shield state after outer source turn");
    assert_eq!(stepped.active_value, active.active_value - 1);
    assert_ne!(
        stepped.parent_status_flags & crate::spell_activation::SHIELD_MANA_STATUS_BIT,
        0
    );

    session.reset();
    assert!(session.shared_spells().shield_state().is_none());
    assert_eq!(session.shared_spells().reset_hash(), baseline_hash);
}

fn spell_test_castle_upgrade_site(session: &Mc2Simulation, start: Position, current_stage: u8) -> Position {
    let player = session.state.entity_index;
    let terrain = session.canonical_terrain();
    let mut probe = session.world_objects().clone();
    let slot = probe.build_castle(start, player, terrain).unwrap();
    probe.castle_at_mut(slot).unwrap().level = current_stage;
    let class3 = probe
        .live_castles()
        .map(|row| row.source_entity_index)
        .chain(
            session
                .entities()
                .iter()
                .filter(|row| row.active && row.class == 3 && row.life >= 0)
                .map(|row| row.index),
        )
        .collect::<Vec<_>>();
    (0..=u16::MAX)
        .find_map(|tile| {
            let mut site = Position {
                x: start.x.wrapping_add(tile << 8),
                y: start.y.wrapping_add(tile & 0xff00),
                z: 0,
            };
            site.z = terrain.ground_height(site);
            probe.castle_at_mut(slot).unwrap().position = site;
            probe.castle_upgrade_site_checks(slot, terrain, &class3, session.entities())[1]
                .then_some(site)
        })
        .expect("the installed Level 2 terrain admits a controlled Castle upgrade")
}

#[test]
fn level_two_earned_rapid_fire_equips_and_casts_from_the_spell_menu() {
    use crate::campaign::backend::{
        Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign_with_owner_cache,
    };
    use crate::game_session::{
        AbandonAction, GameCommand, GameSession, SpellAssignment, SpellAssignmentHand,
    };

    let package = crate::campaign::test_fixtures::installed_level_two_package();
    let cache = crate::campaign::test_fixtures::installed_owner_cache(1);
    let definition = load_mc2_campaign_with_owner_cache(
        &package,
        &cache,
        &sim_definition::default_catalog().unwrap(),
    )
    .unwrap();
    let mut game = GameSession::open(
        &Mc2CampaignAdapter,
        std::sync::Arc::new(definition),
        47,
        Mc2CampaignInputs::with_owner_cache(package, cache),
    )
    .unwrap();
    let sim = game
        .backend_mut()
        .compatibility_campaign_mut_for_test()
        .simulation_mut();
    let player = sim.state.entity_index;
    // Resume just below the threshold. The final XP must come from a real hit.
    let threshold = SPELL_TIER_THRESHOLDS[0][1];
    sim.apply_carried_spell_progression(&[CarriedSpellProgress {
        family: 0,
        persistent_experience: threshold - 1,
        runtime_experience: 0,
        unlocked_tier: 0,
        selected_tier: 0,
    }])
    .unwrap();
    let site = spell_test_castle_upgrade_site(sim, sim.state.position, 3);
    {
        let mut world = sim.fixture_world_objects_mut();
        let slot = world.build_castle(site, player).unwrap();
        let root = world.castle_at_mut(slot).unwrap();
        root.level = 3;
        root.action = 5;
        root.build_state = 0;
        assert!(world.step_castle_action(slot));
        assert_eq!(world.castle_at(slot).unwrap().level, 4);
    }
    assert_eq!(
        sim.shared_spells().local_player().spell_unlocked_levels[0],
        0
    );
    fire_level_two_model32_group(sim, 21);
    let bee_slot = sim
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index().is_some())
        .unwrap()
        .source_entity_index;
    let target = drive_level_two_bee_to_action17_for_fireball(sim, bee_slot).position;
    let position = Position {
        x: target.x.wrapping_add(256),
        y: target.y.wrapping_add(1024),
        z: target.z + 512,
    };
    sim.set_entity_position(player, position).unwrap();
    sim.state.yaw = 0;
    sim.state.display_pitch = 0;
    sim.state.effective_pitch = 0;
    sim.state.actual_speed = 0;
    sim.state.target_speed = 0;
    let launch = Position {
        x: target.x,
        z: position.z + sim.entities()[usize::from(player)].array_fov(),
        ..position
    };
    let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, target);
    game.advance(
        game.identity().guard(),
        GameCommand {
            cast_left: true,
            look_pitch: pitch,
            ..Default::default()
        },
    )
    .unwrap();
    for _ in 0..12 {
        if game
            .backend()
            .compatibility_campaign()
            .simulation()
            .shared_spells()
            .spell_experience()[0]
            > 0
        {
            break;
        }
        game.advance(game.identity().guard(), GameCommand::default())
            .unwrap();
    }
    let fireball = |game: &GameSession<crate::campaign::backend::Mc2CampaignBackend>| {
        game.backend()
            .render_observation()
            .player_spells
            .into_iter()
            .find(|spell| spell.id.as_str() == "spell.fireball")
            .unwrap()
    };
    let upgraded = fireball(&game);
    let help = upgraded.menu_help.unwrap();
    assert_eq!(
        (upgraded.unlocked_tier, upgraded.tier, help.selected_tier),
        (1, 0, 0)
    );
    assert_eq!(help.experience, threshold);
    assert!(help.definition_enabled && !help.castle_blocked[1]);
    assert!(game.backend().render_observation().player_vitals.mana >= help.tier_mana_costs[1]);

    let menu = |action| GameCommand {
        abandon_action: Some(action),
        ..GameCommand::default()
    };
    let rapid_shots = |sim: &Mc2Simulation| {
        sim.world_objects()
            .fireball_projectiles()
            .iter()
            .filter(|shot| {
                shot.active
                    && shot.owner_entity_index == player
                    && shot.payload
                        == i32::from(crate::level_definition::FIREBALL_PROPERTIES.tiers[1].power)
            })
            .map(|shot| {
                (
                    shot.source_entity_index,
                    sim.world_objects()
                        .slot_generation(shot.source_entity_index),
                )
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    for hand in [SpellAssignmentHand::Left, SpellAssignmentHand::Right] {
        game.advance(game.identity().guard(), menu(AbandonAction::OpenSpellMenu))
            .unwrap();
        game.advance(
            game.identity().guard(),
            GameCommand {
                assign_spell: Some(SpellAssignment {
                    spell_id: upgraded.id.clone(),
                    tier: 1,
                    hand,
                    holder_actor: None,
                }),
                ..GameCommand::default()
            },
        )
        .unwrap();
        game.advance(game.identity().guard(), menu(AbandonAction::CloseSpellMenu))
            .unwrap();
        for _ in 0..12 {
            game.advance(game.identity().guard(), GameCommand::default())
                .unwrap();
        }
        let sim = game
            .backend_mut()
            .compatibility_campaign_mut_for_test()
            .simulation_mut();
        let owner = sim.shared_spells().local_player();
        let left = hand == SpellAssignmentHand::Left;
        assert_eq!(
            if left {
                owner.left_subspell_index
            } else {
                owner.right_subspell_index
            },
            1
        );
        assert_eq!(owner.family_selected_tiers[0], 1);
        assert_eq!(
            sim.world_objects().castle_for_owner(player).unwrap().level,
            4
        );
        let position = Position {
            z: 12_000,
            ..sim.state.position
        };
        sim.set_entity_position(player, position).unwrap();
        let before = rapid_shots(sim);
        assert_eq!(fireball(&game).tier, 1);
        game.advance(
            game.identity().guard(),
            GameCommand {
                cast_left: left,
                cast_right: !left,
                ..GameCommand::default()
            },
        )
        .unwrap();
        let sim = game.backend().compatibility_campaign().simulation();
        assert_eq!(
            rapid_shots(sim).difference(&before).count(),
            1,
            "the equipped hand must launch a fresh Rapid Fire projectile"
        );
        assert_eq!(
            sim.shared_spells().player_entity().mana_regen,
            -help.tier_mana_costs[1]
        );
        let mana_after_press = sim.shared_spells().player_entity().mana;
        let rapid_fire_cost = 250;
        assert_eq!(help.tier_mana_costs[1], rapid_fire_cost);
        assert!(mana_after_press >= 3 * rapid_fire_cost);

        // Held input renews the activation every turn until release or low mana.
        // Count new slot generations so shared sprite art cannot hide a missing shot.
        for held_turn in 1..=2 {
            game.advance(
                game.identity().guard(),
                GameCommand {
                    cast_left_held: left,
                    cast_right_held: !left,
                    ..GameCommand::default()
                },
            )
            .unwrap();
            let sim = game.backend().compatibility_campaign().simulation();
            let caster = sim.shared_spells().player_entity();
            assert_eq!(rapid_shots(sim).difference(&before).count(), held_turn + 1);
            assert_eq!(
                caster.mana,
                mana_after_press - held_turn as i32 * rapid_fire_cost
            );
            assert_eq!(caster.mana_regen, -rapid_fire_cost);
        }

        for idle_turn in 0..11 {
            game.advance(game.identity().guard(), GameCommand::default())
                .unwrap();
            let sim = game.backend().compatibility_campaign().simulation();
            let caster = sim.shared_spells().player_entity();
            assert_eq!(rapid_shots(sim).difference(&before).count(), 3);
            assert_eq!(caster.mana, mana_after_press - 3 * rapid_fire_cost);
            if idle_turn < 10 {
                assert_eq!(caster.mana_regen, 0);
            }
        }
    }
}

#[test]
fn level_two_fireball_tiers_reach_actor_hit_experience_and_fire_spheres() {
    let package = crate::campaign::test_fixtures::installed_level_two_package();
    let gameplay_cache = crate::campaign::test_fixtures::installed_owner_cache(1);
    for tier in 0..=2 {
        let mut session = crate::campaign::CampaignSession::open_with_owner_cache(
            &package,
            &gameplay_cache,
            crate::campaign::spec::CampaignSelection::LEVEL2,
        )
        .expect("the actual installed package/cache pair")
        .simulation()
        .clone();
        fire_level_two_model32_group(&mut session, 21);
        let bee_slot = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
            .unwrap()
            .source_entity_index;
        let player = session.state.entity_index;
        // The installed Level 2 starting inventory owns this holder. Supply
        // controlled progression and mana to isolate each real tier's delivery;
        // neither value is presented as an earned campaign result.
        session
            .fixture_shared_spells_mut()
            .award_spell_experience(player, 0, 5_000);
        let castle_position = if tier == 2 {
            spell_test_castle_upgrade_site(&session, session.state.position, 5)
        } else {
            Position::default()
        };
        let castle = session
            .fixture_world_objects_mut()
            .build_castle_at(
                castle_position,
                castle_position,
                player,
                false,
                true,
            )
            .expect("ordinary Castle constructor");
        session.fixture_world_objects_mut().castle.first_mut().unwrap().mana = 10_000;
        assert_eq!(session.world_objects().player_castle_entity_index(), castle);
        {
            let mut shared = session.fixture_shared_spells_mut();
            shared.player_entity.set_mana(10_000);
            shared.player_entities[0] = shared.player_entity.clone();
            shared.caster.mana = 10_000;
            shared.player_mana = 10_000;
        }
        session.arena.entities[usize::from(player)].set_mana(10_000);
        let ui_index = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 0)
            .unwrap() as i8;
        session.step_outer_turn(
            PlayerCommand {
                opcode: 31,
                argument_1: ui_index,
                argument_2: tier,
                ..PlayerCommand::default()
            },
            0,
        );
        let bee = drive_level_two_bee_to_action17_for_fireball(&mut session, bee_slot);
        session
            .set_entity_position(
                player,
                Position {
                    x: bee.position.x.wrapping_add(256),
                    // Tier 2 would otherwise hit and hide in the launch
                    // pass. Leave one source move for the collision and
                    // allocation-failure checks below to observe it live.
                    y: bee.position.y.wrapping_add(if tier == 2 { 768 } else { 384 }),
                    z: bee.position.z.wrapping_sub(session.state.entity_fov),
                },
            )
            .unwrap();
        session.state.yaw = 0;
        session.state.display_pitch = 0;
        session.state.effective_pitch = 0;
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        let experience_before = session.shared_spells().spell_experience()[0];
        let holder_slot = session.shared_spells().local_player().enabled_spell_holders[0];
        let holder = session.shared_spells().pickup(holder_slot).unwrap();
        let source_castle_gate =
            session.session.definition.fireball_properties.tiers[tier as usize].castle_mana_required;
        assert_eq!(holder.mana_regen, source_castle_gate);
        let source_cost = holder.max_mana;
        assert!(session.shared_spells().player_entity().mana >= source_cost);
        if tier == 2 {
            assert_eq!(source_castle_gate, 160_000);
            let mut below_gate = session.clone();
            assert!(below_gate.world_objects().castle().unwrap().mana < source_castle_gate);
            below_gate.step_outer_turn(
                PlayerCommand {
                    flags: 0x10,
                    ..PlayerCommand::default()
                },
                0,
            );
            assert!(
                below_gate.world_objects().fireball_projectiles().is_empty(),
                "the real tier-2 hand request cannot bypass its Castle-mana gate"
            );
            assert_eq!(
                below_gate
                    .shared_spells()
                    .pickup(holder_slot)
                    .unwrap()
                    .active_value,
                0
            );
            assert_eq!(
                below_gate.shared_spells().spell_experience()[0],
                experience_before
            );
            assert_eq!(
                below_gate.shared_spells().player_entity().mana,
                session.shared_spells().player_entity().mana
            );
            // Controlled late-stage prerequisite: stage a source stage-5
            // Castle at a source-valid site and execute the real stage-6
            // upgrade callback. This does not claim an earned upgrade or
            // an earned 160,000 mana balance in Level 2.
            let mut economy = session.fixture_world_objects_mut();
            for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
                economy.set_castle_stage_footprint(stage, footprint);
            }
            let root = economy.castle_at_mut(castle).unwrap();
            root.level = 5;
            root.action = 5;
            root.build_state = 0;
            assert!(economy.step_castle_action(castle));
            let root = economy.castle_at(castle).unwrap();
            assert_eq!((root.level, root.mana_capacity), (6, 317_400));
            assert!(economy.set_castle_mana_prerequisite_for_test(castle, source_castle_gate));
            assert_eq!(economy.castle_at(castle).unwrap().mana_capacity, 317_400);
        }
        let fire_before = session.context.spell_fire.clone();
        let player_before = session.shared_spells().player_entity().clone();
        let cast_evidence = session.step_outer_turn(
            PlayerCommand {
                flags: 0x10,
                ..PlayerCommand::default()
            },
            0,
        );
        assert_eq!(
            cast_evidence.len(),
            1,
            "Fireball cast commits: {:?}",
            session.dispatch_events()
        );
        assert_eq!(session.shared_spells().player_entity().mana_regen, -source_cost,
            "the real hand cast queues its complete tier-{tier} source charge");
        let flyer = session
            .world_objects()
            .fireball_projectiles()
            .iter()
            .find(|row| row.active && row.owner_entity_index == player)
            .copied()
            .unwrap_or_else(|| {
                panic!(
                    "ordinary tier-{tier} hand fire constructs a projectile: player_before={player_before:?}, player_after={:?}, fire_before={fire_before:?}, fire_after={:?}, projectiles={:?}, economy_events={:?}, dispatch={:?}",
                    session.shared_spells().player_entity(),
                    session.context.spell_fire,
                    session.world_objects().fireball_projectiles(),
                    session.world_objects().events(),
                    session.dispatch_events()
                )
            });
        assert_eq!(
            (flyer.source_model, flyer.action),
            if tier == 2 { (28, 29) } else { (0, 0) }
        );
        if tier == 2 {
            let mut arena = session.session.state.live.arena.clone();
            let terrain = session.canonical_terrain().clone();
            let mut probe = arena.clone();
            let collision = probe.objects.advance_fireball_projectile_slot(
                flyer.source_entity_index,
                &terrain,
                &probe.entities,
                true,
            );
            assert_eq!(collision.direct_hit_owner, Some(player));
            // Exercise the same actual cast and collision with and without
            // source word26. Unlike common 65820, Fireball's actual 65C20
            // awards family0 after successful actor impact even without a
            // holder; the two callback policies must remain distinct.
            for holder_present in [true, false] {
                let mut control = arena.clone();
                let mut control_terrain = terrain.clone();
                if !holder_present {
                    control
                        .objects
                        .fireball_projectiles
                        .iter_mut()
                        .find(|row| row.source_entity_index == flyer.source_entity_index)
                        .unwrap()
                        .holder_entity_index = 0;
                }
                let hit = crate::native_world::effects::step_projectile(
                    &mut control,
                    &mut control_terrain,
                    &session.session.definition.presentation.particles,
                    flyer.source_entity_index,
                    crate::native_world::source_target::Context {
                        spells: Some(&session.session.state.live.shared_spells),
                        ..crate::native_world::source_target::Context::from_ordinary(
                            &session.session.state.live.goats,
                            &session.session.state.live.ordinary,
                        )
                    },
                    &[],
                    0,
                    None,
                )
                .unwrap();
                assert!(hit.impact_slot.is_some(), "actual actor impact allocates");
                assert!(hit.collision_target.is_some(), "the target is an actor");
                assert_eq!(hit.direct_hit_owner, Some(player));
                assert_eq!(hit.direct_hit_family, Some(0));
            }
            // AddFireSpheres needs 26 actual arena rows. Failed allocation
            // must retain the flyer and return no XP award to its dispatcher.
            arena.objects.slots.free_slots.truncate(25);
            let mut terrain = terrain;
            let failed = crate::native_world::effects::step_projectile(
                &mut arena,
                &mut terrain,
                &session.session.definition.presentation.particles,
                flyer.source_entity_index,
                crate::native_world::source_target::Context {
                    spells: Some(&session.session.state.live.shared_spells),
                    ..crate::native_world::source_target::Context::from_ordinary(
                        &session.session.state.live.goats,
                        &session.session.state.live.ordinary,
                    )
                },
                &[],
                0,
                None,
            )
            .unwrap();
            assert!(failed.live);
            assert_eq!(failed.impact_slot, None);
            assert_eq!(failed.direct_hit_owner, None);
        }
        for _ in 0..16 {
            let evidence = session.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                evidence.len(),
                1,
                "Fireball target pass commits: {:?}",
                session.dispatch_events()
            );
            if session.shared_spells().spell_experience()[0] != experience_before {
                break;
            }
        }
        assert_eq!(
            session.shared_spells().spell_experience()[0],
            experience_before + 1,
            "tier {tier} actor impact awards family-zero XP after its effect allocation; flyer={:?}, events={:?}",
            session
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|row| row.source_entity_index == flyer.source_entity_index),
            session
                .world_objects()
                .events()
                .iter()
                .rev()
                .take(8)
                .collect::<Vec<_>>()
        );
        if tier == 2 {
            let root = session
                .world_objects()
                .authored_model76()
                .iter()
                .find(|row| row.entity_id == player)
                .unwrap();
            assert_eq!((root.model, root.action), (76, 83));
            assert_eq!(root.max_life, 30);
            assert_eq!(root.subspell_index, 180);
            let children = session
                .world_objects()
                .model76_children()
                .iter()
                .filter(|row| row.parent_entity_index == root.source_entity_index)
                .collect::<Vec<_>>();
            assert_eq!(children.len(), 25);
            assert!(children.iter().all(|row| row.entity_id == player));
        }
    }
}

#[test]
fn level_two_cold_shield_and_invisible_menu_tiers_reach_typed_holder_visit() {
    for (family, authored_index) in [(6, 155), (11, 156)] {
        let mut session = level_two_campaign_session();
        let group = session
            .mission()
            .authored_features()
            .iter()
            .find(|feature| feature.index == authored_index)
            .unwrap()
            .activation_group;
        // Stage the authored group boundary, then use its actual constructor
        // and ordinary overlap acquisition. Objective completion is separate
        // from the cold menu/profile behavior under test.
        session
            .activate_authored_group_prerequisite_for_test(u16::try_from(group).unwrap())
            .unwrap();
        let source = session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|source| source.authored_index == authored_index)
            .copied()
            .expect("authored group spell constructor");
        session
            .set_entity_position(session.state.entity_index, source.position)
            .unwrap();
        for _ in 0..4 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            if session.shared_spells().local_player().enabled_spell_holders[family] != 0 {
                break;
            }
        }
        let holder_index = session.shared_spells().local_player().enabled_spell_holders[family];
        assert_eq!(holder_index, source.source_entity_index);
        let ui_index = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|candidate| usize::from(*candidate) == family)
            .unwrap() as i8;
        for (opcode, tier) in [(31, 1), (32, 2), (31, 0)] {
            session.step_outer_turn(
                PlayerCommand {
                    opcode,
                    argument_1: ui_index,
                    argument_2: tier,
                    ..PlayerCommand::default()
                },
                0,
            );
            let profile =
                crate::spell_activation::spell_tier_profile(family as u8, tier as u8)
                    .unwrap();
            let shared = session.shared_spells();
            let holder = shared.pickup(holder_index).unwrap();
            assert_eq!(holder.level_gate, tier);
            assert_eq!(holder.activation_value, profile.word_0x30);
            assert_eq!(holder.max_mana, profile.max_mana);
            if family == 6 {
                let state = shared.shield_state().unwrap();
                assert_eq!(state.tier, tier as u8);
                assert_eq!(state.active_value, 0);
                assert_eq!(state.activation_value, profile.word_0x30 as i16);
                assert_eq!(state.mana_cost, profile.max_mana);
            } else {
                let state = shared.invisible_state().unwrap();
                assert_eq!(state.tier, tier as u8);
                assert_eq!(state.active_value, 0);
                assert_eq!(state.activation_value, profile.word_0x30 as i16);
                assert_eq!(state.mana_cost, profile.max_mana);
                assert_eq!(state.mana_regen_requirement, profile.mana_regen);
            }
        }
        if family == 11 {
            // The actual reward holder above now fires through the selected
            // left hand. Supply its source Castle/mana predicate explicitly;
            // this check does not stand in for earning a Castle in a mission.
            let player = session.state.entity_index;
            let castle = session
                .fixture_world_objects_mut()
                .build_castle_at(
                    Position::default(),
                    Position::default(),
                    player,
                    false,
                    true,
                )
                .expect("source Castle constructor");
            let gate = session.shared_spells().pickup(holder_index).unwrap().mana_regen;
            assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, gate));
            let casting_mana = session.shared_spells().pickup(holder_index).unwrap()
                .max_mana.saturating_add(1_000);
            session.fixture_shared_spells_mut().set_local_player_mana_for_test(casting_mana);
            session.arena.entities[usize::from(player)].set_mana(casting_mana);
            if let Some(fire) = session.context.spell_fire.as_mut() {
                fire.caster.mana = casting_mana;
            }
            let before = session.shared_spells().spell_experience()[11];
            session.step_outer_turn(
                PlayerCommand {
                    flags: 0x10,
                    ..PlayerCommand::default()
                },
                0,
            );
            assert_eq!(
                session.shared_spells().spell_experience()[11],
                before + 1,
                "fresh Invisible pulse reaches source player experience"
            );
            assert_eq!(
                session.players[0].runtime_spell_experience[11],
                before + 1,
                "canonical publication retains the awarded experience"
            );
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                session.shared_spells().spell_experience()[11],
                before + 1,
                "sustained Invisible does not award a second fresh-pulse point"
            );

            // sub_6B1C0 writes the holder bit and its nonplayer A4; the
            // source does not set that bit on the parent. The ordinary Bee
            // targeter checks the candidate player's bit instead. Exercise
            // that distinction with the same acquired and publicly cast
            // holder, rather than assuming that the A4 mode hides the player.
            let holder_handle = session.source_arena().handle(holder_index).unwrap();
            let holder = session.shared_spells().pickup(holder_index).unwrap();
            assert!(holder.active_value > 0);
            assert_ne!(holder.control_flags & INVISIBLE_STATUS_BIT, 0);
            assert_eq!(
                session.entities()[usize::from(player)].control_flags & INVISIBLE_STATUS_BIT,
                0
            );
            assert_eq!(
                session
                    .shared_spells()
                    .global_special_state()
                    .visibility_mode,
                1
            );
            fire_level_two_model32_group(&mut session, 21);
            let bee_before = session
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
                .copied()
                .expect("actual authored Bee from the group producer");
            assert_ne!(
                bee_before.target_entity_index,
                Some(player),
                "the source Bee must select the player after the cast, not inherit a target"
            );
            let bee_handle = session
                .source_arena()
                .handle(bee_before.source_entity_index)
                .unwrap();
            let mut engagement = Vec::new();
            for _ in 0..128 {
                let bee = session
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .find(|bee| bee.source_entity_index == bee_before.source_entity_index)
                    .copied()
                    .expect("same authored Bee remains live");
                if bee.action == 18 && bee.target_entity_index == Some(player) {
                    break;
                }
                assert!(
                    session
                        .shared_spells()
                        .pickup(holder_index)
                        .unwrap()
                        .active_value
                        > 1,
                    "Invisible must still be active while the ordinary Bee selects its target"
                );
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
                .find(|bee| bee.source_entity_index == bee_before.source_entity_index)
                .expect("same authored Bee after normal source visits");
            assert_eq!(
                session
                    .source_arena()
                    .handle(bee_before.source_entity_index),
                Some(bee_handle)
            );
            assert_eq!(
                session.source_arena().handle(holder_index),
                Some(holder_handle)
            );
            assert!(
                session
                    .shared_spells()
                    .pickup(holder_index)
                    .unwrap()
                    .active_value
                    > 0
            );
            assert!(
                bee.action == 18 && bee.target_entity_index == Some(player),
                "source Bee should follow its player-bit predicate while the holder A4 mode is active: {engagement:?}, Bee={bee:?}"
            );
        }
    }
}

#[test]
fn acquired_invisible_controls_actual_nyphur_player_selection_through_expiry() {
    let mut session = level_two_campaign_session();
    let player = session.state.entity_index;
    let source = authored_status_reward_prerequisite(&mut session, INVISIBLE_FAMILY);
    session
        .set_entity_position(player, source.position)
        .unwrap();
    for _ in 0..4 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.shared_spells().local_player().enabled_spell_holders[11] != 0 {
            break;
        }
    }
    let holder_slot = session.shared_spells().local_player().enabled_spell_holders[11];
    assert_eq!(
        holder_slot, source.source_entity_index,
        "real authored reward becomes the holder"
    );
    let holder_handle = session.source_arena().handle(holder_slot).unwrap();
    let rival = session
        .players()
        .iter()
        .find(|row| row.is_ai)
        .unwrap()
        .entity_index;
    let rival_handle = session.source_arena().handle(rival).unwrap();

    // Controlled late-entry resource prerequisite: use the real Castle stage
    // transition and only a balance its actual stage-6 capacity can hold.
    // The player and Nyphur still obtain max-mana/pressure from source visits.
    let castle_position = spell_test_castle_upgrade_site(&session, session.state.position, 5);
    let castle = session
        .fixture_world_objects_mut()
        .build_castle(castle_position, player)
        .unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        let root = economy.castle_at_mut(castle).unwrap();
        root.level = 5;
        root.action = 5;
        root.build_state = 0;
        assert!(economy.step_castle_action(castle));
        assert_eq!(economy.castle_at(castle).unwrap().level, 6);
        assert!(economy.castle_at(castle).unwrap().mana_capacity >= 300_000);
        assert!(economy.set_castle_mana_prerequisite_for_test(castle, 300_000));
    }
    session
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(5_000);
    session.arena.entities[usize::from(player)].set_mana(5_000);
    if let Some(fire) = session.context.spell_fire.as_mut() {
        fire.caster.mana = 5_000;
    }
    let approach_rival = |session: &mut Mc2Simulation| {
        let mut position = session.entities()[usize::from(rival)].position;
        position.x = position.x.wrapping_add(1024);
        session
            .set_entity_position(player, position)
            .unwrap();
    };
    approach_rival(&mut session);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let common = session.nyphur_common_upkeep().unwrap();
    let player_row = &session.entities()[usize::from(player)];
    let color = usize::from(
        session
            .players()
            .iter()
            .find(|row| row.entity_index == player)
            .unwrap()
            .player_color_index(),
    );
    let threshold = i32::from(common.array_0x1fc[4 * color + 4]);
    let pressure = 50_000_i32
        .wrapping_sub((player_row.max_mana / 10).wrapping_mul(i32::from(common.word_0x242)) / 255);
    assert!(
        pressure <= threshold,
        "source Nyphur player gate must be funded: max={}, pressure={pressure}, threshold={threshold}",
        player_row.max_mana
    );
    assert_eq!(
        session.nyphur_dispatch_state_byte(),
        0,
        "ordinary rival must still be in its selector state"
    );
    let acquired_entry = session.clone();
    for tier in 0_u8..=2 {
        let mut session = acquired_entry.clone();
        if tier > 0 {
            // Controlled carried progression makes these supported tiers
            // available; it does not claim the XP was earned in this entry.
            session
                .apply_carried_spell_progression(&[CarriedSpellProgress {
                    family: INVISIBLE_FAMILY,
                    persistent_experience: SPELL_TIER_THRESHOLDS[11][usize::from(tier)],
                    runtime_experience: 0,
                    unlocked_tier: tier as i8,
                    selected_tier: tier as i8,
                }])
                .expect("controlled carried Invisible progression");
            let ui = crate::SOURCE_SPELL_INDEX_MAP
                .iter()
                .position(|family| *family == INVISIBLE_FAMILY)
                .unwrap() as i8;
            session.step_outer_turn(
                PlayerCommand {
                    opcode: 31,
                    argument_1: ui,
                    argument_2: tier as i8,
                    ..PlayerCommand::default()
                },
                0,
            );
        }
        let physical = session.shared_spells().pickup(holder_slot).unwrap();
        let profile =
            crate::spell_activation::spell_tier_profile(INVISIBLE_FAMILY, tier).unwrap();
        assert_eq!(physical.level_gate, tier as i8);
        assert_eq!(physical.activation_value, profile.word_0x30);
        assert_eq!(physical.subspell_index, profile.subspell_index);
        assert_eq!(physical.max_mana, profile.max_mana);
        assert_eq!(physical.source_spell_parent_entity_index(), player);
        let player_mana = profile.max_mana.saturating_add(1_000);
        session.fixture_shared_spells_mut().set_local_player_mana_for_test(player_mana);
        session.arena.entities[usize::from(player)].set_mana(player_mana);
        if let Some(fire) = session.context.spell_fire.as_mut() {
            fire.caster.mana = player_mana;
        }
        assert_eq!(
            session.nyphur_dispatch_state_byte(),
            0,
            "tier {tier} retains the ordinary selector state before the comparison"
        );
        let player_handle = session.source_arena().handle(player).unwrap();
        let mut visible = session.clone();
        let mut before_selection = None;
        for turn in 0..128 {
            approach_rival(&mut visible);
            let phase = visible.entities()[usize::from(rival)].phase;
            visible.step_outer_turn(PlayerCommand::default(), 0);
            let actor = &visible.entities()[usize::from(rival)];
            if visible.nyphur_dispatch_state_byte() == 8 && actor.source_word_96() == player {
                before_selection = Some((turn, phase));
                break;
            }
        }
        let (before_turn, selected_phase) = before_selection
            .expect("ordinary Nyphur must naturally select the eligible player before the cast");

        // The actual hand assigned by acquisition receives a normal public fire
        // command. No AI target, latch, mode or holder timer is supplied here.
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
            panic!("ordinary acquisition must bind Invisible to a real hand")
        };
        approach_rival(&mut session);
        let cast_phase = session.entities()[usize::from(rival)].phase;
        session.step_outer_turn(
            PlayerCommand {
                flags: fire_flag,
                ..PlayerCommand::default()
            },
            0,
        );
        assert!(
            session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value
                > 0
        );
        let observed_selector_visit = |session: &Mc2Simulation, phase| {
            phase == selected_phase
                && session.nyphur_dispatch_traces().iter().any(|trace| {
                    trace.source_slot == rival
                        && trace.state_byte == 0
                        && trace
                            .calls
                            .iter()
                            .any(|call| matches!(call, RivalWizardDispatchCall::Sub12e70))
                })
        };
        let mut saw_selector_visit = observed_selector_visit(&session, cast_phase);
        for _ in 0..=before_turn {
            approach_rival(&mut session);
            let phase = session.entities()[usize::from(rival)].phase;
            session.step_outer_turn(PlayerCommand::default(), 0);
            saw_selector_visit |= observed_selector_visit(&session, phase);
            let holder = session.shared_spells().pickup(holder_slot).unwrap();
            assert!(
                holder.active_value > 0,
                "the comparison is inside the real Invisible lifetime"
            );
            assert_ne!(
                (
                    session.nyphur_dispatch_state_byte(),
                    session.entities()[usize::from(rival)].source_word_96()
                ),
                (8, player),
                "the active acquired holder excludes this player from source Nyphur selection"
            );
        }
        assert!(
            saw_selector_visit,
            "the active comparison must include Nyphur's same due selector visit"
        );
        assert_eq!(
            session
                .shared_spells()
                .global_special_state()
                .visibility_mode,
            tier + 1,
            "the actual first pulse publishes the source tier's A4 visibility mode"
        );
        for _ in 0..=usize::from(
            session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .activation_value,
        ) {
            if session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value
                == 0
            {
                break;
            }
            approach_rival(&mut session);
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert_eq!(
            session
                .shared_spells()
                .pickup(holder_slot)
                .unwrap()
                .active_value,
            0,
            "Invisible expires through ordinary source visits"
        );
        assert_eq!(
            session
                .shared_spells()
                .global_special_state()
                .visibility_mode,
            0,
            "ordinary expiry clears the holder's source A4 visibility mode"
        );
        let mut selected_after = false;
        for _ in 0..1024 {
            approach_rival(&mut session);
            session.step_outer_turn(PlayerCommand::default(), 0);
            let actor = &session.entities()[usize::from(rival)];
            if session.nyphur_dispatch_state_byte() == 8 && actor.source_word_96() == player {
                selected_after = true;
                break;
            }
        }
        assert!(
            selected_after,
            "the actual Nyphur must naturally select the same player again after expiry"
        );
        assert_eq!(
            session.source_arena().handle(holder_slot),
            Some(holder_handle)
        );
        assert_eq!(session.source_arena().handle(player), Some(player_handle));
        assert_eq!(session.source_arena().handle(rival), Some(rival_handle));
    }
}

#[test]
fn level_three_acquired_shield_charge_reaches_player_upkeep() {
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level3-day-block32-campaign-recipe-v2");
    let mut campaign = crate::campaign::CampaignSession::open(
        package,
        crate::campaign::spec::CampaignSelection::LEVEL3,
    )
    .expect("installed Level 3 descriptor");
    let player = campaign
        .simulation()
        .shared_spells()
        .local_player()
        .entity_index;
    let pickup = campaign.simulation().entities()[124].clone();
    assert_eq!((pickup.class, pickup.model, pickup.action), (15, 6, 19));
    campaign
        .simulation_mut()
        .set_entity_position(player, pickup.position)
        .expect("player approaches the reset-imported Shield pickup");
    for _ in 0..4 {
        campaign.step(PlayerCommand::default(), 0);
        if campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[6]
            == pickup.index
        {
            break;
        }
    }
    assert_eq!(
        campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[6],
        pickup.index,
        "ordinary pickup callback installs the actual holder"
    );
    let ui_index = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 6)
        .expect("Shield menu binding") as i8;
    campaign.step(
        PlayerCommand {
            opcode: 31,
            argument_1: ui_index,
            argument_2: 0,
            ..PlayerCommand::default()
        },
        0,
    );
    for _ in 0..8 {
        campaign.step(
            PlayerCommand {
                flags: 0x10,
                ..PlayerCommand::default()
            },
            0,
        );
        if campaign
            .simulation()
            .shared_spells()
            .shield_state()
            .is_some_and(|shield| shield.active_value > 0)
        {
            break;
        }
    }
    let shared = campaign.simulation().shared_spells();
    let armed = shared.shield_state().expect("acquired Shield state");
    assert!(pickup.index < player, "holder visits before its caster");
    assert_eq!(armed.active_value, armed.activation_value);
    assert_eq!(armed.tier, 0);
    let mana_before_charge = shared.player_mana();
    assert!(mana_before_charge >= armed.mana_cost);

    // The next numeric holder visit produces the negative regen mailbox;
    // the later player visit in that same pass consumes it into actual mana.
    campaign.step(PlayerCommand::default(), 0);
    let shared = campaign.simulation().shared_spells();
    let first = shared.shield_state().expect("first Shield pulse");
    assert_eq!(first.active_value, armed.active_value - 1);
    assert_eq!(shared.player_mana(), mana_before_charge - armed.mana_cost);
    assert_eq!(shared.player_entity().mana, shared.player_mana());
    assert_eq!(
        campaign.simulation().entities()[usize::from(player)].mana,
        shared.player_mana(),
        "numeric arena and HUD mana observe the consumed charge"
    );
    let mana_after_charge = shared.player_mana();
    campaign.step(PlayerCommand::default(), 0);
    assert_eq!(
        campaign.simulation().shared_spells().player_mana(),
        mana_after_charge,
        "sustained Shield suppresses recharge without charging again"
    );
}

#[test]
fn level_two_shield_damage_consumer_updates_parent_and_holder_projection() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.shared_spells().reset_hash();
    let source = authored_status_reward_prerequisite(&mut session, 6);
    assert_eq!(source.authored_index, 155);
    session
        .set_entity_position(session.state.entity_index, source.position)
        .expect("move the authoritative player to the real Shield reward");
    let acquired = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 6,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("authored family-6 acquisition");
    assert!(session.fixture_shared_spells_mut().activate_shield(256, false));

    // The normal source route establishes the active mana-status phase
    // before the hit consumer runs; this is not a direct ShieldState test.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let active = session
        .shared_spells()
        .shield_state()
        .expect("active family-6 Shield state");
    assert_ne!(
        active.parent_status_flags & crate::spell_activation::SHIELD_MANA_STATUS_BIT,
        0
    );

    let mana_after_player_upkeep = {
        let parent = &session.arena.entities[usize::from(active.parent_entity_index)];
        assert_eq!(
            (parent.mana, parent.mana_regen),
            (active.parent_mana, active.parent_mana_regen)
        );
        assert_eq!(parent.mana_regen, -active.mana_cost);
        // The player's earlier source visit pays the fresh pulse's deferred
        // charge before this later holder consumes the accepted hit.
        parent
            .mana
            .wrapping_add(parent.mana_regen)
            .clamp(0, parent.max_mana)
    };

    assert!(
        session
            .fixture_shared_spells_mut()
            .submit_shield_damage(active.parent_entity_index, 100, 152,)
    );
    let other_holder = session.shared_spells().speed_holder().entity_index;
    assert_ne!(other_holder, outcome.source_slot);
    assert!(
        session
            .fixture_shared_spells_mut()
            .consume_shield_damage_mailbox(other_holder)
            .is_none(),
        "another source holder cannot drain the accepted Shield hit"
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    let damage = session
        .shared_spells()
        .pickup_events()
        .iter()
        .find_map(|event| match event {
            SpellEvent::ShieldDamageApplied { damage, .. } => Some(*damage),
            _ => None,
        })
        .expect("active source route consumes the Shield hit mailbox");
    assert_eq!(damage.raw_damage, 100);
    assert_eq!(damage.applied_damage, 25);
    assert_eq!(damage.mana_drained, 25);
    let after = session
        .shared_spells()
        .shield_state()
        .expect("Shield state remains projected after hit");
    assert_eq!(after.parent_life, active.parent_life - 25);
    assert_eq!(
        after.parent_mana,
        mana_after_player_upkeep - damage.mana_drained
    );
    assert_eq!(after.experience_awarded, active.experience_awarded + 1);
    assert_eq!(
        damage.status_after & crate::spell_activation::SHIELD_MANA_STATUS_BIT,
        0
    );
    let holder = session
        .shared_spells()
        .dynamic_pickups()
        .iter()
        .find(|entity| entity.index == outcome.source_slot)
        .expect("active Shield holder projection");
    assert_eq!(
        holder.record_bytes()[50..52],
        after.active_value.to_le_bytes()
    );
    assert_eq!(
        holder.record_bytes()[44..46],
        after.parent_entity_index.to_le_bytes()
    );
    assert_ne!(session.shared_spells().reset_hash(), baseline_hash);

    session.reset();
    assert!(session.shared_spells().shield_state().is_none());
    assert_eq!(session.shared_spells().reset_hash(), baseline_hash);
}

#[test]
fn level_two_automatic_bee_contact_consumes_shield_status_at_player_visit() {
    let mut session = level_two_campaign_session();
    session
        .set_selected_objective_stage_state(2)
        .expect("source objective completion sentinel");
    let baseline_hash = session.shared_spells().reset_hash();
    fire_level_two_model32_group(&mut session, 21);
    let acquire_shield = |session: &mut Mc2Simulation| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        let source = authored_status_reward_prerequisite(session, 6);
        assert_eq!(source.authored_index, 155);
        session
            .set_entity_position(session.state.entity_index, source.position)
            .expect("ordinary local-player position carrier remains valid");
        let outcome = (0..4)
            .find_map(|_| {
                session.step_outer_turn(PlayerCommand::default(), 0);
                session
                    .dispatch_events()
                    .iter()
                    .find_map(|event| match event {
                        Mc2DispatchEvent::SpellAcquisition {
                            family: 6,
                            result: Some(outcome),
                            ..
                        } => Some(*outcome),
                        _ => None,
                    })
            })
            .expect("ordinary authored family-6 acquisition");
        let holder = session.source_arena().handle(outcome.source_slot).unwrap();
        let mut safe = source.position;
        safe.x = safe.x.wrapping_add(0x6000);
        safe.z = session
            .canonical_terrain()
            .ground_height(safe)
            .wrapping_add(1024);
        session
            .set_entity_position(session.state.entity_index, safe)
            .expect("keep the player away from Bee contact during source protection");
        // The imported player starts with 100 genuine source-protection
        // visits. The player callback clears incoming hits until this reaches
        // zero, so wait normally before casting the finite-duration Shield.
        for _ in 0..104 {
            if session.session.state.live.player_protection_ticks == 0 {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert_eq!(session.session.state.live.player_protection_ticks, 0);
        assert_eq!(
            session.source_arena().handle(outcome.source_slot),
            Some(holder)
        );
        assert!(session.player_life > 0);
        let player = session.state.entity_index;
        let mut engagement = Vec::new();
        for _ in 0..256 {
            let bee = session
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
                .copied()
                .expect("authored Bee remains available for ordinary targeting");
            if bee.action == 18 && bee.target_entity_index == Some(player) {
                break;
            }
            engagement.push((bee.action, bee.target_entity_index, bee.source_byte_3e));
            // Stay inside the real awareness cone but outside contact range.
            // Bee target/action remain exclusively owned by its source AI.
            let mut approach = bee.position;
            crate::move_entity(&mut approach, bee.yaw, 0, 2048);
            session
                .set_entity_position(player, approach)
                .expect("move the real player into the Bee awareness cone");
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        let bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
            .expect("authored Bee remains live after engagement");
        assert!(
            bee.action == 18 && bee.target_entity_index == Some(player),
            "source Bee must naturally select the player before Shield cast: {engagement:?}, Bee={bee:?}"
        );
        outcome
    };

    let outcome = acquire_shield(&mut session);
    let acquired_for_tiers = session.clone();
    assert!(session.fixture_shared_spells_mut().activate_shield(256, false));
    session.step_outer_turn(PlayerCommand::default(), 0);
    let active = session
        .shared_spells()
        .shield_state()
        .expect("active family-6 Shield state");
    assert_ne!(
        active.parent_status_flags & crate::spell_activation::SHIELD_MANA_STATUS_BIT,
        0
    );
    let bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .copied()
        .expect("production row-229 Bee source");
    assert_eq!(bee.subspell_index, 200);
    assert_ne!(session.state.entity_index, bee.source_entity_index);
    let bee_precedes_player = bee.source_entity_index < session.state.entity_index;
    assert!(
        bee.source_entity_index < outcome.source_slot,
        "source order: player={}, Bee={}, holder={}",
        session.state.entity_index,
        bee.source_entity_index,
        outcome.source_slot
    );
    assert_ne!(session.state.entity_index, outcome.source_slot);
    let player_precedes_holder = session.state.entity_index < outcome.source_slot;
    let mut damage = None;
    let mut contact_observations = Vec::new();
    let mut recoil_observation = None;
    for turn in 0..128 {
        let live_bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
            .copied()
            .expect("production row-229 Bee remains live");
        let mut target = live_bee.position;
        crate::move_entity(&mut target, live_bee.yaw, 0, live_bee.actual_speed);
        session
            .set_entity_position(session.state.entity_index, target)
            .expect("ordinary local-player position carrier remains valid");
        session.step_outer_turn(PlayerCommand::default(), 0);
        let current_bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
            .copied();
        if live_bee.actual_speed >= 0 && current_bee.is_some_and(|row| row.actual_speed < 0) {
            let player = &session.entities()[usize::from(session.state.entity_index)];
            recoil_observation = Some((
                turn,
                live_bee,
                current_bee,
                player.life,
                player.control_flags,
                player.record[98..104].to_vec(),
                session.player_life,
                session.player_pending_damage,
                session.player_pending_attacker,
                session.shared_spells().shield_state(),
                session.shared_spells().pickup_events().to_vec(),
                session
                    .dispatch_events()
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            Mc2DispatchEvent::Economy {
                                event: EconomyEvent::DamageApplied { .. },
                                ..
                            } | Mc2DispatchEvent::Error { .. }
                        )
                    })
                    .cloned()
                    .collect::<Vec<_>>(),
            ));
        }
        if turn < 4 || turn % 16 == 0 {
            contact_observations.push((
                turn,
                current_bee,
                session.state.position,
                session.player_life,
                session.player_pending_damage,
                session.player_pending_attacker,
                session.shared_spells().shield_state(),
            ));
        }
        damage = session
            .shared_spells()
            .pickup_events()
            .iter()
            .find_map(|event| match event {
                SpellEvent::ShieldDamageApplied {
                    target_entity_index,
                    attacker_entity_index,
                    damage,
                } if *target_entity_index == session.state.entity_index
                    && *attacker_entity_index == bee.entity_id =>
                {
                    Some(*damage)
                }
                _ => None,
            });
        if damage.is_some() {
            break;
        }
    }
    let damage = damage.unwrap_or_else(|| {
        panic!(
            "ordinary Bee collision reaches the player Shield consumer: initial={bee:?}, observations={contact_observations:?}, recoil={recoil_observation:?}, final events={:?}, shared={:?}",
            session.dispatch_events(),
            session.shared_spells().pickup_events()
        )
    });
    assert_eq!(damage.raw_damage, 200);
    assert_eq!(damage.applied_damage, 50);
    assert_eq!(damage.mana_drained, 50);
    assert_eq!(
        session.player_life,
        active.parent_life - damage.applied_damage
    );
    let assert_player_mailbox =
        |session: &Mc2Simulation, expected_damage: i32, expected_owner: u16| {
            let player_record =
                session.arena.entities[usize::from(session.state.entity_index)].record_bytes();
            assert_eq!(
                i32::from_le_bytes(
                    player_record[98..102]
                        .try_into()
                        .expect("player payload bytes")
                ),
                expected_damage
            );
            assert_eq!(
                u16::from_le_bytes(
                    player_record[102..104]
                        .try_into()
                        .expect("player owner bytes")
                ),
                expected_owner
            );
            let shared_player_record = session.shared_spells().player_entity.record_bytes();
            assert_eq!(
                i32::from_le_bytes(
                    shared_player_record[98..102]
                        .try_into()
                        .expect("shared player payload bytes")
                ),
                expected_damage
            );
            assert_eq!(
                u16::from_le_bytes(
                    shared_player_record[102..104]
                        .try_into()
                        .expect("shared player owner bytes")
                ),
                expected_owner
            );
            let projected_player = session
                .shared_spells()
                .player_entities
                .iter()
                .find(|entity| entity.index == session.state.entity_index)
                .expect("shared player entity projection");
            assert_eq!(
                i32::from_le_bytes(
                    projected_player.record_bytes()[98..102]
                        .try_into()
                        .expect("projected player payload bytes")
                ),
                expected_damage
            );
            assert_eq!(
                u16::from_le_bytes(
                    projected_player.record_bytes()[102..104]
                        .try_into()
                        .expect("projected player owner bytes")
                ),
                expected_owner
            );
            assert_eq!(session.player_pending_damage, expected_damage);
            assert_eq!(session.player_pending_attacker, expected_owner);
        };
    assert_player_mailbox(&session, damage.applied_damage, 0);
    session.queue_player_contact_damage(7, bee.entity_id);
    assert_player_mailbox(&session, damage.applied_damage + 7, bee.entity_id);
    assert_ne!(session.shared_spells().reset_hash(), baseline_hash);

    session.reset();
    assert_eq!(session.shared_spells().reset_hash(), baseline_hash);
    session
        .set_selected_objective_stage_state(2)
        .expect("source objective completion sentinel after replay");
    fire_level_two_model32_group(&mut session, 21);
    let outcome = acquire_shield(&mut session);
    let live_bee = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
        .copied()
        .expect("production row-229 Bee remains live before expiry");
    let shield_ticks = session
        .shared_spells()
        .shield_state()
        .expect("active family-6 Shield state before expiry alignment")
        .activation_value;
    let cadence = u16::try_from(live_bee.action_window).expect("Bee cadence fits");
    let turns_to_last_live = u8::try_from(shield_ticks - 1).expect("Shield duration fits");
    let warmup = (0..=u8::MAX)
        .find(|advance| {
            let phase = live_bee
                .source_byte_3e
                .wrapping_add(*advance)
                .wrapping_add(turns_to_last_live);
            u16::from(phase) % cadence == 0
        })
        .expect("wrapping source phase reaches Bee contact cadence");
    let set_player_outside_contact = |session: &mut Mc2Simulation| {
        let live_bee = session
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|candidate| {
                candidate.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX)
            })
            .copied()
            .expect("production row-229 Bee remains live");
        let mut position = live_bee.position;
        crate::move_entity(&mut position, live_bee.yaw, 0, 1_500);
        session
            .set_entity_position(session.state.entity_index, position)
            .expect("ordinary local-player position carrier remains valid");
    };
    for _ in 0..warmup {
        set_player_outside_contact(&mut session);
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert!(session.fixture_shared_spells_mut().activate_shield(256, false));
    while session
        .shared_spells()
        .shield_state()
        .is_some_and(|shield| shield.active_value > 2)
    {
        set_player_outside_contact(&mut session);
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let before_acquisition = session
        .shared_spells()
        .shield_state()
        .expect("Shield remains live before expiry contact");
    assert_eq!(before_acquisition.active_value, 2);
    assert_eq!(outcome.source_slot, before_acquisition.holder_entity_index);
    let bee_before_acquisition = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
        .copied()
        .expect("production row-229 Bee remains before expiry contact");
    assert_eq!(
        u16::from(bee_before_acquisition.source_byte_3e.wrapping_add(1)) % cadence,
        0
    );
    set_player_outside_contact(&mut session);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let last_live = session
        .shared_spells()
        .shield_state()
        .expect("Shield remains live on the expiry contact turn");
    assert_eq!(last_live.active_value, 1);
    let bee_before_contact = session
        .world_objects()
        .bee_creatures()
        .iter()
        .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
        .copied()
        .expect("production row-229 Bee remains before expiry contact");
    assert_eq!(bee_before_contact.action, 18);
    assert_eq!(u16::from(bee_before_contact.source_byte_3e) % cadence, 0);
    let life_before = session.player_life;
    session
        .set_entity_position(session.state.entity_index, bee_before_contact.position)
        .expect("ordinary local-player position carrier remains valid");
    session.step_outer_turn(PlayerCommand::default(), 0);
    let receipts = session.cf10_production_schedule_receipts();
    let callback = |wanted| {
        receipts
            .iter()
            .position(|receipt| {
                matches!(receipt,
                crate::campaign::schedule::ScheduleReceipt::CallbackCompleted {
                    pass: crate::campaign::schedule::SourcePass::UpdateEntities,
                    slot,
                    ..
                } if *slot == wanted)
            })
            .expect("expiry pass visits each live source callback")
    };
    let (bee_visit, player_visit, holder_visit) = (
        callback(bee.source_entity_index),
        callback(session.state.entity_index),
        callback(outcome.source_slot),
    );
    assert!(bee_visit < holder_visit);
    assert_eq!(bee_visit < player_visit, bee_precedes_player);
    assert_eq!(player_visit < holder_visit, player_precedes_holder);
    let expired = session
        .shared_spells()
        .shield_state()
        .expect("Shield state remains projected through cleanup");
    assert_eq!(expired.active_value, 0);
    assert_eq!(
        expired.parent_status_flags
            & (crate::spell_activation::SHIELD_MANA_STATUS_BIT
                | crate::spell_activation::SHIELD_INVULNERABLE_STATUS_BIT),
        0
    );
    if bee_precedes_player && player_precedes_holder {
        // Bee, player, then holder visit in numeric order: the contact is
        // consumed while the last Shield tick still exists, before expiry.
        let protected = session
            .shared_spells()
            .pickup_events()
            .iter()
            .find_map(|event| match event {
                SpellEvent::ShieldDamageApplied {
                    attacker_entity_index,
                    damage,
                    ..
                } if *attacker_entity_index == bee.entity_id => Some(*damage),
                _ => None,
            })
            .expect("earlier Bee contact is consumed before Shield expires");
        assert_eq!(
            (
                protected.raw_damage,
                protected.applied_damage,
                protected.mana_drained
            ),
            (200, 50, 50)
        );
        assert_eq!(session.player_life, life_before - 50);
        let after_expiry_life = session.player_life;
        let mut unprotected = false;
        for _ in 0..128 {
            let live_bee = session
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
                .copied()
                .expect("authored Bee remains live after expiry");
            let mut target = live_bee.position;
            crate::move_entity(&mut target, live_bee.yaw, 0, live_bee.actual_speed);
            session
                .set_entity_position(session.state.entity_index, target)
                .unwrap();
            session.step_outer_turn(PlayerCommand::default(), 0);
            if session.dispatch_events().iter().any(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::Economy {
                        event: EconomyEvent::DamageApplied {
                            attacker_entity_index,
                            damage: 200,
                            ..
                        },
                        ..
                    } if *attacker_entity_index == bee.entity_id
                )
            }) {
                unprotected = true;
                break;
            }
        }
        assert!(unprotected, "real Bee contact must damage after expiry");
        assert_eq!(session.player_life, after_expiry_life - 200);
        assert!(
            session
                .shared_spells()
                .pickup_events()
                .iter()
                .all(|event| !matches!(event, SpellEvent::ShieldDamageApplied { .. }))
        );
    } else if bee_precedes_player {
        // Bee, holder, then player: this hit is queued before expiry but
        // consumed after expiry in the same UpdateEntities pass.
        assert_eq!(session.player_life, life_before - 200);
        assert!(
            session
                .shared_spells()
                .pickup_events()
                .iter()
                .all(|event| !matches!(event, SpellEvent::ShieldDamageApplied { .. }))
        );
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::Economy {
                event: EconomyEvent::DamageApplied {
                    attacker_entity_index,
                    damage: 200,
                    ..
                },
                ..
            } if *attacker_entity_index == bee.entity_id
        )));
    } else {
        // Player, Bee, then holder: the contact enters the mailbox before
        // expiry and is consumed unprotected at the following player visit.
        assert_eq!(session.player_pending_damage, 200);
        assert!(
            session
                .shared_spells()
                .pickup_events()
                .iter()
                .all(|event| !matches!(event, SpellEvent::ShieldDamageApplied { .. }))
        );
        set_player_outside_contact(&mut session);
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.player_life, life_before - 200);
        assert!(
            session
                .shared_spells()
                .pickup_events()
                .iter()
                .all(|event| !matches!(event, SpellEvent::ShieldDamageApplied { .. }))
        );
        assert!(session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::Economy {
                event: EconomyEvent::DamageApplied {
                    attacker_entity_index,
                    damage: 200,
                    ..
                },
                ..
            } if *attacker_entity_index == bee.entity_id
        )));
    }
    session.reset();
    assert_eq!(session.shared_spells().reset_hash(), baseline_hash);

    // Exercise both remaining physical profiles against the same authored Bee.
    // Castle and mana are explicit source-valid entry prerequisites here;
    // acquisition, menu selection, cast, contact and damage remain real.
    for tier in [1_i8, 2] {
        let mut tier_session = acquired_for_tiers.clone();
        let player = tier_session.state.entity_index;
        let holder_handle = tier_session
            .source_arena()
            .handle(outcome.source_slot)
            .unwrap();
        let ui_index = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 6)
            .expect("Shield has a source menu entry") as i8;
        tier_session.step_outer_turn(
            PlayerCommand {
                opcode: 31,
                argument_1: ui_index,
                argument_2: tier,
                ..PlayerCommand::default()
            },
            0,
        );
        let holder = tier_session
            .shared_spells()
            .pickup(outcome.source_slot)
            .unwrap();
        assert_eq!(holder.level_gate, tier);
        let (cost, requirement) = (holder.max_mana, holder.mana_regen);
        let site = spell_test_castle_upgrade_site(&tier_session, Position::default(), 6);
        let castle = tier_session
            .fixture_world_objects_mut()
            .build_castle_at(
                site,
                site,
                player,
                false,
                true,
            )
            .expect("source Castle for controlled tier resource prerequisites");
        {
            let mut economy = tier_session.fixture_world_objects_mut();
            let root = economy.castle_at_mut(castle).unwrap();
            // Controlled source-valid capacity, as in the acquired Alliance
            // tier check; this does not claim an earned Castle upgrade.
            root.level = 6;
            root.action = 5;
            root.build_state = 0;
            assert!(economy.step_castle_action(castle));
            assert_eq!(economy.castle_at(castle).unwrap().level, 7);
            assert!(economy.castle_at(castle).unwrap().mana_capacity >= requirement.max(cost));
        }
        assert!(
            tier_session
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, requirement.max(cost))
        );
        tier_session
            .fixture_shared_spells_mut()
            .set_local_player_mana_for_test(cost);
        tier_session.arena.entities[usize::from(player)].set_mana(cost);
        if let Some(fire) = tier_session.context.spell_fire.as_mut() {
            fire.caster.mana = cost;
        }
        tier_session.step_outer_turn(
            PlayerCommand {
                opcode: 6,
                argument_1: 6,
                flags: 0x40,
                ..PlayerCommand::default()
            },
            0,
        );
        let armed = tier_session.shared_spells().shield_state().unwrap();
        assert_eq!(armed.tier, tier as u8);
        assert!(
            armed.active_value > 0,
            "public cast must activate Shield tier {tier}"
        );
        if outcome.source_slot < player {
            assert_eq!(
                armed.active_value, armed.activation_value,
                "lower-slot holder first pulses on the following pass"
            );
            tier_session.step_outer_turn(PlayerCommand::default(), 0);
        }
        let active = tier_session.shared_spells().shield_state().unwrap();
        assert_eq!(active.tier, tier as u8);
        assert_eq!(active.active_value, armed.activation_value - 1);
        let expected_flag = if tier == 2 {
            crate::spell_activation::SHIELD_INVULNERABLE_STATUS_BIT
        } else {
            crate::spell_activation::SHIELD_MANA_STATUS_BIT
        };
        assert_ne!(
            active.parent_status_flags & expected_flag,
            0,
            "tier {tier} source pulse must publish its protection: {active:?}"
        );
        let bee_handle = tier_session.source_arena().handle(bee.source_entity_index).unwrap();
        let mut observed = None;
        let mut player_damage = Vec::new();
        for _ in 0..128 {
            let live_bee = tier_session
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|candidate| candidate.source_entity_index == bee.source_entity_index)
                .copied()
                .expect("authored Bee retains its live source slot");
            let mut target = live_bee.position;
            // During selection and casting the Bee can leave its attack.
            // Re-enter its awareness cone before attempting contact again.
            let distance = if live_bee.action == 18 && live_bee.target_entity_index == Some(player) {
                live_bee.actual_speed
            } else {
                2048
            };
            crate::move_entity(&mut target, live_bee.yaw, 0, distance);
            tier_session
                .set_entity_position(player, target)
                .unwrap();
            tier_session.step_outer_turn(PlayerCommand::default(), 0);
            for event in tier_session.shared_spells().pickup_events() {
                if let SpellEvent::ShieldDamageApplied {
                    target_entity_index, attacker_entity_index, damage,
                } = event
                    && *target_entity_index == player
                {
                    player_damage.push((*attacker_entity_index, *damage));
                }
            }
            observed = tier_session
                .shared_spells()
                .pickup_events()
                .iter()
                .find_map(|event| match event {
                    SpellEvent::ShieldDamageApplied {
                        target_entity_index,
                        attacker_entity_index,
                        damage,
                    } if *target_entity_index == player
                        && *attacker_entity_index == bee.entity_id =>
                    {
                        Some(*damage)
                    }
                    _ => None,
                });
            if observed.is_some() {
                break;
            }
        }
        assert_eq!(tier_session.source_arena().handle(bee.source_entity_index), Some(bee_handle));
        let damage = observed.unwrap_or_else(|| {
            let current = tier_session.world_objects().bee_creatures().iter()
                .find(|candidate| candidate.source_entity_index == bee.source_entity_index).unwrap();
            panic!("tier {tier} must consume damage from Bee {}: action={}, target={:?}, life={}, player={:?}, bee={:?}, shield={:?}, received={player_damage:?}",
                bee.source_entity_index, current.action, current.target_entity_index, tier_session.player_life,
                tier_session.entities()[usize::from(player)].position, current.position,
                tier_session.shared_spells().shield_state());
        });
        assert_eq!(damage.raw_damage, 200);
        assert_eq!(damage.applied_damage, if tier == 2 { 0 } else { 50 });
        assert_eq!(damage.mana_drained, if tier == 2 { 0 } else { 50 });
        assert_eq!(
            tier_session.source_arena().handle(outcome.source_slot),
            Some(holder_handle)
        );
    }
}

#[test]
fn level_two_remote_shield_owner_does_not_overwrite_local_mana_projection() {
    let mut session = level_two_campaign_session();
    let source = authored_status_reward_prerequisite(&mut session, 6);
    assert_eq!(source.authored_index, 155);
    let source_position = source.position;
    let local_mana = session.shared_spells().player_mana();
    let local_shield = session.shared_spells().shield_state();
    let remote_mana = local_mana.wrapping_add(7_777);
    {
        let mut shared = session.fixture_shared_spells_mut();
        let remote = &mut shared.player_entities[1];
        remote.active = true;
        remote.model = 0;
        remote.mana = remote_mana;
        remote.record[2] = 1;
        remote.record[68] = 0;
        remote.position = source_position;
        remote.record[80..82].copy_from_slice(&source_position.x.to_le_bytes());
        remote.record[82..84].copy_from_slice(&source_position.y.to_le_bytes());
        remote.record[84..86].copy_from_slice(&source_position.z.to_le_bytes());
    }
    let far_position = Position {
        x: source_position.x.wrapping_add(0x2000),
        y: source_position.y,
        z: source_position.z,
    };
    session
        .fixture_shared_spells_mut()
        .dynamic_pickups
        .iter_mut()
        .find(|entity| entity.index == source.source_entity_index)
        .expect("authored family-6 source row")
        .phase = 0;
    session
        .fixture_shared_spells_mut()
        .dynamic_pickups
        .iter_mut()
        .find(|entity| entity.index == source.source_entity_index)
        .expect("authored family-6 source row")
        .record[66] = 0;
    let mut acquired = None;
    for _ in 0..4 {
        acquired = session
            .fixture_shared_spells_mut()
            .step_spell_acquisition(6, 111, far_position)
            .expect("remote family-6 source pass");
        if acquired.is_some() {
            break;
        }
    }
    let outcome = acquired.expect("remote model-0 player acquires Shield");
    assert_eq!(outcome.parent_entity_index, 112);
    let shield = session
        .shared_spells()
        .pickup(outcome.source_slot)
        .expect("remote acquisition retains its actual Shield holder");
    assert_eq!(shield.source_spell_parent_entity_index(), 112);
    assert_eq!(session.shared_spells().player_entities[1].mana, remote_mana);
    assert_eq!(session.shared_spells().shield_state(), local_shield);
    assert_eq!(session.shared_spells().player_mana(), local_mana);
}

#[test]
fn level_two_shield_expiry_replays_queued_setspell_word() {
    let mut session = level_two_campaign_session();
    let source = authored_status_reward_prerequisite(&mut session, 6);
    assert_eq!(source.authored_index, 155);
    session
        .set_entity_position(session.state.entity_index, source.position)
        .expect("move the authoritative player to the real Shield reward");
    let acquired = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 6,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("authored family-6 acquisition");
    let holder_handle = session
        .source_arena()
        .handle(outcome.source_slot)
        .unwrap();
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 6,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let active = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert!(
        active.active_value > 0,
        "public input activates the acquired Shield"
    );
    let duration = usize::from(active.activation_value);
    let ui_index = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 6)
        .expect("Shield has a source menu entry") as i8;
    session.step_outer_turn(
        PlayerCommand {
            opcode: 31,
            argument_1: ui_index,
            argument_2: 1,
            ..PlayerCommand::default()
        },
        0,
    );
    let queued = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert!(
        queued.active_value > 0,
        "tier change is queued while Shield is active"
    );
    assert_eq!(queued.record_bytes()[48..50], 2_u16.to_le_bytes());
    for _ in 0..=duration {
        if session
            .shared_spells()
            .pickup(outcome.source_slot)
            .unwrap()
            .active_value
            == 0
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(
        session.source_arena().handle(outcome.source_slot),
        Some(holder_handle)
    );
    let holder = session
        .shared_spells()
        .dynamic_pickups()
        .iter()
        .find(|entity| entity.index == outcome.source_slot)
        .expect("active Shield holder remains projected");
    assert_eq!(holder.record_bytes()[48..50], [0, 0]);
    assert_eq!(holder.activation_value, 201);
    assert_eq!(holder.record_bytes()[52..54], 201_u16.to_le_bytes());
    assert_eq!(
        session
            .shared_spells()
            .shield_state()
            .expect("Shield state retained after expiry")
            .active_value,
        0
    );
}

#[test]
fn level_two_ordinary_invisible_acquisition_reconciles_command_latch_and_reset() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.campaign_state_hash();
    let selected_invisible = PlayerCommand {
        opcode: 6,
        argument_1: 11,
        flags: 0x40,
        ..PlayerCommand::default()
    };

    // No acquired local holder remains the source sentinel: the ordinary
    // selected-spell command must not manufacture family-11 state.
    session.step_outer_turn(selected_invisible, 0);
    assert!(session.shared_spells().invisible_state().is_none());
    let no_holder_fire = session
        .context
        .spell_fire
        .as_ref()
        .expect("Level 2 command context");
    assert_eq!(no_holder_fire.enabled_holder_indices[11], 0);
    assert!(!no_holder_fire.accepted_models.contains(&11));
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);

    // The real reward constructor supplies a world jar. Normal local
    // overlap still executes SetSpell and installs its held lifecycle.
    let source = authored_status_reward_prerequisite(&mut session, 11);
    session.state.position = source.position;
    let outcome = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 11,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = outcome.expect("ordinary local family-11 acquisition");
    assert_eq!(outcome.source_slot, source.source_entity_index);
    assert_eq!(outcome.parent_entity_index, session.state.entity_index);
    let acquired_fire = session
        .context
        .spell_fire
        .as_ref()
        .expect("Level 2 command context remains available");
    assert_eq!(
        acquired_fire.enabled_holder_indices[11], 0,
        "the later-slot acquisition cannot rewrite the already-visited player callback's command projection"
    );
    assert!(
        acquired_fire
            .holders
            .iter()
            .all(|holder| holder.entity_index != outcome.source_slot),
        "the next player visit refreshes the newly acquired holder before selected fire"
    );

    // The actual campaign supplies this mana through Castle/economy. The
    // narrow command-bridge regression seeds only the existing owner
    // carriers so it can isolate SetSpell -> sub_5F660 -> family-11
    // state reconciliation without a second economy journey.
    let local_entity_index = session.state.entity_index;
    let casting_mana = session.shared_spells().pickup(outcome.source_slot).unwrap()
        .max_mana.saturating_add(5_000);
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.set_local_player_mana_for_test(casting_mana);
        shared.player_entity.mana_regen = 0;
        shared.player_entity.record[140..144].fill(0);
        shared.player_entities[0] = shared.player_entity.clone();
    }
    session
        .arena
        .entities
        .get_mut(usize::from(local_entity_index))
        .expect("local source entity")
        .set_mana(casting_mana);
    if let Some(fire) = session.context.spell_fire.as_mut() {
        fire.caster.mana = casting_mana;
    }
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            local_entity_index,
            false,
            true,
        )
        .expect("existing Level 2 Castle authority");
    let gate = session.shared_spells().pickup(outcome.source_slot).unwrap().mana_regen;
    assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle_slot, gate));

    session.step_outer_turn(selected_invisible, 0);
    let armed_fire = session
        .context
        .spell_fire
        .as_ref()
        .expect("selected-spell context remains live");
    assert!(armed_fire.accepted_models.contains(&11));
    let armed_holder = armed_fire
        .holders
        .iter()
        .find(|holder| holder.entity_index == outcome.source_slot)
        .expect("selected command retains the family-11 registry holder");
    assert_eq!(
        armed_holder.active_value,
        i16::try_from(armed_holder.activation_value).expect("source timer fits i16") - 1,
        "the source holder's later same-pass pulse follows the player activation"
    );
    let armed = session
        .shared_spells()
        .invisible_state()
        .expect("ordinary command retains acquired Invisible authority");
    assert_eq!(armed.active_value, armed.activation_value - 1);
    assert_eq!(
        armed.parent_mana,
        session.shared_spells().player_entity.mana,
        "the typed holder observes the authoritative post-upkeep player mana"
    );
    assert!(armed.parent_mana >= 5_000);
    assert_eq!(
        session
            .shared_spells()
            .acquisitions
            .iter()
            .find(|state| state.family == 11)
            .expect("family-11 acquisition state")
            .source_slot,
        outcome.source_slot
    );
    assert_eq!(
        session
            .shared_spells()
            .dynamic_pickups()
            .iter()
            .find(|holder| holder.index == outcome.source_slot)
            .expect("active family-11 holder")
            .action,
        INVISIBLE_ACTIVE_ACTION
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.cf10_production_schedule_receipts().iter().any(|receipt| matches!(receipt,
        crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, selector, .. }
            if *slot == outcome.source_slot
                && selector.registry_key().selector == crate::campaign::spec::BehaviorSelector::ClassAction {
                    class: 15, action: INVISIBLE_ACTIVE_ACTION,
                })), "the acquired holder's action-33 source callback must visit the same slot");
    let second_pulse = session
        .shared_spells()
        .invisible_state()
        .expect("family-11 remains authoritative on its following source pass");
    assert_eq!(second_pulse.active_value, armed.active_value - 1);
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .visibility_mode,
        1
    );
    assert_eq!(session.shared_spells().local_player().visibility_mode, 0);
    assert_ne!(second_pulse.spell_status_flags & INVISIBLE_STATUS_BIT, 0);
    assert!(
        session
            .world_objects()
            .castle()
            .is_some_and(|castle| castle.source_entity_index == castle_slot)
    );
    assert_ne!(session.campaign_state_hash(), baseline_hash);
    let mut reset_state = session.session.baseline.as_ref().clone();
    reset_state.shared_spells.global_special_state = session.shared_spells().global_special_state();
    session.reset();
    assert_eq!(session.session.state.live, reset_state);
}

#[test]
fn level_two_invisible_active_holder_ticks_through_outer_turn_and_reset() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.shared_spells().reset_hash();
    let source = authored_status_reward_prerequisite(&mut session, 11);
    session
        .set_entity_position(session.state.entity_index, source.position)
        .expect("fixture player position updates the authoritative row and map link");
    let acquired = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 11,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("authored family-11 acquisition");
    assert_eq!(outcome.source_slot, source.source_entity_index);
    let cold = session
        .shared_spells()
        .invisible_state()
        .expect("family-11 acquisition seeds Invisible state");
    assert_eq!(cold.holder_entity_index, outcome.source_slot);
    assert_eq!(cold.action, INVISIBLE_ACTIVE_ACTION);
    assert_eq!(cold.active_value, 0);

    // Give the source predicate a live castle with sufficient mana. This
    // exercises the production economy-fed branch rather than the
    // fail-closed `None` castle case.
    let parent_entity_index = cold.parent_entity_index;
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            parent_entity_index,
            false,
            true,
        )
        .expect("Level 2 test castle allocation");
    let holder = session.shared_spells().pickup(outcome.source_slot).unwrap();
    let gate = holder.mana_regen;
    let casting_mana = holder.max_mana;
    assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle_slot, gate));

    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.set_local_player_mana_for_test(casting_mana);
        // The holder's A4 resolves to unk_F42B0x, not the player A4.
        shared.global_special_state.protection_ticks = 0x1234;
    }
    // The player callback refreshes the typed holder's parent from this
    // numeric source row. Seed the same declared unit-fixture mana there.
    session.arena.entities[usize::from(parent_entity_index)].set_mana(casting_mana);
    let compact_spell_state = session.shared_spells().local_player.record[320..450].to_vec();
    activate_status_source_for_test(&mut session, outcome.source_slot);
    let active_holder = session
        .shared_spells()
        .pickup(outcome.source_slot)
        .expect("activated physical Invisible holder");
    let armed_ticks = i16::try_from(active_holder.activation_value).unwrap();
    assert_eq!(active_holder.active_value, armed_ticks);
    assert_ne!(session.shared_spells().reset_hash(), baseline_hash);

    // Reward suppression changes XP only; the same real holder still pulses.
    let mut suppressed = session.clone();
    suppressed.fixture_shared_spells_mut().set_mission_rewards(
        crate::campaign::rewards::MissionRewards::Suppressed,
    );
    let suppressed_experience = suppressed.shared_spells().players[0].runtime_spell_experience;
    suppressed.step_outer_turn(PlayerCommand::default(), 0);
    let suppressed_status = suppressed.shared_spells().invisible_state().unwrap();
    assert_eq!(suppressed_status.active_value, armed_ticks - 1);
    assert_eq!(suppressed_status.experience_awarded, cold.experience_awarded);
    assert_eq!(
        suppressed.shared_spells().players[0].runtime_spell_experience,
        suppressed_experience,
        "suppressed mission rewards preserve actual owner XP"
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let stepped = session
        .shared_spells()
        .invisible_state()
        .expect("Invisible state after outer source turn");
    assert_eq!(stepped.active_value, armed_ticks - 1);
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .visibility_mode,
        1
    );
    assert_eq!(session.shared_spells().local_player.visibility_mode, 0);
    assert_eq!(stepped.experience_awarded, 1);
    assert_ne!(stepped.spell_status_flags & INVISIBLE_STATUS_BIT, 0);
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .protection_ticks,
        0
    );
    assert_eq!(
        &session.shared_spells().players[0].record_bytes()[320..450],
        compact_spell_state
    );
    assert_eq!(
        &session.shared_spells().local_player.record_bytes()[320..450],
        compact_spell_state
    );
    assert_eq!(
        &session.players[0].record_bytes()[320..450],
        compact_spell_state
    );
    assert_eq!(stepped.countdown, cold.countdown - 1);
    assert!(
        session
            .world_objects()
            .castle()
            .is_some_and(|castle| castle.source_entity_index == castle_slot)
    );

    // The first-pulse global write is one-shot. Player upkeep decrements
    // the player's separate protection counter, never this nonplayer A4.
    session
        .fixture_shared_spells_mut()
        .global_special_state
        .protection_ticks = 0x5678;
    let player_protection = session.session.state.live.player_protection_ticks;
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .protection_ticks,
        0x5678
    );
    assert_eq!(
        session.session.state.live.player_protection_ticks,
        player_protection - 1
    );

    let mut reset_spells = session.session.baseline.shared_spells.clone();
    reset_spells.global_special_state = session.shared_spells().global_special_state();
    session.reset();
    assert!(session.shared_spells().invisible_state().is_none());
    assert_eq!(session.shared_spells(), &reset_spells);
}

#[test]
fn level_two_remote_invisible_owner_does_not_overwrite_local_projection() {
    let mut session = level_two_campaign_session();
    let source = authored_status_reward_prerequisite(&mut session, 11);
    let source_position = source.position;
    let local_mana = session.shared_spells().player_mana();
    let local_invisible = session.shared_spells().invisible_state();
    let local_visibility = session.shared_spells().local_player.visibility_mode;
    let remote_mana = local_mana.wrapping_add(7_777);
    {
        let mut shared = session.fixture_shared_spells_mut();
        let remote = &mut shared.player_entities[1];
        remote.active = true;
        remote.model = 0;
        remote.mana = remote_mana;
        remote.record[2] = 1;
        remote.record[68] = 0;
        remote.position = source_position;
        remote.record[80..82].copy_from_slice(&source_position.x.to_le_bytes());
        remote.record[82..84].copy_from_slice(&source_position.y.to_le_bytes());
        remote.record[84..86].copy_from_slice(&source_position.z.to_le_bytes());
        let source = shared
            .dynamic_pickups
            .iter_mut()
            .find(|entity| entity.index == source.source_entity_index)
            .expect("authored family-11 source row");
        source.phase = 0;
        source.record[66] = 0;
    }
    let far_position = Position {
        x: source_position.x.wrapping_add(0x2000),
        y: source_position.y,
        z: source_position.z,
    };
    let outcome = (0..4).find_map(|_| {
        session
            .fixture_shared_spells_mut()
            .step_spell_acquisition(11, 111, far_position)
            .expect("remote family-11 source pass")
    });
    let outcome = outcome.expect("remote model-0 player acquires Invisible");
    assert_eq!(outcome.parent_entity_index, 112);
    let invisible = session
        .shared_spells()
        .pickup(outcome.source_slot)
        .expect("remote acquisition retains its actual Invisible holder");
    assert_eq!(invisible.source_spell_parent_entity_index(), 112);
    assert_eq!(session.shared_spells().player_entities[1].mana, remote_mana);
    assert_eq!(session.shared_spells().invisible_state(), local_invisible);
    assert_eq!(session.shared_spells().player_mana(), local_mana);
    assert_eq!(
        session.shared_spells().local_player.visibility_mode,
        local_visibility
    );

    // A normal local selected-spell request must not borrow the remote
    // owner's dynamically acquired family-11 holder.  Give the local
    // command caster enough mana so this would be an accepted cast if the
    // local registry leaked that remote identity into `sub_5F660`.
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_entity.set_mana(5_000);
        shared.player_entity.mana_regen = 0;
        shared.player_entity.record[140..144].fill(0);
        shared.player_entities[0] = shared.player_entity.clone();
        shared.caster.mana = 5_000;
        shared.player_mana = 5_000;
    }
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 11,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let local_fire = session
        .context
        .spell_fire
        .as_ref()
        .expect("Level 2 local command context");
    assert_eq!(local_fire.enabled_holder_indices[11], 0);
    assert!(!local_fire.accepted_models.contains(&11));
    let remote_invisible = session
        .shared_spells()
        .pickup(outcome.source_slot)
        .expect("remote physical Invisible remains authoritative");
    assert_eq!(remote_invisible.source_spell_parent_entity_index(), 112);
    assert_eq!(remote_invisible.active_value, 0);
    assert_eq!(session.shared_spells().invisible_state(), local_invisible);
}

#[test]
fn nyphur_visibility_reads_player_a4_separately_from_invisible_holder_a4() {
    let selection = crate::campaign::spec::CampaignSelection::ordinary(18).unwrap();
    let package = crate::campaign::test_fixtures::ordinary_package(18);
    let mut session = crate::campaign::CampaignSession::open(package, selection)
        .expect("real Mission18 rival holders")
        .simulation()
        .clone();
    let rival = session
        .shared_spells()
        .players
        .iter()
        .find(|player| player.is_ai && player.enabled_spell_holders[11] != 0)
        .expect("imported rival with a real Invisible holder")
        .clone();
    let owner = rival.entity_index;
    let invisible_slot = rival.enabled_spell_holders[11];
    let owner_mode = session
        .campaign_player_visibility(selection, rival.slot)
        .unwrap()
        .owner_visibility_mode;
    session
        .fixture_shared_spells_mut()
        .player_entities
        .iter_mut()
        .find(|row| row.index == owner)
        .unwrap()
        .set_mana(10_000);
    activate_status_source_for_test(&mut session, invisible_slot);
    {
        let live = &mut session.session.state.live;
        let castle = live
            .arena
            .objects
            .build_castle_at(Position::default(), Position::default(), owner, false, true)
            .expect("same declared remote Castle prerequisite");
        // The imported rival profile requires more Castle mana than the
        // local tier table. Stage this callback control from the actual holder.
        let required = live.shared_spells.pickup(invisible_slot).unwrap().mana_regen;
        assert!(
            live.arena
                .objects
                .set_castle_mana_prerequisite_for_test(castle, required)
        );
        live.sync_castle_player_relations();
        support_spells::step_source_slot(
            &mut live.shared_spells,
            &mut live.arena,
            &mut live.core,
            invisible_slot,
            None,
        )
        .expect("actual per-owner Invisible callback");
    }
    let hidden = session
        .campaign_player_visibility(selection, rival.slot)
        .expect("remote Invisible visibility projection");
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .visibility_mode,
        1
    );
    assert_eq!(hidden.owner_visibility_mode, owner_mode);

    // Carry a family obtained by the ordinary Level2 pickup into the real
    // Mission18 starting-holder constructor. This is a controlled entry
    // boundary, not an earned portal transition or an earned tier unlock.
    let mut origin = level_two_campaign_session();
    let origin_pickup = acquire_level_two_beyond_sight_from_ordinary_route(&mut origin);
    let family = origin
        .shared_spells()
        .pickup(origin_pickup.source_slot)
        .unwrap()
        .model;
    assert_eq!(family, BEYOND_SIGHT_FAMILY);
    session
        .apply_carried_spell_families(&[family], Some(family))
        .unwrap();
    let morph_slot = rival.enabled_spell_holders[4];
    let morph = session.shared_spells().pickup(morph_slot).unwrap();
    assert_eq!((morph.class, morph.model, morph.action), (15, 4, 12));
    assert_eq!(morph.source_spell_parent_entity_index(), owner);
    // The earlier Invisible pulse has spent its own cost. The next
    // controlled callback must also satisfy this physical Morph profile.
    let morph_cost = morph.max_mana;
    let morph_castle_requirement = morph.mana_regen;
    let owner_castle = session
        .arena
        .objects
        .castle_for_owner(owner)
        .expect("the declared rival Castle remains live")
        .source_entity_index;
    assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(
        owner_castle,
        morph_castle_requirement,
    ));
    session
        .fixture_shared_spells_mut()
        .player_entities
        .iter_mut()
        .find(|row| row.index == owner)
        .unwrap()
        .set_mana(morph_cost);
    session.arena.entities[usize::from(owner)].set_mana(morph_cost);
    activate_status_source_for_test(&mut session, morph_slot);
    assert!(session.arena.entities[usize::from(morph_slot)].active_value > 0);
    for tier in [1, 2] {
        for command in [
            PlayerCommand {
                opcode: 40,
                argument_1: 12,
                argument_2: 7,
                ..PlayerCommand::default()
            },
            PlayerCommand {
                opcode: 41,
                argument_1: tier,
                ..PlayerCommand::default()
            },
            PlayerCommand {
                opcode: 31,
                argument_1: 12,
                argument_2: tier,
                ..PlayerCommand::default()
            },
        ] {
            session.step_outer_turn(command, 0);
        }
        let visibility = session
            .campaign_player_visibility(selection, rival.slot)
            .unwrap();
        assert_eq!(visibility.beyond_sight_tier, Some(tier as u8));
        let holder = &session.arena.entities[usize::from(morph_slot)];
        let parent = &session.arena.entities[usize::from(owner)];
        assert!(
            visibility.family4_gate_active,
            "tier={tier} Morph holder={morph_slot} active={} duration={} cost={} Castle-required={} parent={} mana={} regen={} life={} Castle={:?} owner_handle={:?} holder_handle={:?}",
            holder.active_value,
            holder.activation_value,
            holder.max_mana,
            holder.mana_regen,
            parent.index,
            parent.mana,
            parent.mana_regen,
            parent.life,
            session.arena.objects.castle_for_owner(owner).map(|castle| castle.mana),
            session.source_arena().handle(owner),
            session.source_arena().handle(morph_slot),
        );
        assert_eq!(visibility.visible_to_local_player, tier == 2);
    }

    // The remote callback control above is not an earned pickup. Exercise the
    // local visibility relation through the separate real Level2 producer.
    let mut session = level_two_campaign_session();
    let beyond = acquire_level_two_beyond_sight_from_ordinary_route(&mut session);
    for command in [
        PlayerCommand {
            opcode: 40,
            argument_1: 12,
            argument_2: 7,
            ..PlayerCommand::default()
        },
        PlayerCommand {
            opcode: 41,
            argument_1: 1,
            ..PlayerCommand::default()
        },
        PlayerCommand {
            opcode: 31,
            argument_1: 12,
            argument_2: 1,
            ..PlayerCommand::default()
        },
    ] {
        session.step_outer_turn(command, 0);
    }
    let holder = session.shared_spells().pickup(beyond.source_slot).unwrap();
    let casting_mana = holder.max_mana;
    let castle_mana = holder.mana_regen;
    let parent = session.state.entity_index;
    let castle = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            parent,
            false,
            true,
        )
        .expect("actual local Castle for Beyond Sight");
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_mana_prerequisite_for_test(castle, castle_mana)
    );
    session
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(casting_mana);
    session.arena.entities[usize::from(parent)].set_mana(casting_mana);
    if let Some(fire) = session.context.spell_fire.as_mut() {
        fire.caster.mana = casting_mana;
    }
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 12,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    assert_eq!(
        session.arena.entities[usize::from(beyond.source_slot)].active_value,
        261
    );

    // Slot 113 is a different family's real holder, not a Morph. Even if a
    // stale family-4 index points to it, the live consumer must reject it.
    let mut stale_session = session.clone();
    {
        let live = &mut stale_session.session.state.live;
        live.core.players[1].enabled_spell_holders[4] = 113;
        live.arena.entities[113].active_value = 1;
    }
    let stale = stale_session
        .nyphur_visibility()
        .expect("wrong-family visibility gate");
    assert!(!stale.family4_gate_active);
    assert!(stale.visible_to_local_player);
    let revealed = session
        .nyphur_visibility()
        .expect("Beyond Sight visibility projection");
    assert_eq!(revealed.owner_visibility_mode, 0);
    assert!(revealed.beyond_sight_holder_present);
    assert!(revealed.beyond_sight_active);
    assert_eq!(revealed.beyond_sight_tier, Some(1));
    assert!(revealed.visible_to_local_player);
    session
        .fixture_shared_spells_mut()
        .set_local_player_mana_for_test(0);
    session.arena.entities[usize::from(parent)].set_mana(0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let expired = session.nyphur_visibility().expect("failed-gate visibility");
    assert!(expired.beyond_sight_holder_present);
    assert!(!expired.beyond_sight_active);
    assert_eq!(expired.beyond_sight_tier, Some(1));
    assert!(
        expired.visible_to_local_player,
        "the held tier remains passive after expiry"
    );
    // Controlled reuse boundary: preserve the exact class/family/parent bytes
    // while the real free-stack allocator advances the slot generation. This
    // is a stale-reference negative, not an acquired replacement spell.
    {
        let arena = &mut session.session.state.live.arena;
        let slot = beyond.source_slot;
        let old = arena.handle(slot).expect("live Beyond Sight holder");
        let same_payload = arena.entities[usize::from(slot)].clone();
        arena.entities[usize::from(slot)].reclaim_source_row();
        arena.objects.release_slot(slot, None);
        assert_eq!(arena.objects.allocate_slot(), Some(slot));
        arena.entities[usize::from(slot)] = same_payload;
        let replacement = arena.handle(slot).expect("reused numeric slot");
        assert_ne!(replacement.generation, old.generation);
        assert!(arena.resolve(old).is_none());
    }
    let reused = session.nyphur_visibility().expect("reused holder slot");
    assert!(!reused.beyond_sight_holder_present);
    assert_eq!(reused.beyond_sight_tier, None);
    assert!(session.beyond_sight_state().is_none());
    let before = session.arena.entities[usize::from(beyond.source_slot)].clone();
    assert!(!session.activate_beyond_sight_holder(256, false).unwrap());
    assert_eq!(session.arena.entities[usize::from(beyond.source_slot)], before);
    assert_eq!(beyond.parent_entity_index, parent);
}

#[test]
fn level_two_invisible_expiry_replays_queued_setspell_word() {
    let mut session = level_two_campaign_session();
    let source = authored_status_reward_prerequisite(&mut session, 11);
    session.state.position = source.position;
    let acquired = (0..4).find_map(|_| {
        session.step_outer_turn(PlayerCommand::default(), 0);
        session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 11,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("authored family-11 acquisition");
    {
        let mut shared = session.fixture_shared_spells_mut();
        let invisible = shared.invisible.as_mut().expect("cold Invisible state");
        invisible.parent_mana = invisible.mana_cost;
    }
    assert!(session.fixture_shared_spells_mut().activate_invisible(256, false));
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared
            .invisible
            .as_mut()
            .expect("active Invisible state")
            .active_value = 1;
        shared
            .pickup_mut(outcome.source_slot)
            .expect("active Invisible holder row")
            .record[48..50]
            .copy_from_slice(&2_u16.to_le_bytes());
    }
    session.step_outer_turn(PlayerCommand::default(), 0);
    let holder = session
        .shared_spells()
        .dynamic_pickups()
        .iter()
        .find(|entity| entity.index == outcome.source_slot)
        .expect("active Invisible holder remains projected");
    assert_eq!(holder.record_bytes()[48..50], [0, 0]);
    assert_eq!(holder.activation_value, 183);
    assert_eq!(holder.record_bytes()[52..54], 183_u16.to_le_bytes());
    let invisible = session
        .shared_spells()
        .invisible_state()
        .expect("Invisible state retained after expiry");
    assert_eq!(invisible.active_value, 0);
    assert_eq!(invisible.tier, 1);
    assert_eq!(
        session
            .shared_spells()
            .global_special_state()
            .visibility_mode,
        0
    );
}

#[test]
fn level_two_beyond_sight_active_holder_ticks_through_outer_turn_and_reset() {
    let mut free = level_two_campaign_session();
    free.step_outer_turn(
        PlayerCommand {
            opcode: 0x1e,
            argument_1: 9,
            ..PlayerCommand::default()
        },
        u8::MAX,
    );
    let free_slot = acquire_level_two_beyond_sight_from_ordinary_route(&mut free).source_slot;
    let free_holder = free.shared_spells().pickup(free_slot).unwrap();
    let free_state = free.shared_spells().beyond_sight_state().unwrap();
    assert_eq!(free_holder.mana_regen, 0);
    assert_eq!(free_holder.mana, 1);
    assert_eq!(free_state.mana_regen_requirement, free_holder.mana_regen);
    assert_eq!(free_state.mana_cost, free_holder.max_mana);

    let mut session = level_two_campaign_session();
    let baseline_hash = session.shared_spells().reset_hash();
    let outcome = acquire_level_two_beyond_sight_from_ordinary_route(&mut session);
    let cold = session
        .shared_spells()
        .beyond_sight_state()
        .expect("family-12 acquisition seeds Beyond Sight state");
    assert_eq!(cold.holder_entity_index, outcome.source_slot);
    assert_eq!(cold.action, BEYOND_SIGHT_ACTIVE_ACTION);
    assert_eq!(cold.active_value, 0);
    let holder = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert_eq!(cold.tier, holder.level_gate.cast_unsigned());
    assert_eq!(cold.activation_value, holder.activation_value.cast_signed());
    assert_eq!(cold.mana_cost, holder.max_mana);
    assert_eq!(cold.mana_regen_requirement, holder.mana_regen);
    assert_eq!(
        cold.countdown,
        i16::from_le_bytes([holder.record[58], holder.record[59]])
    );

    // Continue from the same ordinarily acquired holder for both higher
    // source profiles. Carried XP and the Castle/player resources below are
    // controlled entry prerequisites, not earned campaign progression.
    // The menu, physical gate, holder visit, visibility and expiry are real.
    for tier in 1_u8..=2 {
        let mut tiered = session.clone();
        let parent = tiered.state.entity_index;
        let holder_slot = outcome.source_slot;
        let holder_handle = tiered.source_arena().handle(holder_slot).unwrap();
        let parent_handle = tiered.source_arena().handle(parent).unwrap();
        let profile = crate::spell_activation::beyond_sight_tier_profile(tier).unwrap();
        tiered.apply_carried_spell_progression(&[CarriedSpellProgress {
            family: 12,
            persistent_experience: crate::spell_activation::BEYOND_SIGHT_XP_THRESHOLDS[usize::from(tier)],
            runtime_experience: 0,
            unlocked_tier: tier as i8,
            selected_tier: tier as i8,
        }]).expect("controlled carried Beyond Sight progression");
        tiered.step_outer_turn(PlayerCommand {
            opcode: 31, argument_1: 12, argument_2: tier as i8, ..PlayerCommand::default()
        }, 0);
        let physical = tiered.shared_spells().pickup(holder_slot).unwrap();
        assert_eq!((physical.level_gate, physical.max_mana, physical.mana_regen),
            (tier as i8, profile.mana_cost, profile.mana_regen_requirement));
        assert_eq!(physical.activation_value as i16, profile.activation_ticks);
        let castle = tiered.fixture_world_objects_mut().build_castle_at(
            Position::default(), Position::default(), parent, false, true,
        ).expect("controlled source Castle for higher Beyond Sight tier");
        {
            let mut economy = tiered.fixture_world_objects_mut();
            let root = economy.castle_at_mut(castle).unwrap();
            root.level = 1;
            root.action = 5;
            root.build_state = 0;
            assert!(economy.step_castle_action(castle));
            assert_eq!((economy.castle_at(castle).unwrap().level, economy.castle_at(castle).unwrap().mana_capacity), (2, 18_000));
            assert!(economy.set_castle_mana_prerequisite_for_test(castle, profile.mana_regen_requirement));
        }
        let balance = profile.mana_cost + 1_000;
        {
            let mut shared = tiered.fixture_shared_spells_mut();
            shared.set_local_player_mana_for_test(balance);
            shared.player_entity.set_mana_regen(0);
            shared.player_entities[0] = shared.player_entity.clone();
        }
        tiered.arena.entities[usize::from(parent)].set_mana(balance);
        tiered.arena.entities[usize::from(parent)].set_mana_regen(0);
        if let Some(fire) = tiered.context.spell_fire.as_mut() { fire.caster.mana = balance; }
        let cast = PlayerCommand {
            opcode: 6, argument_1: 12, flags: 0x40, ..PlayerCommand::default()
        };

        let mut denied = tiered.clone();
        assert!(denied.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(
            castle, profile.mana_regen_requirement - 1,
        ));
        denied.step_outer_turn(cast, 0);
        denied.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(denied.shared_spells().pickup(holder_slot).unwrap().active_value, 0,
            "tier {tier} must refuse the actual below-gate Castle");
        assert!(!denied.campaign_player_visibility(crate::campaign::spec::CampaignSelection::LEVEL2, 1)
            .unwrap().beyond_sight_active);

        tiered.step_outer_turn(cast, 0);
        assert_eq!(tiered.shared_spells().pickup(holder_slot).unwrap().active_value,
            profile.activation_ticks, "the actual player arms the earlier-slot holder");
        let before_pulse = tiered.shared_spells().player_entity().mana;
        tiered.step_outer_turn(PlayerCommand::default(), 0);
        let state = tiered.shared_spells().beyond_sight_state().unwrap();
        assert_eq!((state.tier, state.active_value), (tier, profile.activation_ticks - 1));
        assert_eq!(before_pulse - tiered.shared_spells().player_entity().mana, profile.mana_cost,
            "tier {tier} charges its physical source cost at the first holder pulse");
        let visible = tiered.campaign_player_visibility(crate::campaign::spec::CampaignSelection::LEVEL2, 1).unwrap();
        assert!(visible.beyond_sight_holder_present && visible.beyond_sight_active);
        assert_eq!(visible.beyond_sight_tier, Some(tier));
        assert_eq!(tiered.source_arena().handle(holder_slot), Some(holder_handle));
        assert_eq!(tiered.source_arena().handle(parent), Some(parent_handle));
        for _ in 0..=profile.activation_ticks {
            tiered.step_outer_turn(PlayerCommand::default(), 0);
            assert!(tiered.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
            if tiered.shared_spells().pickup(holder_slot).unwrap().active_value == 0 { break; }
        }
        let expired = tiered.campaign_player_visibility(crate::campaign::spec::CampaignSelection::LEVEL2, 1).unwrap();
        assert_eq!(tiered.shared_spells().pickup(holder_slot).unwrap().active_value, 0,
            "tier {tier} must naturally expire through real holder visits");
        assert!(expired.beyond_sight_holder_present && !expired.beyond_sight_active);
        assert_eq!(expired.beyond_sight_tier, Some(tier));
        assert_eq!(tiered.source_arena().handle(holder_slot), Some(holder_handle));
        assert_eq!(tiered.shared_spells().local_player.enabled_spell_holders[12], holder_slot);
    }

    let declared_mana = 11_000_i32;
    let baseline_capacity = session.world_objects().owner_max_mana[&cold.parent_entity_index];
    assert!(baseline_capacity < cold.mana_cost);
    let castle = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            cold.parent_entity_index,
            false,
            true,
        )
        .expect("actual owner Castle for the source Beyond Sight predicate");
    assert!(session.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(
        castle,
        cold.mana_regen_requirement
            .max(declared_mana.saturating_sub(baseline_capacity)),
    ));
    // sub_60F00 adds actual owned mana rows to the imported capacity. Stage
    // this resource boundary, not the max-mana result or an earned Castle.
    // The normal player visit must retain the declared mana before slot38's
    // following first pulse; an empty Castle would clamp it to 1000.

    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_mana = declared_mana;
        shared.player_entity.mana = declared_mana;
        shared.player_entity.record[148..152].copy_from_slice(&declared_mana.to_le_bytes());
        shared.player_entities[0].mana = declared_mana;
        shared.player_entities[0].record[148..152].copy_from_slice(&declared_mana.to_le_bytes());
        shared
            .beyond_sight
            .as_mut()
            .expect("cold Beyond Sight state")
            .parent_mana = declared_mana;
    }
    // The scheduled callback reads the numeric actor, as Invisible's
    // corresponding control does. Keep this declared unit setup consistent.
    let parent_entity_index = session.state.entity_index;
    session.arena.entities[usize::from(parent_entity_index)].set_mana(declared_mana);
    let cast = PlayerCommand {
        opcode: 6,
        argument_1: 12,
        flags: 0x40,
        ..PlayerCommand::default()
    };
    // The retained native activation entry uses the same physical holder and
    // must publish its timer for the next ordinary scheduler visit.
    let mut direct = session.clone();
    assert!(direct.activate_beyond_sight_holder(256, false).unwrap());
    let direct_state = direct.beyond_sight_state().unwrap();
    assert_eq!(direct_state.active_value, cold.activation_value);
    assert_eq!(
        direct.arena.entities[usize::from(outcome.source_slot)].active_value,
        cold.activation_value
    );
    direct.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        direct.beyond_sight_state().unwrap().active_value,
        cold.activation_value - 1
    );
    let mut capacity_limited = session.clone();
    assert!(
        capacity_limited
            .fixture_world_objects_mut()
            .set_castle_mana_prerequisite_for_test(castle, 0)
    );
    capacity_limited.step_outer_turn(cast, 0);
    assert_eq!(
        capacity_limited.arena.entities[usize::from(outcome.source_slot)].active_value,
        cold.activation_value,
        "the same normal command activates the holder before the failed pulse"
    );
    assert!(capacity_limited.shared_spells().player_mana() < cold.mana_cost);
    capacity_limited.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        capacity_limited
            .shared_spells()
            .beyond_sight_state()
            .unwrap()
            .active_value,
        0
    );
    // The imported callback reloads its numeric holder before each visit.
    // Cast through the actual player command so activation reaches that row;
    // changing only the typed mirror would be discarded by the next refresh.
    session.step_outer_turn(cast, 0);
    assert!(session.world_objects().owner_max_mana[&parent_entity_index] >= declared_mana);
    let active = session
        .shared_spells()
        .beyond_sight_state()
        .expect("activated family-12 Beyond Sight state");
    assert_eq!(active.active_value, active.activation_value);
    assert_eq!(
        session.arena.entities[usize::from(outcome.source_slot)].active_value,
        active.active_value,
        "the normal cast activates the authoritative numeric holder"
    );
    assert_ne!(session.shared_spells().reset_hash(), baseline_hash);

    // Reward suppression changes XP only; the same real holder still pulses.
    let mut suppressed = session.clone();
    suppressed.fixture_shared_spells_mut().set_mission_rewards(
        crate::campaign::rewards::MissionRewards::Suppressed,
    );
    let suppressed_experience = suppressed.shared_spells().players[0].runtime_spell_experience;
    suppressed.step_outer_turn(PlayerCommand::default(), 0);
    let suppressed_status = suppressed.shared_spells().beyond_sight_state().unwrap();
    assert_eq!(suppressed_status.active_value, active.active_value - 1);
    assert_eq!(suppressed_status.experience_awarded, active.experience_awarded);
    assert_eq!(
        suppressed.shared_spells().players[0].runtime_spell_experience,
        suppressed_experience,
        "suppressed mission rewards preserve actual owner XP"
    );

    session.step_outer_turn(
        PlayerCommand {
            argument_6: 0x1234,
            argument_8: 0xabcd,
            ..PlayerCommand::default()
        },
        0,
    );
    let stepped = session
        .shared_spells()
        .beyond_sight_state()
        .expect("Beyond Sight state after outer source turn");
    assert_eq!(stepped.active_value, active.active_value - 1);
    assert_eq!(stepped.experience_awarded, 1);
    assert_eq!(
        stepped.parent_mana_regen,
        session.shared_spells().player_entity.mana_regen
    );
    assert!(
        stepped.parent_mana_regen > 0,
        "slot 38 charges the fresh pulse before slot 111 consumes it and selects the next ordinary recharge rate"
    );
    assert_eq!(stepped.countdown, active.countdown - 1);
    assert!(
        session.world_objects().beyond_sight_effects().is_empty(),
        "ordinary class-15/action-36 never constructs the separate action-72/model-74 row"
    );
    assert_eq!(
        session
            .shared_spells()
            .beyond_sight_auxiliary()
            .effect_parameter,
        0
    );
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::BeyondSightPulseEffect,
            ..
        }
    )));
    assert!(
        !session
            .shared_spells()
            .pickup_events()
            .iter()
            .any(|event| matches!(event, SpellEvent::AbilityImproved { .. }))
    );
    assert!(
        !session
            .shared_spells()
            .activation_events()
            .iter()
            .any(|event| matches!(event, FlightEvent::PrepareSound { sound_id: 61, .. }))
    );

    session.reset();
    assert!(session.shared_spells().beyond_sight_state().is_none());
    assert!(session.world_objects().beyond_sight_effects().is_empty());
    assert_eq!(session.shared_spells().reset_hash(), baseline_hash);
}

#[test]
fn level_two_beyond_sight_threshold_crossing_emits_improvement_after_award() {
    let mut session = level_two_campaign_session();
    let outcome = acquire_level_two_beyond_sight_from_ordinary_route(&mut session);
    // Select the source physical tier through SetSpell before staging XP.
    session.step_outer_turn(PlayerCommand {
        opcode: 31, argument_1: 12, argument_2: 1, ..PlayerCommand::default()
    }, 0);
    let physical = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert_eq!((physical.level_gate, physical.max_mana, physical.mana_regen, physical.activation_value),
        (1, 20_000, 20_000, 261));
    let casting_mana = physical.max_mana;
    let local_entity_index = session.state.entity_index;
    session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            local_entity_index,
            false,
            true,
        )
        .expect("source-order threshold Castle allocation");
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("source-order threshold Castle")
        .mana = 9_999;

    {
        let mut shared = session.fixture_shared_spells_mut();
        let owner_index = shared
            .players
            .iter()
            .position(|player| player.entity_index == local_entity_index)
            .expect("local player row");
        let owner = &mut shared.players[owner_index];
        owner.runtime_spell_experience[12] = 359;
        owner.record[212..216].copy_from_slice(&359_i32.to_le_bytes());
        owner.spell_unlocked_levels[12] = 0;
        owner.record[514] = 0;
        owner.family_selected_tiers[12] = 0;
        owner.record[540] = 0;
        owner.enabled_spell_holders[12] = 0;
        owner.record[268 + 12 * 2..270 + 12 * 2].fill(0);
        owner.spell_hand_eligibility[12] = 0;
        owner.record[398 + 12] = 0;
        owner.spell_enabled_flags[12] = 1;
        owner.record[450 + 12] = 1;
        shared.local_player = owner.clone();
        shared.spell_experience[12] = 359;
        shared.spell_levels[12] = 0;
        shared.pickup_events.clear();
        shared.events.clear();
        shared.set_local_player_mana_for_test(casting_mana);
    }
    // Test setup must publish the staged player row and mana to their
    // canonical source owners before the real holder activation/visit.
    {
        let live = &mut session.session.state.live;
        let slot = usize::from(live.core.runtime.local_player_slot);
        live.core.players[slot] = live.shared_spells.local_player.clone();
        live.arena.entities[usize::from(local_entity_index)].set_mana(casting_mana);
    }
    // The in-flight source holder may outlive its enabled-inventory entry.
    activate_status_source_for_test(&mut session, outcome.source_slot);
    session.fixture_shared_spells_mut().events.clear();
    session.step_outer_turn(PlayerCommand::default(), 0);

    let mut shared = session.shared_spells();
    let owner = shared
        .players
        .iter()
        .find(|player| player.entity_index == local_entity_index)
        .expect("local player row after threshold crossing");
    assert_eq!(owner.runtime_spell_experience[12], 360);
    assert_eq!(owner.record_bytes()[212..216], 360_i32.to_le_bytes());
    assert_eq!(owner.spell_unlocked_levels[12], 1);
    assert_eq!(owner.record_bytes()[514], 1);
    assert_eq!(owner.family_selected_tiers[12], 0);
    assert_eq!(owner.record_bytes()[540], 0);
    assert_eq!(shared.spell_experience()[12], 360);
    assert_eq!(shared.spell_levels()[12], 1);
    let stepped = shared
        .beyond_sight_state()
        .expect("tier-1 Beyond Sight state after source-order pulse");
    assert_eq!(stepped.tier, 1);
    assert_eq!(stepped.active_value, 0);
    assert_eq!(stepped.experience_awarded, 1);
    assert_eq!(
        shared.pickup_events(),
        &[SpellEvent::AbilityImproved {
            source_family: 12,
            tier: 1,
        }]
    );
    assert_eq!(
        shared
            .activation_events()
            .iter()
            .filter(|event| matches!(event, FlightEvent::PrepareSound { sound_id: 61, .. }))
            .count(),
        1
    );

    let runtime_after_first_pulse = owner.runtime_spell_experience[12];
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session.shared_spells().spell_experience()[12],
        runtime_after_first_pulse,
        "a terminal/later pulse cannot award a second first-pulse XP"
    );
    assert_eq!(
        session
            .shared_spells()
            .pickup_events()
            .iter()
            .filter(|event| matches!(event, SpellEvent::AbilityImproved { .. }))
            .count(),
        0
    );
    assert_eq!(outcome.parent_entity_index, local_entity_index);
}

#[test]
fn level_two_beyond_sight_threshold_without_source_enabled_array_or_holder_is_silent() {
    let mut session = level_two_campaign_session();
    let outcome = acquire_level_two_beyond_sight_from_ordinary_route(&mut session);
    // Select the source physical tier through SetSpell before staging XP.
    session.step_outer_turn(PlayerCommand {
        opcode: 31, argument_1: 12, argument_2: 1, ..PlayerCommand::default()
    }, 0);
    let physical = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert_eq!((physical.level_gate, physical.max_mana, physical.mana_regen, physical.activation_value),
        (1, 20_000, 20_000, 261));
    let casting_mana = physical.max_mana;
    let local_entity_index = session.state.entity_index;

    {
        let mut shared = session.fixture_shared_spells_mut();
        let owner_index = shared
            .players
            .iter()
            .position(|player| player.entity_index == local_entity_index)
            .expect("local player row");
        let owner = &mut shared.players[owner_index];
        owner.runtime_spell_experience[12] = 359;
        owner.record[212..216].copy_from_slice(&359_i32.to_le_bytes());
        owner.spell_unlocked_levels[12] = 0;
        owner.record[514] = 0;
        owner.family_selected_tiers[12] = 2;
        owner.record[540] = 2;
        owner.left_spell_slot_raw = -1;
        owner.right_spell_slot_raw = -1;
        owner.record[554..556].copy_from_slice(&(-1_i16).to_le_bytes());
        owner.record[556..558].copy_from_slice(&(-1_i16).to_le_bytes());
        owner.spell_hand_eligibility[12] = 1;
        owner.record[398 + 12] = 1;
        owner.spell_enabled_flags[12] = 0;
        owner.record[450 + 12] = 0;
        owner.enabled_spell_holders[12] = 0;
        owner.record[268 + 12 * 2..270 + 12 * 2].fill(0);
        shared.local_player = owner.clone();
        shared.spell_experience[12] = 359;
        shared.spell_levels[12] = 0;
        shared.pickup_events.clear();
        shared.events.clear();
        shared.set_local_player_mana_for_test(casting_mana);
    }
    // Test setup must publish the staged player row and mana to their
    // canonical source owners before the real holder activation/visit.
    {
        let live = &mut session.session.state.live;
        let slot = usize::from(live.core.runtime.local_player_slot);
        live.core.players[slot] = live.shared_spells.local_player.clone();
        live.arena.entities[usize::from(local_entity_index)].set_mana(casting_mana);
    }
    // The in-flight source holder may outlive its enabled-inventory entry.
    activate_status_source_for_test(&mut session, outcome.source_slot);
    session.step_outer_turn(PlayerCommand::default(), 0);

    let mut shared = session.shared_spells();
    let owner = shared
        .players
        .iter()
        .find(|player| player.entity_index == local_entity_index)
        .expect("local player row after silent threshold crossing");
    assert_eq!(owner.runtime_spell_experience[12], 360);
    assert_eq!(owner.record_bytes()[212..216], 360_i32.to_le_bytes());
    assert_eq!(owner.spell_unlocked_levels[12], 1);
    assert_eq!(owner.record_bytes()[514], 1);
    assert_eq!(owner.family_selected_tiers[12], 1);
    assert_eq!(owner.record_bytes()[540], 1);
    assert_eq!(shared.spell_experience()[12], 360);
    assert_eq!(shared.spell_levels()[12], 1);
    assert!(shared.pickup_events().is_empty());
    assert!(
        !shared
            .activation_events()
            .iter()
            .any(|event| matches!(event, FlightEvent::PrepareSound { sound_id: 61, .. }))
    );
    assert_eq!(outcome.parent_entity_index, local_entity_index);
}

#[test]
fn level_two_beyond_sight_wrapping_level_drop_still_emits_source_improvement() {
    let mut session = level_two_campaign_session();
    let outcome = acquire_level_two_beyond_sight_from_ordinary_route(&mut session);
    // Select the source physical tier through SetSpell before staging XP.
    session.step_outer_turn(PlayerCommand {
        opcode: 31, argument_1: 12, argument_2: 1, ..PlayerCommand::default()
    }, 0);
    let physical = session.shared_spells().pickup(outcome.source_slot).unwrap();
    assert_eq!((physical.level_gate, physical.max_mana, physical.mana_regen, physical.activation_value),
        (1, 20_000, 20_000, 261));
    let casting_mana = physical.max_mana;
    let local_entity_index = session.state.entity_index;
    {
        let mut shared = session.fixture_shared_spells_mut();
        let owner_index = shared
            .players
            .iter()
            .position(|player| player.entity_index == local_entity_index)
            .expect("local player row");
        let owner = &mut shared.players[owner_index];
        owner.persistent_spell_experience[12] = 0;
        owner.record[108..112].fill(0);
        owner.runtime_spell_experience[12] = i32::MAX;
        owner.record[212..216].copy_from_slice(&i32::MAX.to_le_bytes());
        owner.spell_unlocked_levels[12] = 2;
        owner.record[514] = 2;
        owner.family_selected_tiers[12] = 2;
        owner.record[540] = 2;
        shared.local_player = owner.clone();
        shared.spell_experience[12] = i32::MAX;
        shared.spell_levels[12] = 2;
        shared.pickup_events.clear();
        shared.events.clear();
        shared.set_local_player_mana_for_test(casting_mana);
    }
    // Test setup must publish the staged player row and mana to their
    // canonical source owners before the real holder activation/visit.
    {
        let live = &mut session.session.state.live;
        let slot = usize::from(live.core.runtime.local_player_slot);
        live.core.players[slot] = live.shared_spells.local_player.clone();
        live.arena.entities[usize::from(local_entity_index)].set_mana(casting_mana);
    }
    // The in-flight source holder may outlive its enabled-inventory entry.
    activate_status_source_for_test(&mut session, outcome.source_slot);
    session.step_outer_turn(PlayerCommand::default(), 0);

    let mut shared = session.shared_spells();
    let owner = shared
        .players
        .iter()
        .find(|player| player.entity_index == local_entity_index)
        .expect("local player row after wrapping award");
    assert_eq!(owner.runtime_spell_experience[12], i32::MIN);
    assert_eq!(owner.record_bytes()[212..216], i32::MIN.to_le_bytes());
    assert_eq!(owner.spell_unlocked_levels[12], 0);
    assert_eq!(owner.record_bytes()[514], 0);
    assert_eq!(owner.family_selected_tiers[12], 0);
    assert_eq!(owner.record_bytes()[540], 0);
    assert_eq!(shared.spell_experience()[12], i32::MIN);
    assert_eq!(shared.spell_levels()[12], 0);
    assert_eq!(
        shared.pickup_events(),
        &[SpellEvent::AbilityImproved {
            source_family: 12,
            tier: 0,
        }]
    );
    assert_eq!(
        shared.activation_events().iter().filter(|event| matches!(event,
            FlightEvent::PrepareSound { audio_site: crate::MissionAudioSite::AbilityImproved, .. }
        )).cloned().collect::<Vec<_>>(),
        vec![FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::AbilityImproved,
            entity_index: 0,
            player_index: -1,
            sound_id: 61,
        }]
    );
}

#[test]
fn level_two_remote_beyond_sight_owner_does_not_overwrite_local_mana_projection() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 remote Beyond Sight session");
    let source_position = session.shared_spells().pickups()[0].position;
    let local_mana = session.shared_spells().player_mana();
    let local_beyond_sight = session.shared_spells().beyond_sight_state();
    let remote_mana = local_mana.wrapping_add(7_777);
    {
        let mut shared = session.fixture_shared_spells_mut();
        let remote = &mut shared.player_entities[1];
        remote.active = true;
        remote.model = 0;
        remote.mana = remote_mana;
        remote.record[2] = 1;
        remote.record[68] = 0;
        remote.position = source_position;
        remote.record[80..82].copy_from_slice(&source_position.x.to_le_bytes());
        remote.record[82..84].copy_from_slice(&source_position.y.to_le_bytes());
        remote.record[84..86].copy_from_slice(&source_position.z.to_le_bytes());
        shared.pickups[0].phase = 0;
        shared.pickups[0].record[66] = 0;
    }
    let far_position = Position {
        x: source_position.x.wrapping_add(0x2000),
        y: source_position.y,
        z: source_position.z,
    };
    let outcome = (0..4).find_map(|_| {
        session
            .fixture_shared_spells_mut()
            .step_spell_acquisition(12, 111, far_position)
            .expect("remote family-12 source pass")
    });
    let outcome = outcome.expect("remote model-0 player acquires Beyond Sight");
    assert_eq!(outcome.parent_entity_index, 112);
    let beyond_sight = session
        .shared_spells()
        .pickup(outcome.source_slot)
        .expect("remote acquisition retains its actual Beyond Sight holder");
    assert_eq!(beyond_sight.source_spell_parent_entity_index(), 112);
    let casting_mana = remote_mana.max(beyond_sight.max_mana);
    assert_eq!(session.shared_spells().player_entities[1].mana, remote_mana);
    assert_eq!(session.shared_spells().beyond_sight_state(), local_beyond_sight);
    assert_eq!(session.shared_spells().player_mana(), local_mana);

    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_entities[1].set_mana(casting_mana);
        let remote_player = &mut shared.players[1];
        remote_player.runtime_spell_experience[12] = 359;
        remote_player.record[212..216].copy_from_slice(&359_i32.to_le_bytes());
        remote_player.spell_unlocked_levels[12] = 0;
        remote_player.record[514] = 0;
        remote_player.family_selected_tiers[12] = 0;
        remote_player.record[540] = 0;
        shared.pickup_events.clear();
        shared.events.clear();
    }
    // This existing XP control declares a second model-0 body. Reflect that
    // declaration in the actual actor read by sub6D8B0; real model-1 rival
    // no-award behavior is covered by the imported Mission18 control.
    {
        let actor = &mut session.arena.entities[usize::from(outcome.parent_entity_index)];
        actor.model = 0;
        actor.record[68] = 0;
    }
    activate_status_source_for_test(&mut session, outcome.source_slot);
    let local_runtime_before = session.shared_spells().spell_experience()[12];
    let local_level_before = session.shared_spells().spell_levels()[12];
    let local_record_before =
        session.shared_spells().local_player.record_bytes()[212..216].to_vec();
    let remote_runtime_before = session.shared_spells().players[1].runtime_spell_experience[12];
    let hash_before = session.shared_spells().reset_hash();
    {
        let live = &mut session.session.state.live;
        support_spells::step_source_slot(
            &mut live.shared_spells,
            &mut live.arena,
            &mut live.core,
            outcome.source_slot,
            None,
        )
        .expect("actual remote action-36 source pulse");
    }
    let mut shared = session.shared_spells();
    assert_eq!(shared.beyond_sight_state(), local_beyond_sight);
    assert_eq!(
        shared.players[1].runtime_spell_experience[12],
        remote_runtime_before.wrapping_add(1)
    );
    assert_eq!(
        shared.players[1].record_bytes()[212..216],
        360_i32.to_le_bytes()
    );
    assert_eq!(shared.players[1].spell_unlocked_levels[12], 1);
    assert_eq!(shared.players[1].record_bytes()[514], 1);
    assert_eq!(shared.players[1].family_selected_tiers[12], 0);
    assert_eq!(shared.players[1].record_bytes()[540], 0);
    assert_eq!(shared.spell_experience()[12], local_runtime_before);
    assert_eq!(shared.spell_levels()[12], local_level_before);
    assert_eq!(
        shared.local_player.record_bytes()[212..216],
        local_record_before
    );
    assert_ne!(
        shared.reset_hash(),
        hash_before,
        "the global hash includes the remote row"
    );
    assert_eq!(
        shared.pickup_events(),
        &[SpellEvent::AbilityImproved {
            source_family: 12,
            tier: 1,
        }]
    );
    assert_eq!(
        shared.activation_events(),
        &[FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::AbilityImproved,
            entity_index: 0,
            player_index: -1,
            sound_id: 61,
        }]
    );
}

#[test]
fn level_two_beyond_sight_core_menu_preserves_raw_opcode41_without_physical_mutation() {
    let (mut session, source_slot) = level_two_acquired_family12_menu_session();

    let mut shared = session.shared_spells();
    let holder_before_locked_menu = shared
        .pickups()
        .iter()
        .chain(shared.dynamic_pickups().iter())
        .find(|holder| holder.index == source_slot)
        .expect("acquired family-12 holder");
    assert_eq!(holder_before_locked_menu.level_gate, 0);
    assert_eq!(holder_before_locked_menu.action, BEYOND_SIGHT_ACTIVE_ACTION);
    assert_eq!(holder_before_locked_menu.record_bytes()[74], 0);
    assert_eq!(holder_before_locked_menu.mana_cost, 10_000);
    let holder_before_locked_menu = (
        holder_before_locked_menu.level_gate,
        holder_before_locked_menu.action,
        holder_before_locked_menu.activation_value,
        holder_before_locked_menu.mana_cost,
        holder_before_locked_menu.record_bytes()[74],
    );

    session.step_outer_turn(
        PlayerCommand {
            opcode: 40,
            argument_1: 12,
            argument_2: 7,
            ..PlayerCommand::default()
        },
        0,
    );
    let mut shared = session.shared_spells();
    assert_eq!(shared.players[0].record_bytes()[560], 7);
    assert_eq!(shared.players[0].record_bytes()[561], 12);
    assert_eq!(shared.players[0].record_bytes()[562], 0);
    assert_eq!(shared.players[0].family_selected_tiers[12], 0);
    let holder_after_op40 = shared
        .pickups()
        .iter()
        .chain(shared.dynamic_pickups().iter())
        .find(|holder| holder.index == source_slot)
        .map(|holder| {
            (
                holder.level_gate,
                holder.action,
                holder.activation_value,
                holder.mana_cost,
                holder.record_bytes()[74],
            )
        })
        .expect("family-12 holder after opcode 40");
    assert_eq!(holder_after_op40, holder_before_locked_menu);

    session.step_outer_turn(
        PlayerCommand {
            opcode: 41,
            argument_1: 1,
            ..PlayerCommand::default()
        },
        0,
    );
    let mut shared = session.shared_spells();
    assert_eq!(shared.players[0].record_bytes()[561], 12);
    assert_eq!(shared.players[0].record_bytes()[562], 1);
    assert_eq!(shared.players[0].selected_spell_ui_index, 12);
    assert_eq!(shared.players[0].selected_subspell_index, 1);
    assert_eq!(shared.players[0].family_selected_tiers[12], 1);
    assert_eq!(shared.players[0].record_bytes()[540], 1);
    assert_eq!(shared.spell_levels()[12], 0);
    let holder_after_op41 = shared
        .pickups()
        .iter()
        .chain(shared.dynamic_pickups().iter())
        .find(|holder| holder.index == source_slot)
        .map(|holder| {
            (
                holder.level_gate,
                holder.action,
                holder.activation_value,
                holder.mana_cost,
                holder.record_bytes()[74],
            )
        })
        .expect("family-12 holder after opcode 41");
    assert_eq!(holder_after_op41, holder_before_locked_menu);
}

#[test]
fn level_two_beyond_sight_core_opcode31_applies_profile_at_zero_unlocked_tier() {
    let (mut session, source_slot) = level_two_acquired_family12_menu_session();
    // The source menu protocol is 40 -> 41 -> 31/32. The raw opcode-41
    // write remains visible at XP tier zero; opcode 31 is the separate
    // physical SetSpell projection, not a UI-level locked-tier refusal.
    session.step_outer_turn(
        PlayerCommand {
            opcode: 40,
            argument_1: 12,
            argument_2: 7,
            ..PlayerCommand::default()
        },
        0,
    );
    session.step_outer_turn(
        PlayerCommand {
            opcode: 41,
            argument_1: 1,
            ..PlayerCommand::default()
        },
        0,
    );
    session.step_outer_turn(
        PlayerCommand {
            opcode: 31,
            argument_1: 12,
            argument_2: 1,
            ..PlayerCommand::default()
        },
        0,
    );
    let mut shared = session.shared_spells();
    assert_eq!(shared.spell_levels()[12], 0);
    assert_eq!(shared.players[0].family_selected_tiers[12], 1);
    assert_eq!(shared.players[0].record_bytes()[540], 1);
    assert_eq!(shared.players[0].left_spell_slot_raw, 12);
    assert_eq!(shared.players[0].left_subspell_index, 1);
    assert_eq!(shared.players[0].record_bytes()[558], 1);
    let holder_after_op31 = shared
        .pickups()
        .iter()
        .chain(shared.dynamic_pickups().iter())
        .find(|holder| holder.index == source_slot)
        .expect("family-12 holder after opcode 31");
    assert_eq!(holder_after_op31.level_gate, 1);
    assert_eq!(holder_after_op31.record_bytes()[74], 1);
    assert_eq!(holder_after_op31.activation_value, 261);
    let selected = shared
        .beyond_sight_state()
        .expect("selected Beyond Sight state");
    assert_eq!(
        selected.activation_value,
        holder_after_op31.activation_value.cast_signed()
    );
    assert_eq!(selected.mana_cost, holder_after_op31.max_mana);
    assert_eq!(
        selected.mana_regen_requirement,
        holder_after_op31.mana_regen
    );
    assert_eq!(
        shared
            .beyond_sight_state()
            .expect("cold Beyond Sight state")
            .tier,
        1
    );

    session.step_outer_turn(
        PlayerCommand {
            opcode: 32,
            argument_1: 12,
            argument_2: 1,
            ..PlayerCommand::default()
        },
        0,
    );
    let mut shared = session.shared_spells();
    assert_eq!(shared.players[0].right_spell_slot_raw, 12);
    assert_eq!(shared.players[0].right_subspell_index, 1);
    assert_eq!(shared.players[0].record_bytes()[559], 1);

    // The protocol control above does not claim an earned unlock. Exercise
    // both selected payloads through the ordinary cast and holder visit.
    for (tier, duration, cost) in [(1, 261, 20_000), (2, 361, 30_000)] {
        let mut selected = session.clone();
        if tier == 2 {
            for command in [
                PlayerCommand {
                    opcode: 40,
                    argument_1: 12,
                    argument_2: 7,
                    ..PlayerCommand::default()
                },
                PlayerCommand {
                    opcode: 41,
                    argument_1: tier,
                    ..PlayerCommand::default()
                },
                PlayerCommand {
                    opcode: 31,
                    argument_1: 12,
                    argument_2: tier,
                    ..PlayerCommand::default()
                },
            ] {
                selected.step_outer_turn(command, 0);
            }
        }
        let state = selected.shared_spells().beyond_sight_state().unwrap();
        assert_eq!(
            (state.tier, state.activation_value, state.mana_cost),
            (tier as u8, duration, cost)
        );
        let parent = state.parent_entity_index;
        let castle = selected
            .fixture_world_objects_mut()
            .build_castle_at(
                Position::default(),
                Position::default(),
                parent,
                false,
                true,
            )
            .expect("actual owner Castle for Beyond Sight tier");
        assert!(
            selected
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, state.mana_regen_requirement)
        );
        let mana = cost + 1_000;
        {
            let mut shared = selected.fixture_shared_spells_mut();
            shared.player_mana = mana;
            shared.player_entity.mana = mana;
            shared.player_entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
            shared.player_entities[0].mana = mana;
            shared.player_entities[0].record[148..152].copy_from_slice(&mana.to_le_bytes());
            shared.beyond_sight.as_mut().unwrap().parent_mana = mana;
        }
        selected.arena.entities[usize::from(parent)].set_mana(mana);
        selected.step_outer_turn(
            PlayerCommand {
                opcode: 6,
                argument_1: 12,
                flags: 0x40,
                ..PlayerCommand::default()
            },
            0,
        );
        let activated = selected.shared_spells().beyond_sight_state().unwrap();
        assert_eq!(activated.active_value, duration);
        assert_eq!(
            selected.arena.entities[usize::from(source_slot)].active_value,
            duration
        );
        selected.step_outer_turn(PlayerCommand::default(), 0);
        let pulsed = selected.shared_spells().beyond_sight_state().unwrap();
        let parent_after = &selected.arena.entities[usize::from(parent)];
        let source = &selected.arena.entities[usize::from(source_slot)];
        assert_eq!(pulsed.active_value, duration - 1,
            "tier {tier}: holder active={} cost={} gate={} parent mana={} regen={} castle={:?}",
            source.active_value, source.max_mana, source.mana_regen,
            parent_after.mana, parent_after.mana_regen,
            selected.world_objects().castle_for_owner(parent).map(|c| (c.mana, c.mana_capacity)));
        assert_eq!(pulsed.experience_awarded, activated.experience_awarded + 1);
    }
}

#[test]
fn level_two_beyond_sight_expiry_replays_queued_setspell_word() {
    let mut session = level_two_campaign_session();
    let source_slot = acquire_level_two_beyond_sight_from_ordinary_route(&mut session).source_slot;
    let parent = session.state.entity_index;
    let castle = session
        .fixture_world_objects_mut()
        .build_castle_at(
            Position::default(),
            Position::default(),
            parent,
            false,
            true,
        )
        .expect("actual owner Castle for the source Beyond Sight predicate");
    assert!(
        session
            .fixture_world_objects_mut()
            .set_castle_mana_prerequisite_for_test(castle, 10_000)
    );
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_mana = 11_000;
        shared.player_entity.mana = 11_000;
        shared.player_entity.record[148..152].copy_from_slice(&11_000_i32.to_le_bytes());
        shared.player_entities[0].mana = 11_000;
        shared.player_entities[0].record[148..152].copy_from_slice(&11_000_i32.to_le_bytes());
        shared
            .beyond_sight
            .as_mut()
            .expect("cold Beyond Sight state")
            .parent_mana = 11_000;
    }
    session.arena.entities[usize::from(parent)].set_mana(11_000);
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: 12,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    assert_eq!(
        session.arena.entities[usize::from(source_slot)].active_value,
        151,
        "the ordinary command activated the authoritative imported holder"
    );
    // While the holder is active, SetSpell queues the newly selected tier in
    // word 0x2c. The earlier synthetic test wrote that projection directly and
    // therefore bypassed the authoritative imported row.
    for command in [
        PlayerCommand {
            opcode: 40,
            argument_1: BEYOND_SIGHT_FAMILY.cast_signed(),
            argument_2: 7,
            ..PlayerCommand::default()
        },
        PlayerCommand {
            opcode: 41,
            argument_1: 1,
            ..PlayerCommand::default()
        },
        PlayerCommand {
            opcode: 31,
            argument_1: BEYOND_SIGHT_FAMILY.cast_signed(),
            argument_2: 1,
            ..PlayerCommand::default()
        },
    ] {
        session.step_outer_turn(command, 0);
    }
    assert_eq!(
        session
            .shared_spells()
            .pickup(source_slot)
            .expect("active Beyond Sight holder after SetSpell")
            .record_bytes()[48..50],
        2_u16.to_le_bytes()
    );
    let mut free = session.clone();
    free.step_outer_turn(
        PlayerCommand {
            opcode: 0x1e,
            argument_1: 9,
            ..PlayerCommand::default()
        },
        0,
    );
    assert!(free.shared_spells.free_spell_usage);
    let source = &mut free.arena.entities[usize::from(source_slot)];
    source.active_value = 1;
    source.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
    free.fixture_shared_spells_mut()
        .beyond_sight
        .as_mut()
        .expect("active Beyond Sight state")
        .active_value = 1;
    free.step_outer_turn(PlayerCommand::default(), 0);
    let free_holder = free.shared_spells().pickup(source_slot).unwrap();
    let free_state = free.shared_spells().beyond_sight_state().unwrap();
    assert_eq!(free_holder.record_bytes()[48..50], [0, 0]);
    assert_eq!(free_holder.level_gate, 1);
    assert_eq!(free_holder.activation_value, 261);
    assert_eq!(free_holder.mana_regen, 0);
    assert_eq!(free_holder.mana, 1);
    assert_eq!(free_state.tier, 1);
    assert_eq!(free_state.mana_regen_requirement, 0);
    let source = &mut session.arena.entities[usize::from(source_slot)];
    source.active_value = 1;
    source.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
    session
        .fixture_shared_spells_mut()
        .beyond_sight
        .as_mut()
        .expect("active Beyond Sight state")
        .active_value = 1;
    session.step_outer_turn(PlayerCommand::default(), 0);
    let holder = session
        .shared_spells()
        .pickups()
        .iter()
        .chain(session.shared_spells().dynamic_pickups().iter())
        .find(|entity| entity.index == source_slot)
        .expect("active Beyond Sight holder remains projected");
    assert_eq!(holder.record_bytes()[48..50], [0, 0]);
    assert_eq!(holder.activation_value, 261);
    assert_eq!(holder.record_bytes()[52..54], 261_u16.to_le_bytes());
    let beyond_sight = session
        .shared_spells()
        .beyond_sight_state()
        .expect("Beyond Sight state retained after expiry");
    assert_eq!(beyond_sight.active_value, 0);
    assert_eq!(beyond_sight.tier, 1);
    assert_eq!(beyond_sight.mana_regen_requirement, 20_000);
}

#[test]
fn level_two_persistent_replacement_reaches_production_acquisition_and_reallocates() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 persistent replacement session");
    let position = Position {
        x: 3_072,
        y: 5_120,
        z: 128,
    };
    let first = session
        .allocate_spell_replacement(11, 38, position)
        .expect("persistent family-11 source allocation");
    session.state.position = position;
    let mut acquired = None;
    for _ in 0..4 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        acquired = session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 11,
                    source_slot,
                    result: Some(outcome),
                    ..
                } => Some((*source_slot, *outcome)),
                _ => None,
            });
        if acquired.is_some() {
            break;
        }
    }
    let (source_slot, outcome) = acquired.expect("persistent family-11 source acquisition");
    assert_eq!(source_slot, first.source_entity_index);
    assert_eq!(outcome.holder_action, 33);
    assert_eq!(outcome.replacement_action, Some(35));
    let rows = session.world_objects().spell_replacements();
    let holder = rows
        .iter()
        .find(|row| row.source_entity_index == first.source_entity_index)
        .expect("acquired persistent source remains in arena");
    assert_eq!(holder.action, 33);
    let replacement = rows
        .iter()
        .find(|row| row.source_entity_index != first.source_entity_index && row.action == 35)
        .expect("sub_69250 replacement source");
    assert_eq!(replacement.family, 11);
    assert_eq!(replacement.parent_entity_index, outcome.parent_entity_index);
    assert_eq!(replacement.position, position);
    assert!(
        session
            .shared_spells()
            .dynamic_pickups()
            .iter()
            .any(|entity| {
                entity.index == replacement.source_entity_index && entity.action == 35
            })
    );
    assert_eq!(
        session
            .shared_spells()
            .persistent_acquisition_states()
            .get(&replacement.source_entity_index)
            .expect("persistent family-11 acquisition state")
            .source_slot,
        replacement.source_entity_index
    );
}

#[test]
fn level_two_persistent_replacement_boundary_is_complete() {
    let persistent_spell_sources = |session: &Mc2Simulation| {
        session
            .shared_spells()
            .pickups()
            .iter()
            .chain(session.shared_spells().dynamic_pickups().iter())
            .filter(|entity| {
                entity.class == 15
                    && matches!(entity.model, 6 | 11 | 12)
                    && matches!(entity.action, 20 | 35 | 38)
            })
            .map(|entity| (entity.index, entity.model, entity.action))
            .collect::<Vec<_>>()
    };

    let package_session = level_two_campaign_session();
    let ordinary_authored_spell_rows = package_session
        .mission()
        .authored_features()
        .iter()
        .filter(|feature| feature.kind == 15 && matches!(feature.subtype, 6 | 11 | 12))
        .map(|feature| (feature.index, feature.subtype, feature.stage_tag))
        .collect::<Vec<_>>();
    assert_eq!(
        ordinary_authored_spell_rows,
        vec![(155, 6, 1), (156, 11, 1), (166, 12, 1)]
    );
    let stage_two_spell_rows = package_session
        .mission()
        .authored_features()
        .iter()
        .filter(|feature| {
            feature.kind == 15 && matches!(feature.subtype, 6 | 11 | 12) && feature.stage_tag == 2
        })
        .map(|feature| feature.index)
        .collect::<Vec<_>>();
    assert!(
        stage_two_spell_rows.is_empty(),
        "qualified Level 2 package unexpectedly contains stage-2 spell rows: {stage_two_spell_rows:?}"
    );
    assert_eq!(
        physical_spell_action(6, PhysicalSpellActionRole::OrdinaryPickup),
        Some(19)
    );
    assert_eq!(
        physical_spell_action(11, PhysicalSpellActionRole::OrdinaryPickup),
        Some(34)
    );
    assert_eq!(
        physical_spell_action(12, PhysicalSpellActionRole::OrdinaryPickup),
        Some(37)
    );
    assert_eq!(
        [
            physical_spell_action(6, PhysicalSpellActionRole::PersistentPickup),
            physical_spell_action(11, PhysicalSpellActionRole::PersistentPickup),
            physical_spell_action(12, PhysicalSpellActionRole::PersistentPickup),
        ],
        [Some(20), Some(35), Some(38)]
    );

    let acquire_ordinary = |session: &mut Mc2Simulation,
                            authored_index: u16,
                            family: u8,
                            source_action: u8,
                            holder_action: u8| {
        let source = session
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|source| source.authored_index == authored_index)
            .copied()
            .expect("authored ordinary spell source");
        assert_eq!(source.family, family);
        assert_eq!(source.action, source_action);
        let source_slot = source.source_entity_index;
        let baseline_replacements = session.world_objects().spell_replacements().to_vec();
        let baseline_persistent_sources = persistent_spell_sources(session);
        let player_entity_index = session.state.entity_index;
        session
            .set_entity_position(player_entity_index, source.position)
            .expect("qualified player-position input");
        let acquired = (0..4).find_map(|_| {
            session.step_outer_turn(PlayerCommand::default(), 0);
            session
                .dispatch_events()
                .iter()
                .find_map(|event| match event {
                    Mc2DispatchEvent::SpellAcquisition {
                        family: observed_family,
                        source_slot: observed_slot,
                        result: Some(outcome),
                        ..
                    } if *observed_family == family && *observed_slot == source_slot => {
                        Some(*outcome)
                    }
                    _ => None,
                })
        });
        let outcome = acquired.expect("ordinary spell source acquisition");
        assert_eq!(outcome.family, family);
        assert_eq!(outcome.source_slot, source_slot);
        assert_eq!(outcome.holder_action, holder_action);
        assert_eq!(outcome.replacement_action, None);
        assert_eq!(
            session.shared_spells().acquisition_states().iter()
                .find(|state| state.family == family)
                .expect("ordinary pickup retains its acquisition record")
                .authored_source_index,
            authored_index
        );
        assert_eq!(
            session.world_objects().spell_replacements(),
            baseline_replacements
        );
        assert_eq!(
            persistent_spell_sources(session),
            baseline_persistent_sources
        );
        let holder = session
            .shared_spells()
            .dynamic_pickups()
            .iter()
            .find(|entity| entity.index == source_slot)
            .expect("ordinary holder remains in the shared arena");
        assert_eq!(holder.action, holder_action);
        source_slot
    };

    for (authored_index, family, source_action, holder_action) in
        [(155, 6, 19, 18), (156, 11, 34, 33)]
    {
        let mut session = level_two_campaign_session();
        let baseline_campaign_hash = session.campaign_state_hash();
        let baseline_shared_hash = session.shared_spells().reset_hash();
        let baseline_economy_hash = session.world_objects().reset_hash();
        // The spell is a vault reward, so materialize its actual authored
        // reward group before testing ordinary acquisition and reset.
        let source = authored_status_reward_prerequisite(&mut session, family);
        assert_eq!(source.authored_index, authored_index);
        let source_slot = acquire_ordinary(
            &mut session,
            authored_index,
            family,
            source_action,
            holder_action,
        );
        assert!(persistent_spell_sources(&session).is_empty());
        assert!(session.world_objects().spell_replacements().is_empty());
        assert_ne!(session.campaign_state_hash(), baseline_campaign_hash);
        assert_ne!(session.shared_spells().reset_hash(), baseline_shared_hash);
        assert_ne!(session.world_objects().reset_hash(), baseline_economy_hash);
        assert!(session.dispatch_events().iter().all(|event| {
            !matches!(
                event,
                Mc2DispatchEvent::DynamicArena {
                    source_slot: observed_slot,
                    kind: ArenaObjectKind::SpellReplacement,
                    ..
                } if *observed_slot == source_slot
            )
        }));

        session.reset();
        assert_eq!(session.campaign_state_hash(), baseline_campaign_hash);
        assert_eq!(session.shared_spells().reset_hash(), baseline_shared_hash);
        assert_eq!(session.world_objects().reset_hash(), baseline_economy_hash);
        assert!(session.world_objects().spell_replacements().is_empty());
        assert!(persistent_spell_sources(&session).is_empty());
    }

    let mut family12_session = level_two_campaign_session();
    let baseline_campaign_hash = family12_session.campaign_state_hash();
    let baseline_shared_hash = family12_session.shared_spells().reset_hash();
    let baseline_economy_hash = family12_session.world_objects().reset_hash();
    let baseline_persistent_sources = persistent_spell_sources(&family12_session);
    let (source_class, source_model, source_action, source_position) = family12_session
        .shared_spells()
        .pickups()
        .iter()
        .find(|source| source.index == 38)
        .map(|source| (source.class, source.model, source.action, source.position))
        .expect("qualified reset family-12 source");
    assert_eq!(source_class, 15);
    assert_eq!(source_model, 12);
    assert_eq!(source_action, 37);
    let player_entity_index = family12_session.state.entity_index;
    family12_session
        .set_entity_position(player_entity_index, source_position)
        .expect("qualified player-position input");
    let acquired = (0..4).find_map(|_| {
        family12_session.step_outer_turn(PlayerCommand::default(), 0);
        family12_session
            .dispatch_events()
            .iter()
            .find_map(|event| match event {
                Mc2DispatchEvent::SpellAcquisition {
                    family: 12,
                    source_slot: 38,
                    result: Some(outcome),
                    ..
                } => Some(*outcome),
                _ => None,
            })
    });
    let outcome = acquired.expect("ordinary family-12 source acquisition");
    assert_eq!(outcome.family, 12);
    assert_eq!(outcome.source_slot, 38);
    assert_eq!(outcome.holder_action, 36);
    assert_eq!(outcome.replacement_action, None);
    assert_eq!(family12_session.shared_spells().pickups()[0].action, 36);
    assert!(family12_session.world_objects().spell_replacements().is_empty());
    assert_eq!(
        persistent_spell_sources(&family12_session),
        baseline_persistent_sources
    );
    assert_ne!(
        family12_session.campaign_state_hash(),
        baseline_campaign_hash
    );
    assert_ne!(
        family12_session.shared_spells().reset_hash(),
        baseline_shared_hash
    );
    assert_ne!(
        family12_session.world_objects().reset_hash(),
        baseline_economy_hash
    );

    family12_session.reset();
    assert_eq!(
        family12_session.campaign_state_hash(),
        baseline_campaign_hash
    );
    assert_eq!(
        family12_session.shared_spells().reset_hash(),
        baseline_shared_hash
    );
    assert_eq!(
        family12_session.world_objects().reset_hash(),
        baseline_economy_hash
    );
    assert_eq!(family12_session.shared_spells().pickups()[0].action, 37);
    assert!(family12_session.world_objects().spell_replacements().is_empty());
    assert!(persistent_spell_sources(&family12_session).is_empty());
}

#[test]
fn level_one_v2_rejects_level_two_extra_members() {
    let (package, closure) = fixture_paths();
    let temp = TempPackage::copy_from(&package, &closure);
    let l2 = level_two_fixture_path();
    fs::copy(
        l2.join("feature-start.bin"),
        temp.package.join("feature-start.bin"),
    )
    .unwrap();
    let manifest_path = temp.package.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let l2_manifest: Value =
        serde_json::from_slice(&fs::read(l2.join("manifest.json")).unwrap()).unwrap();
    manifest["files"]["feature-start.bin"] = l2_manifest["files"]["feature-start.bin"].clone();
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let error = NativeWorld::load(&temp.package, &temp.closure).unwrap_err();
    assert!(error.to_string().contains("exact typed package member set"));
}

#[test]
fn native_world_delegates_exact_mc2_terrain_queries() {
    let (package, closure) = fixture_paths();
    let world = NativeWorld::load(package, closure).expect("validated package M");
    for position in [
        Position { x: 0, y: 0, z: 0 },
        Position {
            x: 19_840,
            y: 56_960,
            z: 5_024,
        },
        Position {
            x: 0xffff,
            y: 0xffff,
            z: -1,
        },
        Position {
            x: 0x7f55,
            y: 0x80aa,
            z: 1_234,
        },
    ] {
        assert_eq!(
            world.ground_height(position),
            world.terrain.ground_height(position)
        );
        assert_eq!(
            world.material_mask(position),
            world.terrain.material_mask(position)
        );
    }
}

#[test]
fn level_two_possession_holder_dispatch_phase_advances_once_and_replays_after_reset() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Possession holder session");
    session.select_campaign_entry_stage();

    let holder = |session: &Mc2Simulation| {
        session
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|candidate| {
                candidate.index == 116
                    && candidate.active
                    && candidate.class == 15
                    && candidate.model == POSSESSION_SPELL_FAMILY
                    && candidate.action == POSSESSION_SPELL_FAMILY.saturating_mul(3)
            })
            .cloned()
            .expect("ordinary local Possession holder 116")
    };
    let baseline_holder = holder(&session);
    let baseline_hash = session.campaign_state_hash();
    let baseline_shared_hash = session.shared_spells().reset_hash();
    assert_eq!(baseline_holder.active_value, 0);
    assert_eq!(baseline_holder.record[66], baseline_holder.phase);

    // PlayerEvents arms the holder before its later source-slot 116
    // callback. The same ordinary pass therefore consumes W=3 -> 2 and
    // allocates the class-9/model-1 projectile before the phase epilogue.
    let request = PlayerCommand {
        opcode: 6,
        argument_1: 1,
        flags: 0x40,
        argument_6: 17,
        argument_8: (-23_i16).cast_unsigned(),
        ..PlayerCommand::default()
    };
    session.state.entity_fov = 29;
    // sub_69900 adds the parent's collision array fov, not its separate
    // orientation fov. Set the source field to the same fixture value.
    let parent_slot = session.state.entity_index;
    session.session.state.live.arena.entities[usize::from(parent_slot)].record[92..94]
        .copy_from_slice(&29_i16.to_le_bytes());
    let mut expected_launch = session.state.position;
    crate::move_entity(
        &mut expected_launch,
        session.state.yaw.wrapping_sub(512),
        0,
        256,
    );
    if session.canonical_terrain().ground_height(expected_launch) > expected_launch.z {
        expected_launch = session.state.position;
    }
    expected_launch.z = expected_launch.z.wrapping_add(session.state.entity_fov);
    let mut expected_axis_position = session.state.position;
    crate::move_entity(
        &mut expected_axis_position,
        session.state.yaw.wrapping_add(17),
        session.state.display_pitch.wrapping_sub(23),
        10_240,
    );
    let mut expected_first_callback_position = expected_launch;
    crate::move_entity(
        &mut expected_first_callback_position,
        session.state.yaw.wrapping_add(17),
        session.state.display_pitch.wrapping_sub(23),
        384_i16.wrapping_add(session.state.actual_speed),
    );
    let ground_height = session
        .canonical_terrain()
        .ground_height(expected_first_callback_position);
    if ground_height > expected_first_callback_position.z {
        expected_first_callback_position.z = ground_height;
    }
    if let Some(cave_limit) = session
        .canonical_terrain()
        .ceiling_height(expected_first_callback_position)
        .map(|height| height.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT))
        && cave_limit < expected_first_callback_position.z
    {
        expected_first_callback_position.z = cave_limit;
    }
    session.step_outer_turn(request, 0);
    let armed_holder = holder(&session);
    assert_eq!(
        armed_holder.active_value, 2,
        "same-pass player111 -> Possession116 consumes W=3 to W=2"
    );
    assert_eq!(
        armed_holder.phase,
        baseline_holder.phase.wrapping_add(1),
        "same-pass holder callback advances byte_0x3E exactly once"
    );
    assert_eq!(armed_holder.record[66], armed_holder.phase);
    assert_eq!(armed_holder.activation_value, 3);
    let first_projectile = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.active)
        .copied()
        .expect("same-pass Possession callback allocates one live projectile");
    assert_eq!(
        first_projectile.position, expected_first_callback_position,
        "the production selected request applies sub_68E50 hand displacement, strict terrain rollback, parent FOV, then the first model-1 callback"
    );
    assert_eq!(
        (first_projectile.yaw, first_projectile.pitch),
        (
            session.state.yaw.wrapping_add(17) & 0x07ff,
            session.state.display_pitch.wrapping_sub(23) & 0x07ff,
        ),
        "the production flyer carries the player's wrapping A4 yaw/pitch sums"
    );
    assert_eq!(
        first_projectile.axis_position, expected_axis_position,
        "the persistent model-1 axis projects 10240 units from the raw parent position"
    );
    assert_ne!(session.shared_spells().reset_hash(), baseline_shared_hash);

    // The following ordinary source pass consumes W=2 -> 1. It is
    // nonfresh, so it must not allocate a second projectile.
    session.step_outer_turn(PlayerCommand::default(), 0);
    let second_pass_holder = holder(&session);
    assert_eq!(second_pass_holder.active_value, 1);
    assert_eq!(
        second_pass_holder.phase,
        armed_holder.phase.wrapping_add(1),
        "the following holder callback advances exactly one additional phase"
    );
    assert_eq!(second_pass_holder.record[66], second_pass_holder.phase);
    let second_projectile = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.active)
        .copied()
        .expect("the first Possession projectile remains live");
    assert_eq!(
        second_projectile.source_entity_index, first_projectile.source_entity_index,
        "nonfresh W=2 callback does not allocate another projectile"
    );
    let stepped_hash = session.campaign_state_hash();
    let stepped_shared_hash = session.shared_spells().reset_hash();
    assert_ne!(stepped_hash, baseline_hash);

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(session.shared_spells().reset_hash(), baseline_shared_hash);
    assert_eq!(holder(&session), baseline_holder);

    session.state.entity_fov = 29;
    session.session.state.live.arena.entities[usize::from(parent_slot)].record[92..94]
        .copy_from_slice(&29_i16.to_le_bytes());
    session.step_outer_turn(request, 0);
    assert_eq!(holder(&session), armed_holder);
    assert_eq!(
        session
            .world_objects()
            .possession_projectiles()
            .iter()
            .find(|projectile| projectile.active)
            .map(|projectile| projectile.source_entity_index),
        Some(first_projectile.source_entity_index)
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.campaign_state_hash(), stepped_hash);
    assert_eq!(session.shared_spells().reset_hash(), stepped_shared_hash);
    assert_eq!(holder(&session), second_pass_holder);

    // The source field is a byte, so the dispatcher uses byte wrapping
    // rather than saturating after every ordinary callback.  The first
    // two assertions above exclude skipped/double callbacks; this full
    // byte orbit pins the wrapping rule without a test-only phase setter.
    session.reset();
    for _ in 0..=u8::MAX {
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let wrapped_holder = holder(&session);
    assert_eq!(wrapped_holder.phase, baseline_holder.phase);
    assert_eq!(wrapped_holder.record[66], baseline_holder.phase);
}
