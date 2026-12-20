#[test]
fn live_owner_house_drives_distance_loop_31_and_stops_when_listener_leaves() {
    use crate::campaign::journal::CampaignEffect;
    let mut session = level_two_campaign_session();
    for _ in 0..3 {
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let house = session.ordinary().houses().iter().find(|house|
        house.active && house.action == crate::house::HOUSE_LIVE_ACTION
            && house.parameter.produces_villagers()).copied()
        .expect("real installed Level 2 live BLDGPRM emitter");
    let player = session.state.entity_index;
    session.set_entity_position(player, house.position).unwrap();
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    session.state.ambient_loop_31_distance = 2048;
    let mut historical = session.clone();
    historical.set_replay_legacy_building_audio(true);
    let old_cursor = historical.effect_journal().records().len();
    for _ in 0..3 { historical.step_outer_turn(PlayerCommand::default(), 0); }
    assert!(!historical.effect_journal().records()[old_cursor..].iter().any(|record| matches!(record.effect,
        CampaignEffect::Flight(FlightEvent::PrepareSound { sound_id: 31, .. }))),
        "historical prefix keeps the old missing building producer");
    historical.set_replay_legacy_building_audio(false);
    let resumed_cursor = historical.effect_journal().records().len();
    for _ in 0..3 { historical.step_outer_turn(PlayerCommand::default(), 0); }
    assert!(historical.effect_journal().records()[resumed_cursor..].iter().any(|record| matches!(record.effect,
        CampaignEffect::Flight(FlightEvent::PrepareSound { sound_id: 31, .. }))),
        "the producer starts at the resumed boundary");
    let cursor = session.effect_journal().records().len();
    for _ in 0..3 { session.step_outer_turn(PlayerCommand::default(), 0); }
    assert!(session.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::House { source_slot, .. } if *source_slot == house.entity_index)));
    assert!(session.effect_journal().records()[cursor..].iter().any(|record| matches!(record.effect,
        CampaignEffect::Flight(FlightEvent::PrepareSound { sound_id: 31, .. })) && record.audio.is_some()),
        "the real building callback must reach the prepared client loop");

    let far = (0..16_u16).flat_map(|x| (0..16_u16).map(move |y| Position {
        x: x << 12, y: y << 12, z: house.position.z,
    })).find(|position| session.ordinary().houses().iter().filter(|row|
        row.active && row.action == crate::house::HOUSE_LIVE_ACTION && row.parameter.produces_villagers())
        .all(|row| crate::distance_3d_wrapped(row.position, *position) >= 1536))
        .expect("a point away from every live building emitter");
    session.set_entity_position(player, far).unwrap();
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    let cursor = session.effect_journal().records().len();
    for _ in 0..3 { session.step_outer_turn(PlayerCommand::default(), 0); }
    assert!(session.effect_journal().records()[cursor..].iter().any(|record| matches!(record.effect,
        CampaignEffect::Flight(FlightEvent::EndLoop { sound_id: 31, .. }))),
        "leaving all actual building emitters ends the client loop");
}

#[test]
fn malak_actual_waypoints_house_descendants_absences_and_ordinary_exit() {
    use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
    use crate::campaign::source_arena::{CreatureRootOrigin, SourceEntityHandle};
    use crate::game_session::{GameCompletionStatus, GameSession};
    use crate::level_definition::{CreatureKind, ObjectiveCondition, TilePosition};
    use crate::native_world::{Mc2DispatchEvent, area_damage};
    use crate::native_world::player_lifecycle_tests::{
        RivalTestGame, rival_test_sim as sim, rival_test_sim_mut as sim_mut,
        rival_test_step as step,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct Groups {
        counts: BTreeMap<u16, usize>,
        exit: Option<(SourceEntityHandle, Position)>,
        portal: Option<SourceEntityHandle>,
    }
    fn visit(game: &mut RivalTestGame, groups: &mut Groups) {
        step(game);
        let state = sim(game);
        let house_published = |source_slot: u16, group: u16| state.dispatch_events().iter().any(|event|
            matches!(event, Mc2DispatchEvent::House { source_slot: house_slot, events, .. }
                if *house_slot == source_slot && events.iter().any(|event| matches!(event,
                    crate::house::HouseStepEvent::RemoveFootprint { entity_index, building_index: 53, xtype, .. }
                        if *entity_index == source_slot && u16::from(*xtype) == group))));
        for event in state.dispatch_events() {
            let Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group, authored_indices, .. } = event else { continue };
            match *group {
                2 if authored_indices.contains(&234) => {
                    assert_eq!(*source_slot, 105);
                    assert!([179, 180, 181, 234, 237, 238, 239, 240].into_iter().all(|row| authored_indices.contains(&row)));
                }
                9 if authored_indices.contains(&52) => {
                    assert_eq!(*source_slot, 136);
                    assert_eq!(authored_indices.len(), 35);
                }
                6 if authored_indices.contains(&342) => {
                    assert!(authored_indices.contains(&343));
                    assert!(house_published(*source_slot, *group), "group{group} source{source_slot} must be the actual BUILD53 removal: {:?}", state.dispatch_events());
                }
                18 if authored_indices.contains(&501) => {
                    assert!(house_published(*source_slot, *group), "group{group} source{source_slot} must be the actual BUILD53 removal: {:?}", state.dispatch_events());
                }
                19 | 20 | 21 => {
                    assert!(house_published(*source_slot, *group), "group{group} source{source_slot} must be the actual BUILD53 removal: {:?}", state.dispatch_events());
                    if *group == 21 { assert!([345, 346, 347, 348].into_iter().all(|row| authored_indices.contains(&row))); }
                }
                7 if authored_indices.contains(&297) => {
                    assert_eq!(*source_slot, 118);
                    assert_eq!(authored_indices.len(), 60);
                }
                10 if authored_indices.contains(&281) => {
                    assert_eq!(*source_slot, 137);
                    assert_eq!(authored_indices.as_ref(), [280, 281]);
                    let trigger = state.world_objects().authored_switch_producers().iter()
                        .find(|row| row.authored_index == 281 && (row.model, row.action) == (12, 12))
                        .expect("actual Malak exit281");
                    let portal = state.world_objects().authored_class14().iter()
                        .find(|row| row.authored_index == 280 && row.model == 3)
                        .expect("actual Malak portal280");
                    groups.exit = Some((state.source_arena().handle(trigger.source_entity_index).unwrap(), trigger.position));
                    groups.portal = Some(state.source_arena().handle(portal.source_entity_index).unwrap());
                }
                _ => continue,
            }
            *groups.counts.entry(*group).or_default() += 1;
        }
    }
    fn place(game: &mut RivalTestGame, player: u16, x: u16, y: u16) {
        let mut position = Position { x, y, z: 0 };
        let terrain = sim(game).canonical_terrain();
        let floor = terrain.ground_height(position);
        let ceiling = terrain.ceiling_height(position).expect("Malak cave ceiling");
        assert!(i32::from(ceiling) > i32::from(floor), "open cave at {x},{y}");
        position.z = ((i32::from(floor) + i32::from(ceiling)) / 2) as i16;
        sim_mut(game).set_entity_position(player, position).unwrap();
    }
    fn selected_contact(game: &mut RivalTestGame, player: u16, handle: SourceEntityHandle) {
        assert_eq!(sim(game).source_arena().handle(handle.source_slot), Some(handle));
        area_damage::contact(sim_mut(game).source_arena_mut(), None, handle.source_slot, u16::MAX, player).unwrap();
    }
    fn authored_root(game: &RivalTestGame, kind: CreatureKind, authored: u16) -> SourceEntityHandle {
        sim(game).creature_runtime_census().roots_of_kind(kind)
            .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: authored }))
            .unwrap_or_else(|| panic!("actual living {kind:?} authored{authored}"))
            .handle
    }
    fn count(groups: &Groups, group: u16) -> usize { groups.counts.get(&group).copied().unwrap_or(0) }

    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let package = std::env::var_os("MC_LEVEL24_PACKAGE").map(PathBuf::from)
        .unwrap_or_else(|| generated.join("ribbon-20261104-integration/current-owner-package/level24"));
    let cache = std::env::var_os("MC_LEVEL24_OWNER_CACHE").map(PathBuf::from)
        .unwrap_or_else(|| crate::campaign::test_fixtures::installed_owner_cache(23));
    let definition = load_mc2_campaign(&package, &crate::game_definition::default_catalog().unwrap()).unwrap();
    let goals = definition.level_definition().unwrap().objectives();
    assert_eq!(goals.len(), 5);
    assert_eq!(goals[0].condition(), ObjectiveCondition::ReachLocation(TilePosition { x: 81, y: 47 }));
    assert_eq!(goals[1].condition(), ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature18));
    assert_eq!(goals[2].condition(), ObjectiveCondition::ReachLocation(TilePosition { x: 11, y: 47 }));
    assert_eq!(goals[3].condition(), ObjectiveCondition::NoStandingBuildings);
    assert_eq!(goals[4].condition(), ObjectiveCondition::NoLivingCreatures(CreatureKind::Cymmerian));
    let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition), 2224,
        Mc2CampaignInputs::with_owner_cache(&package, &cache)).unwrap();
    let player = sim(&game).state.entity_index;
    let retreat = sim(&game).state.position;
    let owner = usize::from(sim(&game).state.player_color_index);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [1; 5]);
    let mut groups = Groups::default();
    // A later waypoint cannot bypass the current source objective.
    place(&mut game, player, 11 << 8, 47 << 8);
    visit(&mut game, &mut groups);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [1; 5]);
    assert_eq!(count(&groups, 2), 0);
    // Row178's nine-tile entry area precedes the objective's three-tile
    // reach radius. Enter that actual area first so its Sentinel population
    // is present when the selected absence objective is evaluated.
    place(&mut game, player, 87 << 8, 47 << 8);
    for _ in 0..128 {
        visit(&mut game, &mut groups);
        if count(&groups, 2) == 1 { break; }
    }
    assert_eq!(count(&groups, 2), 1);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [1, 1]);
    let sentinels = [179, 180, 181, 234, 237, 238, 239, 240]
        .map(|row| authored_root(&game, CreatureKind::Creature18, row));
    place(&mut game, player, 81 << 8, 47 << 8);
    for _ in 0..128 {
        visit(&mut game, &mut groups);
        if sim(&game).runtime().objectives[owner].stage_selectors[0] == 2 { break; }
    }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..2], [2, 1]);
    sim_mut(&mut game).set_entity_position(player, retreat).unwrap();
    let held = sentinels[3];
    for handle in sentinels.iter().copied().filter(|handle| *handle != held) {
        selected_contact(&mut game, player, handle);
    }
    for _ in 0..256 {
        visit(&mut game, &mut groups);
        assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[1], 1,
            "one actual living Sentinel blocks model18 absence");
        if sentinels.iter().filter(|handle| **handle != held)
            .all(|handle| sim(&game).source_arena().resolve(*handle).is_none()) { break; }
    }
    assert!(sentinels.iter().filter(|handle| **handle != held)
        .all(|handle| sim(&game).source_arena().resolve(*handle).is_none()));
    assert!(sim(&game).creature_identity_for_source_slot(held.source_slot)
        .is_some_and(|row| row.handle == held && row.living));
    selected_contact(&mut game, player, held);
    for _ in 0..256 {
        visit(&mut game, &mut groups);
        if count(&groups, 9) == 1 && sim(&game).source_arena().resolve(held).is_none() { break; }
    }
    assert_eq!(count(&groups, 9), 1);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..3], [2, 2, 1]);
    assert!(sim(&game).source_arena().resolve(held).is_none());

    place(&mut game, player, 11 << 8, 47 << 8);
    for _ in 0..128 {
        visit(&mut game, &mut groups);
        if sim(&game).runtime().objectives[owner].stage_selectors[2] == 2 { break; }
    }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..4], [2, 2, 2, 1]);
    // Return only the player to its original package spawn between contacts.
    sim_mut(&mut game).set_entity_position(player, retreat).unwrap();
    let initial = sim(&game).campaign_building_objective_targets(3);
    assert_eq!(initial.len(), 2, "the two original BUILD53 Houses");
    let held_position = initial[0].1;
    let mut struck_houses = BTreeSet::new();
    let mut house_births = BTreeSet::new();
    for leave_one in [true, false] {
        for _ in 0..768 {
            let targets = sim(&game).campaign_building_objective_targets(3);
            for (slot, position) in targets.iter().copied() {
                let house = sim(&game).ordinary().houses().iter().find(|row|
                    row.active && row.entity_index == slot && row.building_index == 53).copied();
                if let Some(house) = house {
                    let handle = sim(&game).source_arena().handle(slot).unwrap();
                    house_births.insert((handle.source_slot, handle.generation, house.xtype));
                    if leave_one && (position.x, position.y) == (held_position.x, held_position.y) { continue; }
                    if house.action == 52 && struck_houses.insert((handle.source_slot, handle.generation)) {
                        assert!(sim_mut(&mut game).session.state.live.ordinary.houses.submit_source_damage(slot, u16::MAX, player));
                    }
                }
            }
            if leave_one && !targets.is_empty() && targets.iter().all(|(_, position)|
                (position.x, position.y) == (held_position.x, held_position.y)) { break; }
            if !leave_one && count(&groups, 7) == 1 { break; }
            visit(&mut game, &mut groups);
            if leave_one { assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[3], 1); }
        }
        if leave_one {
            let remaining = sim(&game).campaign_building_objective_targets(3);
            assert!(!remaining.is_empty() && remaining.iter().all(|(_, position)|
                (position.x, position.y) == (held_position.x, held_position.y)));
            assert_eq!(count(&groups, 7), 0);
        }
    }
    assert!([6, 18, 19, 20, 21].into_iter().all(|group| count(&groups, group) == 1),
        "actual House xtype groups and descendant groups each publish once: {:?}", groups.counts);
    assert!([6, 18, 19, 20, 21].into_iter().all(|xtype| house_births.iter().any(|row| row.2 == xtype)),
        "both original Houses and all three source-produced descendants were observed: {house_births:?}");
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [2, 2, 2, 2, 1]);
    assert_eq!(count(&groups, 7), 1);
    let cymmerian = authored_root(&game, CreatureKind::Cymmerian, 297);
    let initial_roots = sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Cymmerian)
        .filter(|row| row.living && matches!(row.origin, CreatureRootOrigin::AuthoredRecord { .. })).count();
    assert_eq!(initial_roots, 52, "all actual group7 Cymmerians materialize");
    let mut seen = BTreeSet::new();
    let mut struck = BTreeSet::new();
    let mut split_seen = false;
    for leave_one in [true, false] {
        for _ in 0..1024 {
            for row in sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Cymmerian) {
                split_seen |= matches!(row.origin, CreatureRootOrigin::CreatureConversion { .. });
                seen.insert((row.handle.source_slot, row.handle.generation));
            }
            let targets = sim(&game).entities().iter().filter(|row| row.active && row.class == 5 && row.model == 25
                && row.life >= 0 && (row.action != 200 || row.record_bytes()[74] >= 3))
                .map(|row| sim(&game).source_arena().handle(row.index).unwrap()).collect::<Vec<_>>();
            for handle in targets {
                if leave_one && handle == cymmerian { continue; }
                if struck.insert((handle.source_slot, handle.generation)) { selected_contact(&mut game, player, handle); }
            }
            visit(&mut game, &mut groups);
            if leave_one {
                assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[4], 1);
                let living = sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Cymmerian)
                    .filter(|row| row.living).map(|row| row.handle).collect::<Vec<_>>();
                if living == [cymmerian] && seen.iter().all(|&(slot, generation)| {
                    let handle = SourceEntityHandle { source_slot: slot, generation };
                    handle == cymmerian || sim(&game).source_arena().resolve(handle).is_none()
                }) { break; }
            } else if count(&groups, 10) == 1 && seen.iter().all(|&(slot, generation)|
                sim(&game).source_arena().resolve(SourceEntityHandle { source_slot: slot, generation }).is_none()) { break; }
        }
        if leave_one {
            assert!(sim(&game).creature_identity_for_source_slot(cymmerian.source_slot)
                .is_some_and(|row| row.handle == cymmerian && row.living));
            assert!(sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Cymmerian)
                .filter(|row| row.living).all(|row| row.handle == cymmerian));
            assert!(seen.iter().all(|&(slot, generation)| {
                let handle = SourceEntityHandle { source_slot: slot, generation };
                handle == cymmerian || sim(&game).source_arena().resolve(handle).is_none()
            }));
            assert_eq!(count(&groups, 10), 0);
        }
    }
    assert!(split_seen, "large actual Cymmerians produced real descendants");
    assert!(seen.iter().all(|&(slot, generation)|
        sim(&game).source_arena().resolve(SourceEntityHandle { source_slot: slot, generation }).is_none()));
    assert!(house_births.iter().all(|&(slot, generation, _)|
        sim(&game).source_arena().resolve(SourceEntityHandle { source_slot: slot, generation }).is_none()),
        "original and descendant BUILD53 House generations reclaim naturally");
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [2; 5]);
    assert_eq!(sim(&game).runtime().objectives[owner].is_level_end, 1);
    assert_eq!(count(&groups, 10), 1);
    let (trigger, position) = groups.exit.expect("actual exit281");
    let portal = groups.portal.expect("actual portal280");
    let exit = sim(&game).level_exit_sequence();
    if !exit.active && !exit.complete {
        assert!(sim(&game).source_arena().resolve(trigger).is_some());
        sim_mut(&mut game).set_entity_position(player, position).unwrap();
    }
    for _ in 0..700 {
        if matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }) { break; }
        visit(&mut game, &mut groups);
    }
    assert!(matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }));
    let exit = sim(&game).level_exit_sequence();
    assert_eq!((exit.trigger_entity_index, exit.portal_entity_index), (trigger.source_slot, portal.source_slot));
    assert_eq!(sim(&game).source_exit_result_byte(), 0x0a);
}

#[test]
fn darklava_actual_house_chains_creatures_and_ordinary_exit() {
    use crate::campaign::backend::{Mc2CampaignAdapter, Mc2CampaignInputs, load_mc2_campaign};
    use crate::campaign::source_arena::{CreatureRootOrigin, SourceEntityHandle};
    use crate::game_session::{GameCompletionStatus, GameSession};
    use crate::level_definition::{CreatureKind, ObjectiveCondition};
    use crate::native_world::{Mc2DispatchEvent, RuntimeRelation, area_damage};
    use crate::native_world::player_lifecycle_tests::{
        RivalTestGame, rival_test_sim as sim, rival_test_sim_mut as sim_mut,
        rival_test_step as step,
    };
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct Groups {
        counts: [usize; 4],
        house_producer: Option<u16>,
        trigger: Option<(u16, Position)>,
        portal: Option<u16>,
    }
    fn visit(game: &mut RivalTestGame, groups: &mut Groups) {
        step(game);
        let state = sim(game);
        for event in state.dispatch_events() {
            let Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group, authored_indices, .. } = event else { continue };
            let expected = match *group {
                7 if authored_indices.contains(&335) => Some((0, 45)),
                11 if authored_indices.contains(&338) => Some((1, 34)),
                23 if authored_indices.contains(&404) => Some((2, 32)),
                24 if authored_indices.contains(&412) => Some((3, 4)),
                _ => None,
            };
            let Some((index, model)) = expected else { continue };
            groups.counts[index] += 1;
            let producer = &state.entities()[usize::from(*source_slot)];
            if *group == 7 {
                assert_eq!((producer.class, producer.model), (10, 45));
                assert!(state.ordinary().houses().iter().any(|house| house.entity_index == *source_slot
                    && house.building_index == 28 && house.xtype == 7),
                    "final House304 form publishes group7 from its real xtype");
                groups.house_producer = Some(*source_slot);
            } else if *group == 11 {
                let switch = state.world_objects().authored_switch_producers().iter()
                    .find(|row| row.source_entity_index == *source_slot && row.authored_index == 336)
                    .expect("actual group7 countdown switch336");
                assert_eq!((switch.source_class, switch.model, switch.action, switch.stage_tag),
                    (11, 34, 34, 11));
            } else {
                assert_eq!((producer.class, producer.model, producer.source_id), (11, model, *group));
            }
            if *group == 23 {
                assert_eq!(producer.level_gate, 3);
                assert!([91, 93, 95, 98, 100, 102, 105, 402, 403, 404, 405, 406, 407, 408, 409, 410, 468, 469, 470, 524]
                    .into_iter().all(|row| authored_indices.contains(&row)), "complete actual group23");
            }
            if *group == 24 {
                assert!(authored_indices.contains(&413));
                let trigger = state.world_objects().authored_switch_producers().iter()
                    .find(|row| row.authored_index == 412 && (row.model, row.action) == (12, 12))
                    .expect("actual group24 exit412");
                let portal = state.world_objects().authored_class14().iter()
                    .find(|row| row.authored_index == 413 && row.model == 3)
                    .expect("actual group24 portal413");
                groups.trigger = Some((trigger.source_entity_index, trigger.position));
                groups.portal = Some(portal.source_entity_index);
            }
        }
    }
    fn target(game: &RivalTestGame, authored: u16) -> SourceEntityHandle {
        sim(game).creature_runtime_census().roots_of_kind(CreatureKind::Creature18)
            .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: authored }))
            .unwrap_or_else(|| panic!("actual living model18 authored{authored}"))
            .handle
    }
    fn contact(game: &mut RivalTestGame, player: u16, handle: SourceEntityHandle) {
        assert_eq!(sim(game).source_arena().handle(handle.source_slot), Some(handle));
        area_damage::contact(sim_mut(game).source_arena_mut(), None, handle.source_slot, u16::MAX, player).unwrap();
    }

    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let package = std::env::var_os("MC_LEVEL16_PACKAGE").map(PathBuf::from)
        .unwrap_or_else(|| generated.join("darklava-source-closure-20261114/level16"));
    let cache = std::env::var_os("MC_LEVEL16_OWNER_CACHE").map(PathBuf::from)
        .unwrap_or_else(|| crate::campaign::test_fixtures::installed_owner_cache(15));
    let definition = load_mc2_campaign(&package, &crate::game_definition::default_catalog().unwrap()).unwrap();
    let objectives = definition.level_definition().unwrap().objectives();
    assert_eq!(objectives.len(), 5);
    assert!(matches!(objectives[0].condition(), ObjectiveCondition::TargetDeathWithoutFont(_)));
    assert!(matches!(objectives[1].condition(), ObjectiveCondition::TargetDeath(_)));
    assert!(matches!(objectives[2].condition(), ObjectiveCondition::TargetDeath(_)));
    assert_eq!(objectives[3].condition(), ObjectiveCondition::NoStandingBuildings);
    assert_eq!(objectives[4].condition(), ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature24));
    let mut game = GameSession::open(&Mc2CampaignAdapter, std::sync::Arc::new(definition), 2216,
        Mc2CampaignInputs::with_owner_cache(&package, &cache)).unwrap();
    let player = sim(&game).state.entity_index;
    let owner = usize::from(sim(&game).state.player_color_index);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [1; 5]);
    let mut groups = Groups::default();
    // Selected arrived damage follows actual target304 through each source
    // conversion; the type2 predicate reads the last dead form's font byte.
    let mut target_stages = Vec::new();
    let mut target_last_slot = None;
    let mut struck_houses = BTreeSet::new();
    for _ in 0..512 {
        if sim(&game).runtime().objectives[owner].stage_selectors[0] == 2 { break; }
        if let RuntimeRelation::LiveEntity(slot) = sim(&game).runtime().stages[0].relation {
            if let Some(house) = sim(&game).ordinary().houses().iter()
                .find(|row| row.active && row.action == 52 && row.entity_index == slot).copied()
            {
                let handle = sim(&game).source_arena().handle(slot).unwrap();
                if struck_houses.insert((handle.source_slot, handle.generation)) {
                    target_stages.push(house.building_index);
                    target_last_slot = Some(slot);
                    assert!(sim_mut(&mut game).session.state.live.ordinary.houses
                        .submit_source_damage(slot, u16::MAX, player));
                }
            }
        }
        visit(&mut game, &mut groups);
    }
    assert_eq!(target_stages, [23, 24, 28]);
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[0], 2);

    // Objective0 can observe negative life before the next action53 visit;
    // the actual final House xtype then publishes group7 before its hide tail.
    for _ in 0..128 { if groups.counts[0] != 0 { break; } visit(&mut game, &mut groups); }
    assert_eq!(groups.counts[0], 1, "final House304 form publishes group7");
    assert_eq!(groups.house_producer, target_last_slot);
    let first = target(&game, 335);
    assert_eq!(sim(&game).runtime().stages[1].relation, RuntimeRelation::LiveEntity(first.source_slot));
    contact(&mut game, player, first);
    for _ in 0..256 { if groups.counts[1] != 0 { break; } visit(&mut game, &mut groups); }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[1], 2);
    assert_eq!(groups.counts[1], 1, "model18 absence countdown publishes group11");
    assert!(sim(&game).source_arena().resolve(first).is_none());
    let second = target(&game, 338);
    assert_eq!(sim(&game).runtime().stages[2].relation, RuntimeRelation::LiveEntity(second.source_slot));
    contact(&mut game, player, second);
    for _ in 0..256 {
        visit(&mut game, &mut groups);
        if sim(&game).runtime().objectives[owner].stage_selectors[2] == 2
            && sim(&game).source_arena().resolve(second).is_none() { break; }
    }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..4], [2, 2, 2, 1]);
    assert!(sim(&game).source_arena().resolve(second).is_none());

    // Only the five selected BUILD18 chains (18->21->54) participate in
    // kind9. Leave one actual standing chain as the negative control.
    let initial = sim(&game).campaign_building_objective_targets(3);
    assert_eq!(initial.len(), 5);
    let survivor_position = initial[0].1;
    for leave_one in [true, false] {
        for _ in 0..768 {
            let targets = sim(&game).campaign_building_objective_targets(3);
            if leave_one && !targets.is_empty() && targets.iter().all(|(_, position)|
                (position.x, position.y) == (survivor_position.x, survivor_position.y)) { break; }
            if !leave_one && groups.counts[2] == 1 { break; }
            for (slot, position) in targets {
                if leave_one && (position.x, position.y) == (survivor_position.x, survivor_position.y) { continue; }
                let house = sim(&game).ordinary().houses().iter().find(|row|
                    row.active && row.action == 52 && row.entity_index == slot).copied();
                if let Some(house) = house {
                    assert!([18, 21, 54].contains(&house.building_index));
                    let handle = sim(&game).source_arena().handle(slot).unwrap();
                    if struck_houses.insert((handle.source_slot, handle.generation)) {
                        assert!(sim_mut(&mut game).session.state.live.ordinary.houses
                            .submit_source_damage(slot, u16::MAX, player));
                    }
                }
            }
            visit(&mut game, &mut groups);
            if leave_one { assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[3], 1); }
        }
        if leave_one {
            let remaining = sim(&game).campaign_building_objective_targets(3);
            assert!(!remaining.is_empty() && remaining.iter().all(|(_, position)|
                (position.x, position.y) == (survivor_position.x, survivor_position.y)));
            assert_eq!(groups.counts[2], 0);
        }
    }
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [2, 2, 2, 2, 1]);
    assert_eq!(groups.counts[2], 1);
    let survivor = sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Creature24)
        .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 404 }))
        .expect("actual group23 model24 row404").handle;
    let mut seen = BTreeSet::new();
    let mut struck = BTreeSet::new();
    for leave_one in [true, false] {
        for _ in 0..768 {
            let roots = sim(&game).creature_runtime_census().roots_of_kind(CreatureKind::Creature24)
                .map(|row| (row.handle, row.living)).collect::<Vec<_>>();
            for (handle, living) in roots {
                seen.insert((handle.source_slot, handle.generation));
                if living && (!leave_one || handle != survivor)
                    && struck.insert((handle.source_slot, handle.generation)) { contact(&mut game, player, handle); }
            }
            visit(&mut game, &mut groups);
            if leave_one {
                assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[4], 1);
                if seen.iter().all(|&(slot, generation)| {
                    let handle = SourceEntityHandle { source_slot: slot, generation };
                    handle == survivor || sim(&game).source_arena().resolve(handle).is_none()
                }) { break; }
            } else if groups.counts[3] == 1 && seen.iter().all(|&(slot, generation)|
                sim(&game).source_arena().resolve(SourceEntityHandle { source_slot: slot, generation }).is_none()) { break; }
        }
        if leave_one {
            assert!(sim(&game).creature_identity_for_source_slot(survivor.source_slot)
                .is_some_and(|row| row.handle == survivor && row.living));
            assert!(seen.iter().all(|&(slot, generation)| {
                let handle = SourceEntityHandle { source_slot: slot, generation };
                handle == survivor || sim(&game).source_arena().resolve(handle).is_none()
            }));
            assert_eq!(groups.counts[3], 0, "one living model24 blocks exit production");
        }
    }
    assert!(seen.iter().all(|&(slot, generation)|
        sim(&game).source_arena().resolve(SourceEntityHandle { source_slot: slot, generation }).is_none()));
    assert_eq!(sim(&game).runtime().objectives[owner].stage_selectors[..5], [2; 5]);
    assert_eq!(groups.counts, [1; 4]);
    let (trigger, position) = groups.trigger.expect("actual exit412");
    let portal = groups.portal.expect("actual portal413");
    let exit = sim(&game).level_exit_sequence();
    if !exit.active && !exit.complete { sim_mut(&mut game).set_entity_position(player, position).unwrap(); }
    for _ in 0..700 {
        if matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }) { break; }
        visit(&mut game, &mut groups);
    }
    assert!(matches!(game.completion_status(game.identity().guard()).unwrap().value, GameCompletionStatus::Completed { .. }));
    let exit = sim(&game).level_exit_sequence();
    assert_eq!((exit.trigger_entity_index, exit.portal_entity_index), (trigger, portal));
    assert_eq!(sim(&game).source_exit_result_byte(), 0x0a);
}

#[test]
fn level11_tropolos_reach_house_chain_creatures_and_exit() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::campaign::schedule::ScheduleReceipt;
    use crate::campaign::source_arena::SourceEntityHandle;
    use crate::combat::area::{AreaDamage, Shape};
    use crate::native_world::{Mc2DispatchEvent, area_damage};

    fn tick(session: &mut crate::native_world::Mc2Simulation,
            groups: &mut Vec<(u16, Vec<u16>, Option<SourceEntityHandle>)>,
            house_deaths: &mut Vec<(u16, u16)>) {
        session.step_outer_turn(PlayerCommand::default(), 0);
        for event in session.dispatch_events() {
            match event {
                Mc2DispatchEvent::Error { .. } => panic!("Tropolos dispatch: {event:?}"),
                Mc2DispatchEvent::AuthoredGroupActivated { group, source_slot, authored_indices, .. } => {
                    let volcano = if *group == 51 {
                        assert_eq!(authored_indices.as_ref(), [356, 357, 358, 359]);
                        let live = &session.session.state.live;
                        assert!([356, 357, 358, 359].iter().all(|row|
                            !live.activation.consumed.contains(row)),
                            "sub_6F0B0 publishes with sub_4A1E0's non-consuming flag");
                        assert!(session.entities().iter().all(|row|
                            !row.active || (row.class, row.model) != (10, 8)),
                            "enabled sub_4E750 returns null for all three model8 rows");
                        let row = session.entities().iter().find(|row| row.active
                            && (row.class, row.model, row.action) == (10, 9, 9)
                            && (row.position.x, row.position.y) == (131 * 256 + 128, 190 * 256 + 128))
                            .expect("the preceding group51 row356 constructs the real Volcano");
                        let visited = row.index > *source_slot;
                        let receipts = session.cf10_production_schedule_receipts();
                        assert_eq!(receipts.iter().any(|receipt| matches!(receipt,
                            ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == row.index)), visited);
                        assert_eq!(row.life, 17 - i32::from(visited));
                        Some(session.source_arena().handle(row.index).unwrap())
                    } else { None };
                    groups.push((*group, authored_indices.to_vec(), volcano));
                }
                Mc2DispatchEvent::House { source_slot, events, .. } => {
                    for event in events.iter() {
                        if let HouseStepEvent::DestructionStarted { attacker_entity_index, .. } = event {
                            house_deaths.push((*source_slot, *attacker_entity_index));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    fn complete_group(session: &crate::native_world::Mc2Simulation,
                      groups: &[(u16, Vec<u16>, Option<SourceEntityHandle>)], group: u16) -> bool {
        let expected = session.mission().authored_features().iter()
            .filter(|row| row.index != 0 && row.kind != 0 && row.activation_group == group as i16)
            .map(|row| row.index).collect::<Vec<_>>();
        !expected.is_empty() && groups.iter().any(|(id, rows, _)| *id == group && *rows == expected)
    }
    fn travel(session: &mut crate::native_world::Mc2Simulation, player: u16, x: u16, y: u16) {
        let position = Position { x: x * 256, y: y * 256, z: session.state.position.z };
        session.set_entity_position(player, position).unwrap();
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
    }
    fn strike(session: &mut crate::native_world::Mc2Simulation, player: u16,
              position: Position, vertical_offset: i16, selector: (u8, u8)) -> u16 {
        let request = AreaDamage { position,
            shape: Shape { half_width: 1, half_depth: 1, vertical_offset, half_height: 1 },
            owner: player, payload: 60_000, selector, mode: 0 };
        let live = &mut session.session.state.live;
        area_damage::apply(&mut live.arena,
            Some(area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)),
            Some((player, live.core.state.position)), request).unwrap()
    }

    let package = std::env::var_os("MC_LEVEL11_PACKAGE").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level11"));
    let mut session = CampaignSession::open(package, CampaignSelection::ordinary(11).unwrap())
        .expect("the whole Tropolos owner package opens").simulation().clone();
    let player = session.state.entity_index;
    let mut groups = Vec::new();
    let mut house_deaths = Vec::new();
    assert_eq!(session.runtime().stages[0].kind, 5);
    assert!(session.campaign_building_objective_targets(1).is_empty(),
        "the group1 Houses are not born at reset");
    travel(&mut session, player, 124, 140);
    for _ in 0..256 {
        tick(&mut session, &mut groups, &mut house_deaths);
        if session.runtime().objectives[0].stage_selectors[0] == 2
            && complete_group(&session, &groups, 1) { break; }
    }
    assert_eq!(session.runtime().objectives[0].stage_selectors[0], 2);
    assert!(complete_group(&session, &groups, 1),
        "the real row13 switch must produce every group1 House and creature: {groups:?}");
    let objective_id = session.session.definition.semantic_level().unwrap().objectives()[1].id();
    assert_eq!(session.session.definition.standing_building_chain(objective_id), Some(&[23, 24, 28][..]));
    let first_houses = session.campaign_building_objective_targets(1).into_iter()
        .map(|(slot, _)| session.source_arena().handle(slot).unwrap()).collect::<Vec<_>>();
    assert_eq!(first_houses.len(), 6, "all six source selector23 Houses are present");
    assert_eq!(session.runtime().objectives[0].stage_selectors[1], 1);
    travel(&mut session, player, 20, 20);

    // Destruction follows the source 23 -> 24 -> 28 constructor chain. Area
    // admission, typed House mailboxes, actor callbacks and other live actors
    // retain their real ordering; no building life or objective is staged.
    let mut observed_selectors = std::collections::BTreeSet::new();
    let mut player_house_hits = 0_u32;
    for _ in 0..1024 {
        let targets = session.campaign_building_objective_targets(1);
        for (slot, _) in targets {
            let Some(house) = session.ordinary().houses().iter()
                .find(|house| house.active && house.entity_index == slot).copied() else { continue; };
            observed_selectors.insert(house.building_index);
            if house.life >= 0 {
                player_house_hits += u32::from(strike(&mut session, player, house.position,
                    house.collision_vertical_offset, (10, 45)));
            }
        }
        if session.runtime().objectives[0].stage_selectors[1] == 2
            && session.campaign_building_objective_targets(1).is_empty() { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert_eq!(session.runtime().objectives[0].stage_selectors[1], 2,
        "the 16-frame source census must see the complete House chain absent");
    assert!(session.campaign_building_objective_targets(1).is_empty());
    assert_eq!(observed_selectors, [23, 24, 28].into_iter().collect(),
        "the real successor selectors must be exercised, not skipped");
    assert!(first_houses.iter().all(|handle| session.source_arena().resolve(*handle).is_none()));
    assert!(first_houses.iter().all(|handle| house_deaths.iter()
        .any(|(slot, _)| *slot == handle.source_slot)),
        "each original objective House has a real destruction receipt: {house_deaths:?}");
    assert!(player_house_hits > 0 || house_deaths.iter().any(|(_, owner)| *owner != 0),
        "source-admitted player or NPC damage accounts for the demolition");

    for _ in 0..256 {
        if complete_group(&session, &groups, 41) { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(complete_group(&session, &groups, 41),
        "the House objective must publish all 146 authored model21 rows: {groups:?}");
    assert_eq!(session.runtime().stages[2].relation, crate::native_world::RuntimeRelation::Scalar(21));
    assert_eq!(session.runtime().objectives[0].stage_selectors[2], 1);
    let mut struck_generations = Vec::new();
    for _ in 0..1024 {
        let roots = session.source_arena().rebuilt_class5_model_slots()[21].iter()
            .map(|slot| session.source_arena().handle(*slot).unwrap()).collect::<Vec<_>>();
        for handle in roots {
            if !struck_generations.contains(&handle) { struck_generations.push(handle); }
            let row = &session.entities()[usize::from(handle.source_slot)];
            let (position, offset) = (row.position, row.array_yaw());
            let hits = strike(&mut session, player, position, offset, (5, 21));
            let (damage, attacker) = area_damage::source_bounty(session.source_arena(), None,
                handle.source_slot).unwrap();
            assert!(hits > 0 && damage > 0 && attacker == player,
                "actual source admission must accept this model21 target {handle:?}");
        }
        if session.runtime().objectives[0].stage_selectors[2] == 2
            && struck_generations.iter().all(|handle| session.source_arena().resolve(*handle).is_none())
        { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(!struck_generations.is_empty());
    assert_eq!(session.runtime().objectives[0].stage_selectors[2], 2);
    assert!(struck_generations.iter().all(|handle| session.source_arena().resolve(*handle).is_none()),
        "the original struck model21 generations must naturally reclaim");
    for _ in 0..256 {
        if complete_group(&session, &groups, 42) { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(complete_group(&session, &groups, 42), "absence must produce authored spell row120");
    let pickup_slot = *session.shared_spells().authored_pickup_slots().get(&120)
        .expect("group42 publishes its real family22 pickup");
    let pickup_position = session.shared_spells().pickup(pickup_slot).unwrap().position;
    session.set_entity_position(player, pickup_position).unwrap();
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    let mut acquired = false;
    for _ in 0..64 {
        tick(&mut session, &mut groups, &mut house_deaths);
        acquired |= session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::SpellAcquisition { source_slot, family: 22, result: Some(_), .. }
                if *source_slot == pickup_slot));
        if acquired && session.runtime().objectives[0].stage_selectors[3] == 2 { break; }
    }
    assert!(acquired, "the group42 source pickup must be acquired by the player");
    assert_eq!(session.runtime().objectives[0].stage_selectors[3], 2,
        "the real final reach(121,117) completes through player placement");
    for _ in 0..256 {
        if session.campaign_exit_objective_target().is_some() { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(complete_group(&session, &groups, 43),
        "the source end switch must produce all portal and exit rows");
    // Row355 is the repeating model2 area-entry switch, not an exit gate.
    // Approach its real bounds from outside and let its own cadence publish
    // group51; the level objectives and switch state remain untouched.
    assert!(!complete_group(&session, &groups, 51));
    let entry = session.entities().iter().find(|row| row.active
        && (row.class, row.model, row.action, row.source_id) == (11, 2, 2, 51))
        .cloned().expect("authored row355 retains its live group51 entry switch");
    let outside = Position { x: entry.position.x.wrapping_add(8192),
        y: entry.position.y, z: session.state.position.z };
    session.set_entity_position(player, outside).unwrap();
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    for _ in 0..8 { tick(&mut session, &mut groups, &mut house_deaths); }
    assert!(!complete_group(&session, &groups, 51),
        "the source entry predicate stays false outside row355");
    session.set_entity_position(player, Position {
        z: session.state.position.z, ..entry.position
    }).unwrap();
    for _ in 0..16 {
        if complete_group(&session, &groups, 51) { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(complete_group(&session, &groups, 51),
        "the real source area-entry producer must execute group51");
    let volcano = groups.iter().find_map(|(group, _, handle)| (*group == 51).then_some(*handle).flatten())
        .expect("group51 retains its scheduled Volcano generation");
    let (exit_slot, exit_position) = session.campaign_exit_objective_target().expect("real group43 exit");
    assert!(session.world_objects().authored_switch_producers().iter().any(|source|
        source.source_entity_index == exit_slot && source.authored_index == 130));
    assert!(session.world_objects().authored_class14().iter().any(|source| source.authored_index == 59));
    session.set_entity_position(player, exit_position).unwrap();
    for _ in 0..16 {
        if session.level_exit_sequence().active { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(session.level_exit_sequence().active);
    for _ in 0..700 {
        if session.level_exit_sequence().complete { break; }
        tick(&mut session, &mut groups, &mut house_deaths);
    }
    assert!(session.level_exit_sequence().complete);
    assert!(session.source_arena().resolve(volcano).is_none(),
        "the real group51 Volcano reaches its source lifetime and reclaim");
    assert_eq!(session.level_exit_sequence().result_code, 10);
    assert_eq!(session.session.state.live.source_player_result.result_byte(), 0x0a);
}

#[test]
fn level_two_type_str_164_auxiliary_materializes_and_reset_replays() {
    let inspection =
        NativeWorld::inspect_level2(&level_two_fixture_path()).expect("qualified Level 2 package");
    let player = &inspection.players()[0];
    let auxiliary = player
        .type_str_164_auxiliary()
        .expect("Level 2 player carries the source Type_str_164 extension");
    assert_eq!(auxiliary.byte_0x154_340, 1);
    assert_eq!(auxiliary.dword_0x16D_365, 1_999);
    assert_ne!(auxiliary.byte_0x154_340, 0);
    assert_ne!(auxiliary.dword_0x16D_365, 0);
    assert_eq!(player.record_bytes().len(), PLAYER_LEVEL2_RECORD_BYTES);
    assert_eq!(player.banishment_state_0x006, Some(1));
    assert_eq!(
        inspection
            .players()
            .iter()
            .map(|row| row.record_bytes()[PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET])
            .collect::<Vec<_>>(),
        vec![1, 1, 0, 0, 0, 0, 0, 0]
    );
    for row in inspection.players() {
        assert_eq!(row.active_player_index, 31, "player slot {}", row.slot);
        assert_eq!(
            &row.record_bytes()[6..8],
            &31_i16.to_le_bytes(),
            "player slot {} compact ActPlayerIndex bytes",
            row.slot
        );
    }
    let mut encoded = Vec::with_capacity(TYPE_STR_164_AUXILIARY_BYTES);
    for value in auxiliary.word_0x26_38 {
        encoded.extend_from_slice(&value.to_le_bytes());
    }
    encoded.push(auxiliary.byte_0x154_340);
    encoded.extend_from_slice(&auxiliary.dword_0x16D_365.to_le_bytes());
    encoded.extend_from_slice(&auxiliary.word_0x1A2_418.to_le_bytes());
    for value in auxiliary.array_0x1FC_508 {
        encoded.extend_from_slice(&value.to_le_bytes());
    }
    encoded.extend_from_slice(&auxiliary.word_0x242_578.to_le_bytes());
    assert_eq!(encoded.len(), TYPE_STR_164_AUXILIARY_BYTES);
    assert_eq!(
        &player.record_bytes()[PLAYER_LEGACY_RECORD_BYTES..PLAYER_LEVEL2_V4_RECORD_BYTES],
        encoded.as_slice()
    );
    assert_eq!(
        player.record_bytes()[PLAYER_LEVEL2_BANISHMENT_STATE_OFFSET],
        player.banishment_state_0x006.expect("v5 state carrier")
    );

    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 session");
    let baseline_hash = session.campaign_state_hash();
    let baseline_record = session.shared_spells().players[0].record_bytes().to_vec();
    let baseline_auxiliary = session.shared_spells().players[0]
        .type_str_164_auxiliary()
        .copied();
    let baseline_banishment_state = session.players[0].banishment_state_0x006;
    session.fixture_shared_spells_mut().players[0].record[PLAYER_LEGACY_RECORD_BYTES] ^= 1;
    assert_ne!(session.campaign_state_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(
        session.shared_spells().players[0].record_bytes(),
        baseline_record
    );
    assert_eq!(
        session.shared_spells().players[0].type_str_164_auxiliary(),
        baseline_auxiliary.as_ref()
    );
    session.players[0].banishment_state_0x006 = Some(0);
    assert_ne!(session.campaign_state_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
    assert_eq!(
        session.players[0].banishment_state_0x006,
        baseline_banishment_state
    );
}

#[test]
fn campaign_player_hands_accept_independent_empty_selectors_and_reject_corrupt_values() {
    let original = fs::read(level_two_fixture_path().join("players.bin")).unwrap();
    for profile in [OwnerPackageProfile::Level2, OwnerPackageProfile::Campaign] {
        for (left, right) in [(-1_i16, 0_i16), (2, -1), (-1, -1), (0, 1)] {
            let mut bytes = original.clone();
            bytes[12 + 554..12 + 556].copy_from_slice(&left.to_le_bytes());
            bytes[12 + 556..12 + 558].copy_from_slice(&right.to_le_bytes());
            let players = parse_players(&bytes, profile, OwnerPackageSchema::V5).unwrap();
            assert_eq!(players[0].left_spell_slot_raw, left);
            assert_eq!(players[0].right_spell_slot_raw, right);
        }
        for invalid in [-2_i16, PLAYER_SPELL_COUNT_I16] {
            for offset in [554, 556] {
                let mut bytes = original.clone();
                bytes[12 + offset..12 + offset + 2].copy_from_slice(&invalid.to_le_bytes());
                assert!(parse_players(&bytes, profile, OwnerPackageSchema::V5).is_err());
            }
        }
    }
    let (package, _) = fixture_paths();
    let mut sealed = fs::read(package.join("players.bin")).unwrap();
    sealed[12 + 554..12 + 556].copy_from_slice(&(-1_i16).to_le_bytes());
    assert!(parse_players(&sealed, OwnerPackageProfile::Level1, OwnerPackageSchema::V2).is_err());
}

#[test]
fn level_two_type_str_164_rejects_malformed_record_and_descriptor_inputs() {
    let package = level_two_fixture_path();
    let original = fs::read(package.join("players.bin")).unwrap();

    let truncated = &original[..original.len() - 1];
    assert!(
        parse_players(
            truncated,
            OwnerPackageProfile::Level2,
            OwnerPackageSchema::V5
        )
        .is_err()
    );

    let mut wrong_version = original.clone();
    wrong_version[4..6].copy_from_slice(&2_u16.to_le_bytes());
    assert!(
        parse_players(
            &wrong_version,
            OwnerPackageProfile::Level2,
            OwnerPackageSchema::V5
        )
        .is_err()
    );

    let mut wrong_record_size = original.clone();
    wrong_record_size[6..8].copy_from_slice(&573_u16.to_le_bytes());
    assert!(
        parse_players(
            &wrong_record_size,
            OwnerPackageProfile::Level2,
            OwnerPackageSchema::V5
        )
        .is_err()
    );

    let temp = TempLevel2V4Package::copy_from(&package);
    let manifest_path = temp.package.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["record_layouts"]["player"]["type_str_164_auxiliary"]["record_bytes"] =
        json!(TYPE_STR_164_AUXILIARY_BYTES - 1);
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let error = NativeWorld::inspect_level2(&temp.package)
        .expect_err("wrong Type_str_164 descriptor extent must fail closed");
    assert!(error.to_string().contains("descriptor layout"));
}

#[test]
fn level_two_public_castle_relation_selects_strict_shift_aabb_upkeep() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let configure = |session: &mut Mc2Simulation, player_height: i16, boost: bool| {
        let player_index = session.state.entity_index;
        let root_slot = session
            .fixture_world_objects_mut()
            .build_castle(
                Position {
                    x: 8_192,
                    y: 8_192,
                    z: 0,
                },
                player_index,
            )
            .expect("live Castle relation");
        let root_position = session
            .world_objects()
            .castle()
            .expect("installed Castle root")
            .position;
        {
            let mut economy_view = session.fixture_world_objects_mut();
            let castle = economy_view.castle.first_mut().expect("installed Castle root");
            castle.shift_yaw = -8_192;
            castle.shift_pitch = 1_664;
            castle.shift_roll = 1_664;
            castle.shift_fov = 0x4000;
        }
        let player_position = Position {
            x: root_position.x,
            y: root_position.y,
            z: root_position.z.wrapping_add(player_height),
        };
        session.state.position = player_position;
        let set_player_extents = |entity: &mut EntitySnapshot| {
            entity.record[86..88].copy_from_slice(&100_i16.to_le_bytes());
            entity.record[88..90].copy_from_slice(&121_i16.to_le_bytes());
            entity.record[90..92].copy_from_slice(&121_i16.to_le_bytes());
            entity.record[92..94].copy_from_slice(&100_i16.to_le_bytes());
            entity.set_position(player_position);
            entity.control_flags = if boost { 0x0000_1000 } else { 0 };
            entity.record[16..20].copy_from_slice(&entity.control_flags.to_le_bytes());
        };
        let live = &mut session.session.state.live;
        let shared = &mut live.shared_spells;
        shared.player_entity.mana = 1_000;
        shared.player_entity.mana_regen = 100;
        shared.player_entity.life = 1_000;
        shared.player_entity.record[148..152].copy_from_slice(&1_000_i32.to_le_bytes());
        shared.player_entity.record[140..144].copy_from_slice(&100_i32.to_le_bytes());
        set_player_extents(&mut shared.player_entity);
        shared.player_entities[0] = shared.player_entity.clone();
        shared.caster.mana = 1_000;
        shared.caster.control_flags = shared.player_entity.control_flags;
        shared.player_mana = 1_000;
        set_player_extents(
            live.arena
                .entities
                .get_mut(usize::from(player_index))
                .expect("local player entity"),
        );
        live.player_life = 1_000;
        shared.player_life_regen = 100;
        (
            root_slot,
            shared.player_entity.max_mana,
            shared.player_entity.max_life,
        )
    };

    // Source grants a new player 100 protected visits. Age one real reset
    // session at a safe pose before cloning the three independent geometry
    // cases; do not overwrite the source-owned protection countdown.
    let mut aged = inspection.level2_reset_session().expect("Castle upkeep session");
    let player = aged.state.entity_index;
    let mut safe = aged.state.position;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = aged.canonical_terrain().ground_height(safe).wrapping_add(1024);
    assert_eq!(aged.session.state.live.player_protection_ticks, 100);
    for _ in 0..104 {
        if aged.session.state.live.player_protection_ticks == 0 { break; }
        aged.set_entity_position(player, safe).unwrap();
        aged.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(aged.session.state.live.player_protection_ticks, 0);
    let mut on_castle = aged.clone();
    let (on_root_slot, on_max_mana, on_max_life) = configure(&mut on_castle, 1_000, false);
    let on_player = on_castle
        .arena
        .entities
        .iter()
        .find(|entity| entity.index == on_castle.state.entity_index)
        .expect("on-Castle player entity");
    assert_eq!(
        on_castle.world_objects().player_castle_entity_index(),
        on_root_slot
    );
    assert!(
        on_castle
            .world_objects()
            .player_castle_shift_aabb_overlap(on_player)
    );
    let compact_spell_bytes = on_castle.shared_spells().local_player.record_bytes()[345..347].to_vec();
    on_castle.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(&on_castle.shared_spells().local_player.record_bytes()[345..347], compact_spell_bytes,
        "source protection must not overwrite compact spell state");
    assert_eq!(
        on_castle.shared_spells().player_entity.mana_regen,
        (on_max_mana / 200).max(1_000)
    );
    assert_eq!(
        on_castle.shared_spells().player_life_regen,
        on_max_life / 250
    );
    assert_eq!(
        on_castle.session.state.live.player_protection_ticks,
        1
    );

    let mut boosted = aged.clone();
    let (boosted_root_slot, boosted_max_mana, boosted_max_life) =
        configure(&mut boosted, 20_000, true);
    assert_eq!(
        boosted.world_objects().player_castle_entity_index(),
        boosted_root_slot
    );
    boosted.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        boosted.shared_spells().player_entity.control_flags & 0x1000,
        0
    );
    assert_eq!(
        boosted.shared_spells().player_entity.mana_regen,
        (boosted_max_mana / 200).max(1_000)
    );
    assert_eq!(
        boosted.shared_spells().player_life_regen,
        boosted_max_life / 250
    );
    assert_eq!(
        boosted.session.state.live.player_protection_ticks,
        0
    );

    on_castle.state.position.z = on_castle.state.position.z.wrapping_add(20_000);
    on_castle.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        on_castle.session.state.live.player_protection_ticks,
        0
    );

    let mut off_castle = aged;
    let (_off_root_slot, off_max_mana, off_max_life) = configure(&mut off_castle, 20_000, false);
    let off_player = off_castle
        .arena
        .entities
        .iter()
        .find(|entity| entity.index == off_castle.state.entity_index)
        .expect("off-Castle player entity");
    assert!(
        !off_castle
            .world_objects()
            .player_castle_shift_aabb_overlap(off_player)
    );
    off_castle.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        off_castle.shared_spells().player_entity.mana_regen,
        (off_max_mana / 2_000).max(100)
    );
    assert_eq!(
        off_castle.shared_spells().player_life_regen,
        off_max_life / 2_000
    );
    assert_eq!(
        off_castle.session.state.live.player_protection_ticks,
        0
    );
}

#[test]
fn payahandra_bee_contact_follows_player_back_to_castle() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};

    let mut campaign = CampaignSession::open(level_two_campaign_fixture_path(), CampaignSelection::LEVEL2)
        .expect("real Payahandra campaign package");
    fire_level_two_model32_group(campaign.simulation_mut(), 21);
    let session = campaign.simulation();
    let player = session.state.entity_index;
    let bee = session.world_objects().bee_creatures().iter()
        .find(|bee| bee.authored_index() == Some(LEVEL2_BEE_OBJECTIVE_AUTHORED_INDEX))
        .copied().expect("real group-21 Bee");
    let bee_handle = session.source_arena().handle(bee.source_entity_index).unwrap();
    assert!(bee.source_entity_index > player, "the Bee queues its contact after the player's visit");
    let mut safe = session.state.position;
    safe.x = safe.x.wrapping_add(0x6000);
    safe.z = session.canonical_terrain().ground_height(safe).wrapping_add(1024);
    campaign.simulation_mut().set_entity_position(player, safe).unwrap();
    for _ in 0..104 {
        if campaign.simulation().session.state.live.player_protection_ticks == 0 { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert_eq!(campaign.simulation().session.state.live.player_protection_ticks, 0);
    assert!(campaign.simulation().canonical_player_life_for_test() > LEVEL2_BEE_CONTACT_SUBSPELL);

    let castle_slot = campaign.simulation_mut().fixture_world_objects_mut()
        .build_castle(safe, player).expect("normal owned Castle constructor");
    let castle = campaign.simulation().world_objects().castle().expect("live player Castle");
    assert_eq!(castle.source_entity_index, castle_slot);
    let mut acquired = false;
    for _ in 0..256 {
        let session = campaign.simulation();
        let current = session.world_objects().bee_creatures().iter()
            .find(|row| row.source_entity_index == bee.source_entity_index && row.active)
            .copied().expect("original Bee remains live");
        assert_eq!(session.source_arena().handle(current.source_entity_index), Some(bee_handle));
        if current.action == 18 && current.target_entity_index == Some(player) {
            acquired = true;
            break;
        }
        let mut approach = current.position;
        crate::move_entity(&mut approach, current.yaw, 0, 2_048);
        campaign.simulation_mut().set_entity_position(player, approach).unwrap();
        campaign.step(PlayerCommand::default(), 0);
    }
    assert!(acquired, "the original Bee acquires the real player");
    let mut life_at_contact = None;
    for _ in 0..128 {
        let current = campaign.simulation().world_objects().bee_creatures().iter()
            .find(|row| row.source_entity_index == bee.source_entity_index && row.active)
            .copied().expect("selected Bee remains live");
        assert_eq!((current.action, current.target_entity_index), (18, Some(player)));
        let mut contact = current.position;
        crate::move_entity(&mut contact, current.yaw, 0, current.actual_speed);
        campaign.simulation_mut().set_entity_position(player, contact).unwrap();
        let before = campaign.simulation().canonical_player_life_for_test();
        campaign.step(PlayerCommand::default(), 0);
        let session = campaign.simulation();
        if session.player_pending_attacker == bee.entity_id
            && session.player_pending_damage == LEVEL2_BEE_CONTACT_SUBSPELL
        {
            assert_eq!(session.canonical_player_life_for_test(), before,
                "the later Bee leaves its contact queued for the next player visit");
            life_at_contact = Some(before);
            break;
        }
    }
    let life_at_contact = life_at_contact.expect("the actual Bee delivers contact");
    let castle_before = campaign.simulation().world_objects().castle_at(castle_slot)
        .expect("owned Castle remains live").life;
    let castle_position = campaign.simulation().world_objects().castle_at(castle_slot).unwrap().position;
    campaign.simulation_mut().set_entity_position(player, castle_position).unwrap();
    let session = campaign.simulation();
    assert!(session.world_objects().player_castle_shift_aabb_overlap(&session.entities()[usize::from(player)]));
    assert_eq!(session.entities()[usize::from(player)].source_wind_spell_payload(), LEVEL2_BEE_CONTACT_SUBSPELL);
    assert_eq!(session.entities()[usize::from(player)].source_wind_spell_owner(), bee.entity_id);
    for _ in 0..2 {
        campaign.step(PlayerCommand::default(), 0);
        assert_eq!(campaign.simulation().canonical_player_life_for_test(), life_at_contact,
            "the Castle protects the player on the source visit");
        if campaign.simulation().world_objects().castle_at(castle_slot).unwrap().life < castle_before { break; }
    }
    let session = campaign.simulation();
    assert_eq!(session.world_objects().castle_at(castle_slot).unwrap().life,
        castle_before - LEVEL2_BEE_CONTACT_SUBSPELL);
    assert_eq!(session.entities()[usize::from(player)].source_wind_spell_owner(), 0);
    assert!(session.world_objects().events().iter().any(|event| matches!(event,
        EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage, .. }
        if *target_entity_index == castle_slot && *attacker_entity_index == bee.entity_id
            && *damage == LEVEL2_BEE_CONTACT_SUBSPELL)));
}

#[test]
fn level_two_bad_stones_reconstruct_action9_map_chain_and_presentation() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 reset session with bad stones");
    let expected_cells = [(2, 203), (2, 103), (51, 154), (208, 154)];
    let expected_hashes = LEVEL2_BAD_STONE_RECORD_SHA256;
    let baseline_hash = session.bad_stone_hash();
    assert_eq!(session.bad_stones().len(), 4);
    assert_eq!(
        session
            .bad_stone_presentation(33)
            .map(|bytes| sha256_hex(bytes)),
        Some("2c3dfa0bc2870d8d1f2c9aa203f9ca6f19363f5411f515627bf43437397f0f78".to_owned())
    );
    assert_eq!(
        session
            .bad_stone_presentation(33)
            .expect("bad-stone presentation"),
        &[
            0, 0, 56, 0, 5, 0, 22, 0, 5, 0, 0, 7, 0, 0, 252, 255, 0, 1, 0, 2, 255, 255, 255, 255,
            0, 12, 50, 0, 0, 16, 0, 2, 0, 0,
        ]
    );
    assert_eq!(
        session.bad_stone_particle_presentation(33),
        Some(&ParticleParameter {
            base_tmap: 198,
            word_2: 8_492,
            word_4: 42,
            speed: 138,
            rotation_speed: 400,
            byte_10: 0,
            byte_11: 1,
            render_mode: 0,
            byte_13: 0,
        })
    );
    assert_eq!(session.bad_stone_sprite_selector(33), Some(0));
    assert_eq!(
        session.bad_stone_sprite_disposition(33).unwrap(),
        SourceSpriteTemplateDisposition::Render(crate::source_sprite_tmap::SourceSpriteTemplate {
            render_parameter_index: 270,
            base_tmap: 198,
            render_mode: 0,
            logical_height: 42,
            animation_owner: crate::source_sprite_tmap::SourceSpriteAnimationOwner::SourceEntity,
            palette_owner: crate::source_sprite_tmap::SourceSpritePaletteOwner::NightLevel,
            shadow_eligible: true,
            reflection_eligible: true,
        })
    );
    for (ordinal, stone) in session.bad_stones().iter().enumerate() {
        let entity = stone.entity();
        assert_eq!(entity.index, LEVEL2_BAD_STONE_SLOTS[ordinal]);
        assert_eq!((entity.class, entity.model, entity.action), (2, 3, 9));
        assert_eq!(entity.max_life, 300);
        assert_eq!(entity.life, 300);
        assert_eq!(entity.source_word_10(), entity.index % 11);
        assert_eq!(entity.particle_parameter_index, Some(270));
        assert_eq!(entity.parameter_relation, Some(59));
        assert_eq!(
            entity.special_relation,
            EntitySpecialRelation::GlobalSpecialState
        );
        assert_eq!(entity.old_map_entity(), 0);
        assert_eq!(entity.next_entity(), 0);
        assert_eq!(stone.source_record_sha256(), expected_hashes[ordinal]);
        assert_eq!(stone.map_cell(), expected_cells[ordinal]);
        let map_index = terrain_index(stone.map_cell().0, stone.map_cell().1);
        assert_eq!(
            session.canonical_terrain().planes().entity_indices[map_index],
            entity.index as i16
        );
        assert_eq!(
            entity.position.z,
            FlightWorld::ground_height(session.canonical_terrain(), entity.position)
        );
    }
    let terrain_hash = session.terrain_hash();
    let mission_hash = session.mission().state_hash();
    let baseline_phase = session.bad_stones()[0].entity.phase;
    let expected_z = FlightWorld::ground_height(
        session.canonical_terrain(),
        session.bad_stones()[0].entity.position,
    );
    {
        let stone = &mut session.bad_stones[0];
        stone.entity.position.z = expected_z.wrapping_add(1);
        stone.entity.record[84..86].copy_from_slice(&stone.entity.position.z.to_le_bytes());
        stone.entity.control_flags &= !0x0002_0000;
        stone.entity.record[18] &= !2;
    }
    let step = session
        .step_bad_stone_action_9(33)
        .expect("action-9 source dispatch");
    assert_eq!(step.source_slot, 33);
    assert_eq!(step.position.z, expected_z);
    assert_ne!(step.position.z, step.previous_position.z);
    assert_eq!(step.previous_control_flags & 0x0002_0000, 0);
    assert_ne!(step.control_flags & 0x0002_0000, 0);
    assert_eq!(step.phase, step.previous_phase.wrapping_add(1));
    assert_ne!(session.bad_stone_hash(), baseline_hash);
    assert_eq!(session.terrain_hash(), terrain_hash);
    assert_eq!(session.mission().state_hash(), mission_hash);
    assert!(session.step_bad_stone_action_9(32).is_err());
    session.reset();
    assert_eq!(session.bad_stone_hash(), baseline_hash);
    assert_eq!(session.bad_stones()[0].entity().phase, baseline_phase);
}

#[test]
fn level_two_bad_stone_constructor_rejects_wrong_model_action_parameter_and_cross_level_rows() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let stone = inspection.entities()[33].clone();
    let planes = inspection.terrain_planes();
    let mut wrong_model = stone.clone();
    wrong_model.model = 2;
    assert!(BadStone::from_entity(&wrong_model, planes).is_err());
    let mut wrong_action = stone.clone();
    wrong_action.action = 6;
    assert!(BadStone::from_entity(&wrong_action, planes).is_err());
    let mut wrong_parameter = stone.clone();
    wrong_parameter.parameter_relation = Some(60);
    assert!(BadStone::from_entity(&wrong_parameter, planes).is_err());
    let dolmen = inspection.entities()[108].clone();
    assert!(BadStone::from_entity(&dolmen, planes).is_err());
}

#[test]
fn level_two_authored_subtype45_runs_action51_and_reclaims_at_following_boundary() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 model-45/action-51 session");
    let source = session
        .fixture_world_objects_mut()
        .allocate_authored_model45(
            153,
            22,
            21,
            Position {
                x: 0x1234,
                y: 0x5678,
                z: 0,
            },
        )
        .expect("group-8 authored subtype-45 source");
    let source_slot = source.source_entity_index;
    assert_eq!(source.position.x, 0x1200);
    assert_eq!(source.position.y, 0x5600);
    assert_eq!(
        (
            source.source_class,
            source.model,
            source.action,
            source.max_life,
            source.life,
            source.actual_speed,
            source.minimum_speed,
            source.subspell_index,
            source.dword_0x10,
            source.font_type_index,
        ),
        (10, 45, 51, 30, 30, 16, 56, 6, 2, 54)
    );
    assert_eq!(
        (
            source.source_byte_38,
            source.control_flags,
            source.mana,
            source.max_mana,
            source.particle_index,
            source.particle_byte_0x5d,
            source.byte_0x46,
            source.parent_entity_index,
        ),
        (33, 9, 0, 0, 177, 1, 21, 0)
    );
    assert_eq!(
        (
            source.view_pitch,
            source.view_yaw,
            source.view_fov,
            source.view_roll
        ),
        (2560, 0, 256, 2560)
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden = session
        .world_objects()
        .authored_model45()
        .iter()
        .find(|row| row.source_entity_index == source_slot)
        .expect("model-45 row remains allocated through its callback pass");
    assert!(hidden.active);
    assert!(!hidden.drawing_enabled);
    assert_eq!(hidden.source_byte_3e, source.source_byte_3e.wrapping_add(1));
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&source_slot)
    );
    assert!(!session.world_objects().slots.free_slots.contains(&source_slot));

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .authored_model45()
            .iter()
            .all(|row| row.source_entity_index != source_slot)
    );
}

#[test]
fn level_two_authored_class14_rows_dispatch_source_terrain_callbacks() {
    let mut session = level_two_campaign_session();
    let baseline_hash = session.world_objects().reset_hash();

    // The pinned corpus contains one subtype-3 row (244) and subtype-5
    // rows (248+).  Materialize one of each through the explicit
    // constructor seam; group-trigger callbacks are outside this check.
    let model3 = session
        .allocate_authored_class14(244)
        .expect("authored subtype-3 row");
    let model5 = session
        .allocate_authored_class14(248)
        .expect("authored subtype-5 row");
    assert_eq!(
        (
            model3.model,
            model3.action,
            model3.particle,
            model3.control_flags,
            model3.shift_rot_x,
            model3.shift_rot_y,
        ),
        (3, 8, 338, 1, 0, 0)
    );
    assert_eq!(
        (
            model5.model,
            model5.action,
            model5.particle,
            model5.control_flags,
            model5.shift_rot_x,
            model5.shift_rot_y,
        ),
        (5, 10, 280, 0, 768, 1280)
    );
    assert_eq!(
        session.world_objects().class14_model3_handle(),
        model3.source_entity_index
    );
    assert_ne!(model3.source_entity_index, model5.source_entity_index);
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&model3.source_entity_index)
    );
    assert!(
        session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&model5.source_entity_index)
    );

    // Deliberately perturb the live rows after their source-backed
    // allocation. A cursor implementation that only resynchronizes the
    // map, but does not dispatch the pinned model-3/model-5 callbacks,
    // would retain these incorrect heights.
    let model3_ground = session.canonical_terrain().ground_height(model3.position);
    let model5_ground = session.canonical_terrain().ground_height(model5.position);
    session
        .fixture_world_objects_mut()
        .authored_class14
        .iter_mut()
        .find(|source| source.source_entity_index == model3.source_entity_index)
        .expect("model-3 row remains allocated")
        .position
        .z = model3_ground.wrapping_add(512);
    session
        .fixture_world_objects_mut()
        .authored_class14
        .iter_mut()
        .find(|source| source.source_entity_index == model5.source_entity_index)
        .expect("model-5 row remains allocated")
        .position
        .z = model5_ground.wrapping_add(512);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredClass14,
            source_slot,
            ..
        } if *source_slot == model3.source_entity_index
    )));
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::AuthoredClass14,
            source_slot,
            ..
        } if *source_slot == model5.source_entity_index
    )));
    let after_turn = session.world_objects().authored_class14();
    let model3_after = after_turn
        .iter()
        .find(|source| source.source_entity_index == model3.source_entity_index)
        .expect("model-3 row remains live after terrain callback");
    let model5_after = after_turn
        .iter()
        .find(|source| source.source_entity_index == model5.source_entity_index)
        .expect("model-5 row remains live after terrain callback");
    assert_eq!(model3_after.position.z, model3_ground);
    assert_eq!(model5_after.position.z, model5_ground);
    assert!(model3_after.active);
    assert!(model5_after.active);

    session.reset();
    assert!(session.world_objects().authored_class14().is_empty());
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}

#[test]
fn level_two_authored_class14_model5_collects_for_local_player_and_reclaims() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_class14(248)
        .expect("authored subtype-5 row");
    let source_slot = source.source_entity_index;
    let source_phase = source.phase;
    let scroll_position = source.position;
    session
        .fixture_shared_spells_mut()
        .acquire_spell_holder(12, PhysicalSpellActionRole::OrdinaryPickup, true)
        .expect("source-shaped family-12 acquisition");
    let experience_before = *session.shared_spells().spell_experience();
    let enabled_before = session.shared_spells().players[0].enabled_spell_holders;
    session.state.position = scroll_position;

    session.step_outer_turn(PlayerCommand::default(), 0);

    assert!(
        session
            .shared_spells()
            .pickup_events()
            .iter()
            .any(|event| matches!(
                event,
                SpellEvent::ExperienceScrollCollected {
                    source_slot: observed,
                    player_entity_index,
                } if *observed == source_slot && *player_entity_index == session.state.entity_index
            ))
    );
    assert!(
        session
            .shared_spells()
            .activation_events()
            .iter()
            .any(|event| matches!(event, FlightEvent::PrepareSound { sound_id: 63, .. }))
    );
    for family in 0..PLAYER_SPELL_COUNT {
        let expected = if enabled_before[family] == 0 {
            experience_before[family]
        } else if family == usize::from(CASTLE_SPELL_FAMILY) {
            experience_before[family]
                .saturating_add(EXPERIENCE_SCROLL_AWARD)
                .min(7)
        } else {
            experience_before[family].saturating_add(EXPERIENCE_SCROLL_AWARD)
        };
        assert_eq!(session.shared_spells().spell_experience()[family], expected);
    }
    let hidden = session
        .world_objects()
        .authored_class14()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .copied()
        .expect("collected scroll remains allocated through its callback pass");
    assert!(hidden.active);
    assert!(!hidden.drawing_enabled);
    assert_eq!(hidden.phase, source_phase.wrapping_add(1));
    assert!(session.world_objects().map_chains().is_linked(source_slot));
    assert!(!session.world_objects().slots.free_slots.contains(&source_slot));

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !session
            .world_objects()
            .authored_class14()
            .iter()
            .any(|source| source.source_entity_index == source_slot)
    );
    assert!(!session.world_objects().map_chains().is_linked(source_slot));
    assert!(session.world_objects().slots.free_slots.contains(&source_slot));
}

#[test]
fn level_two_authored_class14_model5_uses_strict_collision_boundaries() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_class14(248)
        .expect("authored subtype-5 row");
    let scroll_position = source.position;
    let before = *session.shared_spells().spell_experience();
    let x_boundary = scroll_position.x.wrapping_add(
        (SCROLL_COLLISION_HALF_WIDTH + PLAYER_COLLISION_HALF_WIDTH).cast_unsigned(),
    );
    session.state.position = Position {
        x: x_boundary,
        y: scroll_position.y,
        z: scroll_position.z,
    };
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(*session.shared_spells().spell_experience(), before);
    assert!(
        session
            .world_objects()
            .authored_class14()
            .iter()
            .any(|row| row.authored_index == 248 && row.active)
    );
}

#[test]
fn level_two_authored_class14_model5_scans_past_remote_collision_for_local_xp() {
    let mut session = level_two_campaign_session();
    let source = session
        .allocate_authored_class14(248)
        .expect("authored subtype-5 row");
    session
        .fixture_shared_spells_mut()
        .acquire_spell_holder(12, PhysicalSpellActionRole::OrdinaryPickup, true)
        .expect("source-shaped family-12 acquisition");
    let source_slot = source.source_entity_index;
    let scroll_position = source.position;
    let remote_entity_index = session
        .shared_spells()
        .players
        .iter()
        .find(|player| player.slot == 1)
        .expect("remote Level 2 player")
        .entity_index;
    let remote = session
        .arena
        .entities
        .iter_mut()
        .find(|entity| entity.index == remote_entity_index)
        .expect("remote player entity");
    remote.position = scroll_position;
    // The reset package's remote player is a model-1 source row. The
    // source scroll callback only admits model-0 players, so this
    // discriminating candidate is normalized to the live model-0 shape
    // before the source-order scan.
    remote.model = 0;
    session.state.position = scroll_position;
    // The owner package orders local then remote. Reversing only the
    // player cursor makes the remote overlap the first candidate and
    // proves the source scan does not return before the local player.
    session.fixture_shared_spells_mut().players.swap(0, 1);
    let before = session.shared_spells().spell_experience()[12];

    session.step_outer_turn(PlayerCommand::default(), 0);

    assert_eq!(
        session.shared_spells().spell_experience()[12],
        before + EXPERIENCE_SCROLL_AWARD
    );
    assert!(
        session
            .shared_spells()
            .pickup_events()
            .iter()
            .any(|event| matches!(
                event,
                SpellEvent::ExperienceScrollCollected {
                    source_slot: observed,
                    player_entity_index,
                } if *observed == source_slot && *player_entity_index == remote_entity_index
            ))
    );
    let hidden = session
        .world_objects()
        .authored_class14()
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .expect("collected remote scroll remains until the following prologue");
    assert!(!hidden.drawing_enabled);
    assert!(session.world_objects().map_chains().is_linked(source_slot));
    assert!(!session.world_objects().slots.free_slots.contains(&source_slot));

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.world_objects().slots.free_slots.contains(&source_slot));
    assert!(!session.world_objects().map_chains().is_linked(source_slot));
}

#[test]
fn level_two_authored_model13_runs_source_callback_and_spawn_branch() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 authored model-13 session");
    let baseline_hash = session.campaign_state_hash();

    let source = session
        .allocate_authored_model13(365)
        .expect("authored model-13 row 365");
    assert_eq!(
        (
            source.entity_id,
            source.source_class,
            source.model,
            source.action,
            source.subspell_index,
            source.max_life,
            source.life,
            source.particle_index,
            source.control_flags,
            source.shift_rot_x,
            source.shift_rot_y,
        ),
        (
            source.source_entity_index,
            10,
            19,
            19,
            200,
            240,
            240,
            228,
            0x0002_0001,
            512,
            512,
        )
    );

    // Pick a source RNG whose first SEARCH.DAT cell takes the source's
    // emitting branch, then force life=2 so the post-decrement life is
    // odd and the source emits its four yaw phases.
    let seed = (1..=u16::MAX)
        .find(|candidate| next_rng16(*candidate) % 0x9d >= 79)
        .expect("a model-13 emitting RNG seed exists");
    let mut economy_view = session.fixture_world_objects_mut();
    let parent = economy_view
        .authored_model13
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-13 parent remains live");
    parent.life = 2;
    parent.entity_rng = seed;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model13_slot(source.source_entity_index)
    );
    let stepped_parent = session
        .world_objects()
        .authored_model13()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .copied()
        .expect("model-13 parent survives first callback");
    assert_eq!(stepped_parent.life, 1);
    assert_eq!(stepped_parent.dword_0x10, 0);
    let child_count = session.world_objects().model13_spawned_children().len();
    assert!(child_count >= 4 && child_count % 4 == 0);
    assert!(
        session
            .world_objects()
            .model13_spawned_children()
            .iter()
            .all(|child| {
                child.parent_entity_index == source.source_entity_index
                    && child.parent_entity_id == source.entity_id
                    && (child.model, child.action, child.source_class) == (14, 14, 10)
                    && child.max_life == child.life
                    && child.entity_index == 9
                    && child.subtype == 14
            })
    );
    let child = session.world_objects().model13_spawned_children()[0];
    assert!(
        session
            .fixture_world_objects_mut()
            .step_model13_spawned_child_slot(child.source_entity_index)
    );
    let stepped_child = session
        .world_objects()
        .model13_spawned_children()
        .iter()
        .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        .copied()
        .expect("model-13 child survives first callback");
    assert_eq!(
        stepped_child.actual_speed,
        child.actual_speed.saturating_sub(4).max(64)
    );
    assert!(stepped_child.position.z >= child.position.z);

    let mut exhausted = session.world_objects().clone();
    exhausted.slots.free_slots.clear();
    for source in &mut exhausted.authored_model13 {
        source.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    for child in &mut exhausted.model13_spawned_children {
        child.control_flags &= !SOURCE_REPLACEABLE_FLAG;
    }
    let before_exhaustion = exhausted.clone();
    let terrain = session.canonical_terrain().clone();
    assert!(
        exhausted
            .allocate_authored_model13(366, Position::default(), &terrain)
            .is_none()
    );
    assert_eq!(exhausted, before_exhaustion);

    session
        .fixture_world_objects_mut()
        .authored_model13
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .expect("model-13 parent for expiry")
        .life = -1;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_authored_model13_slot(source.source_entity_index)
    );
    let expired = session
        .world_objects()
        .authored_model13()
        .iter()
        .find(|candidate| candidate.source_entity_index == source.source_entity_index)
        .copied()
        .expect("model-13 terminal row remains hidden in the source arena");
    assert!(expired.active);
    assert!(!expired.drawing_enabled);
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    assert!(
        session
            .world_objects()
            .authored_model13()
            .iter()
            .any(|candidate| candidate.source_entity_index == source.source_entity_index)
    );

    session.reset();
    assert!(session.world_objects().authored_model13().is_empty());
    assert!(session.world_objects().model13_spawned_children().is_empty());
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_castle_rebuild_discards_reclaimed_source_rng() {
    // Pinned remc2 NewEvent_4A050 overwrites rand_0x14 on every fresh
    // allocation. A reclaimed Castle must not resurrect its old source
    // RNG when the same arena slot is reused.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Castle rebuild session");
    let slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("initial Castle allocation");
    session.fixture_world_objects_mut().source_rng.insert(slot, 0xdead);
    session.fixture_world_objects_mut().slots.free_slots.clear();
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("initial Castle")
        .active = false;
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    assert!(!session.world_objects().source_rng.contains_key(&slot));
    let rebuilt = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("same-slot Castle rebuild");
    assert_eq!(rebuilt, slot);
    assert_eq!(
        session.world_objects().source_rng.get(&slot),
        Some(&(slot.wrapping_add(session.world_objects().global_rng as u16)))
    );
}

#[test]
fn level_two_outer_turn_rescans_same_pass_castle_children() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let footprint = inspection
        .campaign_castle_stage_footprints
        .get(&1)
        .cloned()
        .expect("qualified stage-1 BUILD footprint");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 dynamic cursor session");
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle_with_footprint(Position::default(), 111, &footprint)
        .expect("source constructor Castle allocation");
    let free_after_root_build = session.world_objects().slots.free_slots.len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let events = session.dispatch_events();
    let root_event = events
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Castle {
                    source_slot,
                    ..
                } if *source_slot == castle_slot
            )
        })
        .expect("same-pass Castle root event");
    let child_slot = events
        .iter()
        .find_map(|event| match event {
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleChild,
                ..
            } => Some(*source_slot),
            _ => None,
        })
        .expect("same-pass construction child event");
    let child_event = events
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::DynamicArena {
                    source_slot,
                    kind: ArenaObjectKind::CastleChild,
                    ..
                } if *source_slot == child_slot
            )
        })
        .expect("same-pass construction child event");
    let controller_event = events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleController,
                ..
            } => Some((index, *source_slot)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(controller_event.len(), 1);
    let (controller_event_index, controller_slot) = controller_event[0];
    assert!(
        root_event < child_event,
        "child must be visible on the runagain scan"
    );
    assert!(child_event < controller_event_index);
    assert!(!session.world_objects().slots.free_slots.contains(&castle_slot));
    assert!(session.world_objects().castle_children().iter().any(|candidate| {
        candidate.active
            && candidate.source_entity_index == child_slot
            && candidate.source_class == 10
            && candidate.model == 42
            && candidate.action == 44
    }));
    assert!(!session.world_objects().slots.free_slots.contains(&child_slot));
    assert!(
        !session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&child_slot)
    );
    let live_build_children = session
        .world_objects()
        .castle_children()
        .iter()
        .filter(|child| {
            child.active
                && child.source_entity_index == child_slot
                && child.source_class == 10
                && child.model == 42
                && child.action == 44
                && child.parent_entity_index == castle_slot
        })
        .count();
    assert_eq!(live_build_children, 1);
    let live_controllers = session
        .world_objects()
        .castle_children()
        .iter()
        .filter(|child| {
            child.active
                && child.source_entity_index == controller_slot
                && child.source_class == 10
                && child.model == 79
                && child.action == 0x56
                && child.max_life == 100_000
        })
        .count();
    assert_eq!(live_controllers, 1);
    assert!(!session.world_objects().slots.free_slots.contains(&controller_slot));
    assert!(session.world_objects().map_chains().is_linked(controller_slot));
    assert_eq!(
        session.world_objects().slots.free_slots.len(),
        free_after_root_build.saturating_sub(live_build_children + live_controllers)
    );
}

#[test]
fn owner_level_one_has_a_qualified_castle_site_near_the_stage_three_route() {
    let (package, closure) = fixture_paths();
    let world = NativeWorld::load(package, closure).expect("validated package M");
    let (castles, buildings) = world.level1_mission.castle_placement_blockers();
    let former_site = Position {
        x: 50_048,
        y: 51_584,
        z: 1_200,
    };
    let qualified_site = Position {
        x: 49_920,
        y: 43_776,
        z: 1_200,
    };
    assert!(!crate::spells::castle::source::castle_placement_valid(
        &world,
        former_site,
        castles,
        buildings
    ));
    assert!(crate::spells::castle::source::castle_placement_valid(
        &world,
        qualified_site,
        castles,
        buildings
    ));
}

#[test]
fn qualified_level_one_castle_build_reaches_every_owner_height_transactionally() {
    let (package, closure) = fixture_paths();
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load_with_owner_cache(
        package,
        closure,
        private.join("generated/level1-unity-asset-cache"),
    )
    .expect("validated package M and owner cache");
    let guard_x = 20_u8;
    let guard_y = 21_u8;
    let mut unconditional = world.terrain_planes().clone();
    let mut signed = unconditional.clone();
    for (x, y, angle) in [
        (guard_x, guard_y, 0x80),
        (guard_x.wrapping_sub(1), guard_y, 0x81),
        (guard_x.wrapping_sub(1), guard_y.wrapping_sub(1), 0x82),
        (guard_x, guard_y.wrapping_sub(1), 0x83),
    ] {
        let index = terrain_index(x, y);
        unconditional.terrain_types[index] = 42;
        unconditional.angles[index] = angle;
        signed.terrain_types[index] = 42;
        signed.angles[index] = angle;
    }
    let mut unconditional_rng = 9_775;
    let mut signed_rng = 9_775;
    add_building_to_terrain(
        &mut unconditional,
        guard_x,
        guard_y,
        MapType::Night,
        &mut unconditional_rng,
    );
    apply_level1_load_path_point(&mut signed, guard_x, guard_y, &mut signed_rng);
    for (x, y) in [
        (guard_x, guard_y),
        (guard_x.wrapping_sub(1), guard_y),
        (guard_x.wrapping_sub(1), guard_y.wrapping_sub(1)),
        (guard_x, guard_y.wrapping_sub(1)),
    ] {
        let index = terrain_index(x, y);
        assert_ne!(
            unconditional.terrain_types[index], 42,
            "AddBuildingToTerrain must mark bit-0x80 cell ({x},{y})"
        );
        assert_eq!(
            signed.terrain_types[index], 42,
            "sub_462A0 must preserve bit-0x80 cell ({x},{y})"
        );
    }
    let footprint = world
        .level1_mission()
        .castle_stage_one_footprint()
        .expect("qualified BUILD[1]");
    let candidate = Position {
        x: 49_920,
        y: 43_776,
        z: 1_200,
    };
    let mut root = Position {
        x: candidate.x & 0xff00,
        y: candidate.y & 0xff00,
        z: world.ground_height(candidate),
    };
    if ((root.x >> 8) + (root.y >> 8)) & 1 != 0 {
        root.x = root.x.wrapping_add(256);
    }
    let start_x = (root.x >> 8) as u8 - footprint.width / 2;
    let start_y = (root.y >> 8) as u8 - footprint.height / 2;
    let mut base = u8::MAX;
    for offset in 0..footprint.width {
        for (x, y) in [
            (start_x.wrapping_add(offset), start_y),
            (
                start_x.wrapping_add(offset),
                start_y.wrapping_add(footprint.height),
            ),
        ] {
            base = base.min(world.terrain_planes().ground_heights[terrain_index(x, y)]);
        }
    }
    for offset in 0..footprint.height {
        for (x, y) in [
            (
                start_x.wrapping_add(footprint.width),
                start_y.wrapping_add(offset),
            ),
            (start_x, start_y.wrapping_add(offset)),
        ] {
            base = base.min(world.terrain_planes().ground_heights[terrain_index(x, y)]);
        }
    }
    let anchor = Position {
        z: i16::from(base) * 32,
        ..root
    };
    let mut terrain = SessionTerrain::from_world(&world);
    let unchanged = terrain.clone();
    let error = terrain
        .apply_castle_update(
            CastleTerrainUpdate::ConstructionPass {
                position: anchor,
                remaining: 0,
            },
            footprint,
        )
        .expect_err("a malformed construction timer must fail closed");
    assert!(error.contains("outside 1..=18"));
    assert_eq!(
        terrain, unchanged,
        "a rejected update must not mutate planes, RNG, or sequence"
    );

    let mut first_session = world.session();
    let mut second_session = world.session();
    first_session
        .terrain
        .apply_castle_update(
            CastleTerrainUpdate::ConstructionPass {
                position: anchor,
                remaining: 18,
            },
            footprint,
        )
        .expect("qualified first construction pass");
    assert_ne!(first_session.terrain, second_session.terrain);
    assert_eq!(second_session.terrain.mutation_sequence(), 0);
    first_session.reset();
    second_session.reset();
    assert_eq!(first_session.terrain, second_session.terrain);
    assert_eq!(first_session.terrain, SessionTerrain::from_world(&world));

    for remaining in (1..=18).rev() {
        terrain
            .apply_castle_update(
                CastleTerrainUpdate::ConstructionPass {
                    position: anchor,
                    remaining,
                },
                footprint,
            )
            .expect("qualified Level 1 footprint does not require an unsupported topology");
    }
    terrain
        .apply_castle_update(
            CastleTerrainUpdate::ConstructionCompleted { position: anchor },
            footprint,
        )
        .expect("qualified completion");
    for row in 0..footprint.height {
        for column in 0..footprint.width {
            let cell = footprint.cells()
                [usize::from(row) * usize::from(footprint.width) + usize::from(column)];
            assert_ne!(cell[1], 0xff);
            assert_eq!(
                terrain.planes().ground_heights
                    [terrain_index(start_x.wrapping_add(column), start_y.wrapping_add(row))],
                base.wrapping_add(cell[1])
            );
        }
    }
    assert_eq!(terrain.terrain_rng(), 37_256);
    assert_eq!(terrain.mutation_sequence(), 19);
    assert_eq!(
        sha256_hex(&terrain.planes().terrain_types),
        "6cf4397c008d4ea16e37340bbe819f6d58235e61f8d669260ee9f0ac41e94e16"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().ground_heights),
        "7eff800ac2a60ccf3314bd917408c65a11c1a5cbe59b52d9670b4ed76b3c4533"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().shading),
        "ad91ad8c250c0cd4e3bd9248ae9fa7bf95cb72d056921e7f0dbff03c7fdf7ec7"
    );
    // Pinned AddTerrainMod0A_2A_37BC0 on Level 1 BUILD[1], tile (195, 171).
    // The next-to-last pass clears bit 3 even for a cell with zero height delta.
    assert_eq!(
        sha256_hex(&terrain.planes().angles),
        "7aca70761c5878c346286628d1ad9d68d1977af71366afb23e0e5f2ad9832fea"
    );
    terrain
        .apply_castle_update(
            CastleTerrainUpdate::StageDestroyed {
                position: anchor,
                entity_rng: 100,
            },
            footprint,
        )
        .expect("qualified Level 1 teardown");
    assert_eq!(terrain.terrain_rng(), 33_028);
    assert_eq!(terrain.mutation_sequence(), 20);
    assert_eq!(
        sha256_hex(&terrain.planes().terrain_types),
        "5793a3375673e55b74dd3b62159ff6b239241035a3100d599987350b6faa24ae"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().ground_heights),
        "50f3a45214f435ac3b8423254a69b7cc87b80a8039085c25a0fe2033eed1ecba"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().shading),
        "f1a63a2c818a1e16f8e781dd8ef0777833b5194ac8f69a604723408c23e486a8"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().angles),
        "4c72d5ae2beee363ffa2b51ef0b181bcd8c8d5f05ac4a801735ec2722aad3891"
    );
    assert_eq!(
        sha256_hex(&terrain.planes().secondary_heights),
        "de2f256064a0af797747c2b97505dc0b9f3df0de4f489eac731c23ae9ca9cc31"
    );
    assert_eq!(
        terrain.planes().entity_indices,
        world.terrain_planes().entity_indices
    );

    let mut ambient = SessionTerrain::from_world(&world);
    let material_x = 200_u8;
    let material_y = 201_u8;
    for (x, y) in [
        (material_x, material_y),
        (material_x.wrapping_add(1), material_y),
        (material_x.wrapping_add(1), material_y.wrapping_add(1)),
        (material_x, material_y.wrapping_add(1)),
    ] {
        ambient.planes.ground_heights[terrain_index(x, y)] = 50;
        ambient.planes.angles[terrain_index(x, y)] = 0;
    }
    ambient
        .apply_castle_update(
            CastleTerrainUpdate::AmbientMaterial {
                position: Position {
                    x: u16::from(material_x) << 8,
                    y: u16::from(material_y) << 8,
                    z: 1_600,
                },
                in_type: 2,
                target_type: 20,
            },
            footprint,
        )
        .expect("source action-0 terrain material update");
    assert_eq!(
        ambient.planes.terrain_types[terrain_index(material_x, material_y)],
        TERRAIN_GENERATION_TABLE_PREFIX[0x18]
    );
    assert_eq!(
        ambient.planes.angles[terrain_index(material_x, material_y)],
        (TERRAIN_GENERATION_TABLE_PREFIX[0x19] | 0x80) & 0xf7
    );

    let collision_x = 210_u8;
    let collision_y = 211_u8;
    for (x, y) in [
        (collision_x, collision_y),
        (collision_x.wrapping_add(1), collision_y),
        (collision_x.wrapping_add(1), collision_y.wrapping_add(1)),
        (collision_x, collision_y.wrapping_add(1)),
    ] {
        ambient.planes.ground_heights[terrain_index(x, y)] = 100;
        ambient.planes.angles[terrain_index(x, y)] = 0;
    }
    ambient
        .apply_castle_update(
            CastleTerrainUpdate::AmbientCollision {
                position: Position {
                    x: u16::from(collision_x) << 8,
                    y: u16::from(collision_y) << 8,
                    z: 3_200,
                },
                height_delta: -3,
            },
            footprint,
        )
        .expect("source action-0 SEARCH terrain deformation");
    for (x, y) in [
        (collision_x, collision_y),
        (collision_x.wrapping_add(1), collision_y),
        (collision_x, collision_y.wrapping_add(1)),
        (collision_x.wrapping_add(1), collision_y.wrapping_add(1)),
    ] {
        assert_eq!(ambient.planes.ground_heights[terrain_index(x, y)], 97);
    }
    assert_eq!(ambient.mutation_sequence(), 2);
}

#[test]
fn qualified_level_one_house_footprints_drive_transactional_action_53_terrain() {
    let (package, closure) = fixture_paths();
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load_with_owner_cache(
        package,
        closure,
        private.join("generated/level1-unity-asset-cache"),
    )
    .expect("validated package M and owner cache");
    let expected = [
        (17, 48, 48),
        (26, 9, 11),
        (29, 13, 11),
        (30, 13, 15),
        (31, 23, 11),
        (34, 22, 22),
        (42, 11, 11),
        (47, 11, 11),
        (50, 7, 7),
        (51, 4, 12),
        (52, 12, 4),
        (53, 8, 8),
    ];
    for (index, width, height) in expected {
        let footprint = world
            .house_build_footprint(index)
            .expect("qualified Level 1 house BUILD row");
        assert_eq!(
            (footprint.index, footprint.width, footprint.height),
            (index, width, height)
        );
        assert_eq!(
            footprint.cells().len(),
            usize::from(width) * usize::from(height)
        );
    }

    let house = &world.entities()[11];
    assert_eq!(house.level_gate, 29);
    let footprint = world
        .house_build_footprint(house.level_gate.cast_unsigned())
        .expect("house 11 BUILD[29]");
    let mut terrain = SessionTerrain::from_world(&world);
    let before = terrain.deterministic_hash();
    let outcome = terrain
        .apply_house_removal(house.position, house.entity_rng, 2, true, footprint)
        .expect("action-53 terrain mutation");
    assert_eq!(outcome.final_occupants, 0);
    assert_eq!(outcome.final_rng, house.entity_rng);
    assert_eq!(
        outcome
            .residents
            .iter()
            .map(|resident| (resident.model, resident.action))
            .collect::<Vec<_>>(),
        [(4, 33), (12, 97)]
    );
    assert_eq!(terrain.mutation_sequence(), 1);
    assert_ne!(terrain.deterministic_hash(), before);

    let mut session = world.session();
    let empty_mission_before = session.mission.clone();
    let empty_live_world_before = session.live_world.clone();
    let empty_global_rng = session.mission.global_rng();
    let empty_events = session.mission.events().to_vec();
    let empty_arena_hash = session.mission.source_arena_hash_v1();
    let empty_live_hash = session.live_world_hash_v2();
    let actor_storage = session.mission.actors().as_ptr();
    let goat_storage = session.live_world.goats().as_ptr();
    assert!(
        apply_level1_source_effects(&mut session.mission, &mut session.live_world, &[],)
            .expect("empty effect batch is an exact no-op")
            .is_empty()
    );
    assert_eq!(session.mission, empty_mission_before);
    assert_eq!(session.live_world, empty_live_world_before);
    assert_eq!(session.mission.global_rng(), empty_global_rng);
    assert_eq!(session.mission.events(), empty_events);
    assert_eq!(session.mission.source_arena_hash_v1(), empty_arena_hash);
    assert_eq!(session.live_world_hash_v2(), empty_live_hash);
    assert_eq!(
        session.mission.actors().as_ptr(),
        actor_storage,
        "empty production dispatch must not clone mission storage"
    );
    assert_eq!(
        session.live_world.goats().as_ptr(),
        goat_storage,
        "empty production dispatch must not clone live-world storage"
    );

    let resident_position = session.live_world.houses()[0].position;
    let resident_slot = session
        .mission
        .spawn_house_resident(resident_position, 4, 33, 0)
        .expect("resident constructor")
        .expect("qualified source arena has a resident slot");
    let occupants_before = session.live_world.houses()[0].occupants;
    let live_hash_before = session.live_world_hash_v2();
    let arena_hash_before = session.mission.source_arena_hash_v1();
    let updates = apply_level1_source_effects(
        &mut session.mission,
        &mut session.live_world,
        &[SettlementEffect::TryEnterResident {
            resident_source_entity_index: resident_slot,
            house_source_entity_index: 1,
        }],
    )
    .expect("atomic resident entry effect");
    assert!(updates.is_empty());
    assert_eq!(
        session.live_world.houses()[0].occupants,
        occupants_before + 1,
        "successful entry increments the sole house authority exactly once"
    );
    assert!(session.mission.dynamic_residents().next().unwrap().active);
    assert_ne!(session.live_world_hash_v2(), live_hash_before);
    assert_eq!(session.mission.source_arena_hash_v1(), arena_hash_before);

    while session.live_world.houses()[0].occupants
        < i32::from(session.live_world.houses()[0].capacity)
    {
        assert_eq!(
            session.live_world.try_enter_resident(1),
            HouseResidentEntry::Entered
        );
    }
    let full_resident = session
        .mission
        .spawn_house_resident(resident_position, 4, 33, 0)
        .expect("resident constructor")
        .expect("second resident slot");
    let full_occupants = session.live_world.houses()[0].occupants;
    let updates = apply_level1_source_effects(
        &mut session.mission,
        &mut session.live_world,
        &[SettlementEffect::TryEnterResident {
            resident_source_entity_index: full_resident,
            house_source_entity_index: 1,
        }],
    ).expect("an already-tracked Archer does not recheck capacity");
    assert!(updates.is_empty());
    assert_eq!(session.live_world.houses()[0].occupants, full_occupants + 1);
    assert!(session.mission.dynamic_residents()
        .find(|resident| resident.source_entity_index == full_resident).unwrap().active);

    // Drive destruction in the ordinary source scheduler. Slot 1 dispatches
    // before the higher Archer slot, so its action-53 hidden row is still
    // the fixed class-10/model-45 target for the later resident this pass.
    let mut dead_session = world.session();
    let lethal = dead_session.live_world.houses()[0].life + 1;
    dead_session.live_world.inject_damage(1, lethal, 152).expect("lethal house damage");
    dead_session.step(PlayerCommand::default());
    let dying = dead_session.live_world.houses().iter().find(|h| h.entity_index == 1)
        .expect("the scheduled house owns action 53");
    assert!(dying.active);
    assert_eq!(dying.action, crate::house::HOUSE_REMOVE_ACTION);
    let tracked = dead_session.mission.spawn_house_resident(dying.position, 4, 33, 0)
        .expect("Archer constructor").expect("available source slot");
    assert!(tracked > 1, "the Archer must visit after its tracked House");
    dead_session.mission.configure_tracked_archer_for_test(tracked, 1);
    dead_session.step(PlayerCommand::default());
    let hidden = dead_session.live_world.houses().iter().find(|h| h.entity_index == 1)
        .expect("the hidden carrier survives its source pass");
    assert!(!hidden.active && hidden.source_retained());
    assert_eq!(hidden.occupants, 1, "the later Archer enters the retained House");
    let entered = dead_session.mission.dynamic_residents()
        .find(|resident| resident.source_entity_index == tracked).unwrap();
    assert!(entered.active);
    assert_eq!((entered.action, entered.reset_counter), (36, 1));

    // The next real pass owns arena reclamation. A later resident cannot
    // address the removed carrier, including after the slot is reused.
    dead_session.step(PlayerCommand::default());
    assert!(!dead_session.mission.dynamic_residents()
        .find(|resident| resident.source_entity_index == tracked).unwrap().active,
        "the following Archer action-36 visit hides its row");
    assert!(!dead_session.live_world.houses().iter().any(|h| h.entity_index == 1),
        "the typed House must retire with its original source address");
    let late = dead_session.mission.spawn_house_resident(resident_position, 4, 33, 0)
        .expect("late Archer constructor").expect("available source slot");
    let dead_live_hash = dead_session.live_world_hash_v2();
    let dead_arena_hash = dead_session.mission.source_arena_hash_v1();
    assert!(apply_level1_source_effects(
        &mut dead_session.mission,
        &mut dead_session.live_world,
        &[SettlementEffect::TryEnterResident {
            resident_source_entity_index: late, house_source_entity_index: 1,
        }],
    ).expect("reclaimed House rejection").is_empty());
    assert_eq!(dead_session.live_world_hash_v2(), dead_live_hash);
    assert_eq!(dead_session.mission.source_arena_hash_v1(), dead_arena_hash);
    let replacement = dead_session.mission.source_slots()[1];
    let mut reused = replacement.class != 0
        && (replacement.class, replacement.model) != (HOUSE_CLASS, HOUSE_MODEL);
    if !reused {
        assert!(dead_session.mission.source_free_stack_for_test().contains(&1),
            "the reclaimed House address must be free or a different current source row: {replacement:?}");
    }
    let remaining = dead_session.mission.source_free_stack_for_test().len();
    for _ in 0..remaining {
        if reused { break; }
        reused = dead_session.mission.spawn_house_resident(resident_position, 4, 33, 0)
            .expect("normal source allocator").is_some_and(|slot| slot == 1);
    }
    assert!(reused, "the source allocator must actually reuse the reclaimed address");
    assert_eq!(dead_session.live_world.try_enter_resident(1), HouseResidentEntry::NotLive);
    assert_eq!(dead_session.live_world.enter_tracked_archer(1), HouseResidentEntry::NotLive);
    let reused_live_hash = dead_session.live_world_hash_v2();
    let reused_arena_hash = dead_session.mission.source_arena_hash_v1();
    assert!(apply_level1_source_effects(&mut dead_session.mission, &mut dead_session.live_world,
        &[SettlementEffect::TryEnterResident {
            resident_source_entity_index: late, house_source_entity_index: 1,
        }]).expect("reused non-House target rejection").is_empty());
    assert_eq!(dead_session.live_world_hash_v2(), reused_live_hash);
    assert_eq!(dead_session.mission.source_arena_hash_v1(), reused_arena_hash);

    // The production campaign routes the same action through its arena and
    // typed House owner. Exercise its actual scheduler as well as the legacy
    // NativeSession above, including the same-pass retained raw row.
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/settlement-20261105-integration/owner-closed-v6/level1"),
        PathBuf::from,
    );
    let mut campaign = CampaignSession::open(package, CampaignSelection::LEVEL1)
        .expect("qualified NightSpire package").simulation().clone();
    let house = *campaign.ordinary().houses().iter()
        .find(|h| h.entity_index == 1 && h.active).expect("NightSpire House 1");
    let house_handle = campaign.source_arena().handle(1).expect("live House source address");
    let player = campaign.state.entity_index;
    campaign.fixture_ordinary_mut().inject_house_damage(1, house.life + 1, player as i16)
        .expect("campaign House damage");
    campaign.step_outer_turn(PlayerCommand::default(), 0);
    let house = *campaign.ordinary().houses().iter().find(|h| h.entity_index == 1)
        .expect("campaign House has a death callback");
    assert_eq!(house.action, crate::house::HOUSE_REMOVE_ACTION);
    let archer = {
        let live = &mut campaign.session.state.live;
        let slot = live.arena.allocate_house_resident(1, 0,
            crate::world::settlement::HouseResidentRequest {
                position: house.position, model: 4, action: 33, attacker_entity_index: 0,
            }, &mut live.terrain).expect("campaign Archer allocation");
        assert!(slot > 1);
        let source = live.arena.objects.authored_class5.iter_mut()
            .find(|row| row.source_entity_index == slot).unwrap();
        source.action = 33;
        source.source_byte_3e = 0;
        source.word_0x96_150 = 1;
        source.actual_speed = 0;
        slot
    };
    campaign.step_outer_turn(PlayerCommand::default(), 0);
    let hidden = campaign.ordinary().houses().iter().find(|h| h.entity_index == 1)
        .expect("campaign House is retained through its removal pass");
    assert!(!hidden.active && hidden.source_retained());
    assert_eq!(hidden.occupants, 1, "campaign Archer writes the typed House owner");
    assert_eq!(campaign.entities()[1].source_dword_10(), hidden.occupants);
    let entered = campaign.world_objects().authored_class5().iter()
        .find(|source| source.source_entity_index == archer).expect("retained Archer");
    assert_eq!((entered.action, entered.dword_0x10), (36, 1));
    campaign.step_outer_turn(PlayerCommand::default(), 0);
    assert!(campaign.source_arena().resolve(house_handle).is_none(),
        "the actual following campaign pass reclaims the House generation");
    assert!(!campaign.ordinary().houses().iter().any(|h| h.entity_index == 1));
    let late_campaign_archer = {
        let live = &mut campaign.session.state.live;
        let slot = live.arena.allocate_house_resident(1, 0,
            crate::world::settlement::HouseResidentRequest {
                position: house.position, model: 4, action: 33, attacker_entity_index: 0,
            }, &mut live.terrain).expect("late campaign Archer allocation");
        let source = live.arena.objects.authored_class5.iter_mut()
            .find(|row| row.source_entity_index == slot).unwrap();
        source.action = 33;
        source.source_byte_3e = 0;
        source.word_0x96_150 = 1;
        source.actual_speed = 0;
        slot
    };
    let target = crate::native_world::creatures::archer::mc2::target_in_arena(
        campaign.source_arena(), 1);
    assert!(!target.is_some_and(|row| (row.class, row.model) == (HOUSE_CLASS, HOUSE_MODEL)),
        "the source address no longer identifies a House: {target:?}");
    campaign.step_outer_turn(PlayerCommand::default(), 0);
    let late = campaign.world_objects().authored_class5().iter()
        .find(|row| row.source_entity_index == late_campaign_archer)
        .expect("late campaign Archer remains live");
    assert_eq!(late.word_0x96_150, 0, "the real callback releases the reclaimed target");

}

#[test]
fn direct_session_action_51_applies_source_ordered_synthetic_build_planes() {
    let (package, closure) = fixture_paths();
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let mut world = NativeWorld::load_with_owner_cache(
        package,
        closure,
        private.join("generated/level1-unity-asset-cache"),
    )
    .expect("validated package M and owner cache");
    let footprint =
        CastleBuildFootprint::from_owner_cells(29, 2, 2, &[8, 4, 0xff, 0xff, 9, 2, 1, 6])
            .expect("synthetic action-51 BUILD");
    world.house_build_footprints.insert(29, footprint);
    let mut session = world.session();
    let position = Position {
        x: 100 << 8,
        y: 100 << 8,
        z: 20 * 32,
    };
    let start_x = 99_u8;
    let start_y = 99_u8;
    for row in 0..4_u8 {
        for column in 0..4_u8 {
            let index = terrain_index(
                start_x.wrapping_sub(1).wrapping_add(column),
                start_y.wrapping_sub(1).wrapping_add(row),
            );
            session.terrain.planes.ground_heights[index] = 10;
            session.terrain.planes.terrain_types[index] = 42;
            session.terrain.planes.angles[index] = 0;
            session.terrain.planes.shading[index] = 0;
        }
    }
    let mut house = session
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == 11)
        .copied()
        .expect("house 11");
    house.position = position;
    house.building_index = 29;
    house.action = crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION;
    house.max_life = 6;
    house.life = 6;
    house.owner_entity_index = session.state.entity_index;
    house.control_flags |= 1;
    session.live_world.initialize_builder_house(house).unwrap();
    let frozen_source_views =
        level1_turn_start_source_views(&session.mission, &session.state, &session.live_world);

    let sample = |terrain: &SessionTerrain| {
        [(0_u8, 0_u8), (0, 1), (1, 1)].map(|(column, row)| {
            let index = terrain_index(start_x.wrapping_add(column), start_y.wrapping_add(row));
            (
                terrain.planes.ground_heights[index],
                terrain.planes.terrain_types[index],
                terrain.planes.angles[index],
                terrain.planes.shading[index],
            )
        })
    };
    assert_eq!(sample(&session.terrain), [(10, 42, 0, 0); 3]);

    let first = session
        .live_world
        .step_house_source_slot(house.entity_index, &session.terrain);
    assert!(matches!(
        first.as_slice(),
        [HouseStepEvent::ConstructionPass { remaining: 5, .. }]
    ));
    assert!(session.process_house_events(&first, &frozen_source_views));
    let mid = sample(&session.terrain);
    assert_eq!(mid, [(12, 8, 145, 35), (12, 9, 129, 32), (13, 37, 1, 30)]);

    for expected_remaining in (1..=4).rev() {
        let events = session
            .live_world
            .step_house_source_slot(house.entity_index, &session.terrain);
        assert!(matches!(
            events.as_slice(),
            [HouseStepEvent::ConstructionPass { remaining, .. }]
                if *remaining == expected_remaining
        ));
        assert!(session.process_house_events(&events, &frozen_source_views));
    }
    let before_completion = sample(&session.terrain);
    assert_eq!(before_completion.map(|cell| cell.0), [24, 22, 26]);

    let completed = session
        .live_world
        .step_house_source_slot(house.entity_index, &session.terrain);
    assert!(matches!(
        completed.as_slice(),
        [HouseStepEvent::ConstructionCompleted { .. }]
    ));
    assert!(session.process_house_events(&completed, &frozen_source_views));
    let final_planes = sample(&session.terrain);
    assert_eq!(
        final_planes,
        [(24, 8, 145, 36), (22, 9, 129, 32), (26, 37, 1, 18)]
    );
    let live = session
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == 11)
        .copied()
        .expect("completed house 11");
    assert_eq!(live.action, crate::house::HOUSE_LIVE_ACTION);
    assert_eq!(live.owner_entity_index, session.state.entity_index);
    assert_eq!(live.control_flags & 1, 0);
    assert_eq!(session.terrain.mutation_sequence(), 6);
    assert!(matches!(
        session.pending_house_effects.as_slice(),
        [
            HouseStepEvent::ConstructionPass { remaining: 5, .. },
            HouseStepEvent::ConstructionPass { remaining: 4, .. },
            HouseStepEvent::ConstructionPass { remaining: 3, .. },
            HouseStepEvent::ConstructionPass { remaining: 2, .. },
            HouseStepEvent::ConstructionPass { remaining: 1, .. },
            HouseStepEvent::ConstructionCompleted { .. },
        ]
    ));
}

#[test]
fn house_action_53_interleaves_resident_and_height_rng_in_one_cell() {
    let mut boundary_20_rng = 3;
    assert_eq!(reduce_house_height(100, 10, &mut boundary_20_rng), 90);
    assert_eq!(
        boundary_20_rng, 37_570,
        "`rand % 0x32 == 20` consumes one draw"
    );
    let mut boundary_21_rng = 20;
    assert_eq!(reduce_house_height(100, 10, &mut boundary_21_rng), 108);
    assert_eq!(
        boundary_21_rng, 14_898,
        "`rand % 0x32 == 21` consumes the second draw"
    );
    let mut wrapping_rng = 29;
    assert_eq!(
        reduce_house_height(250, 1, &mut wrapping_rng),
        12,
        "the second branch truncates to the source byte"
    );
    assert_eq!(wrapping_rng, 20_859);
    let mut no_draw_rng = 0xabcd;
    assert_eq!(reduce_house_height(10, 10, &mut no_draw_rng), 0);
    assert_eq!(no_draw_rng, 0xabcd);

    let footprint =
        CastleBuildFootprint::from_owner_cells(99, 1, 1, &[0xff, 10]).expect("one-cell BUILD");
    let mut terrain = SessionTerrain {
        map_type: MapType::Night,
        planes: TerrainPlanes {
            terrain_types: vec![0; 65_536].into_boxed_slice(),
            ground_heights: vec![100; 65_536].into_boxed_slice(),
            shading: vec![0; 65_536].into_boxed_slice(),
            angles: vec![0; 65_536].into_boxed_slice(),
            secondary_heights: vec![0; 65_536].into_boxed_slice(),
            entity_indices: vec![0; 65_536].into_boxed_slice(),
        },
        terrain_rng: 39_663,
        mutation_sequence: 0,
        legacy_cave_interpolation: false,
        source_predicted_position: Default::default(),
        voxel: None,
    };
    let outcome = terrain
        .apply_house_removal(Position { x: 0, y: 0, z: 0 }, 2, 5, true, &footprint)
        .expect("synthetic action-53 pass");
    assert_eq!(outcome.final_occupants, 4);
    assert_eq!(outcome.final_rng, 62_591);
    assert_eq!(
        outcome.residents,
        [HouseRemovalResident {
            position: Position {
                x: 0,
                y: 0,
                z: 3_200
            },
            model: 13,
            action: 105,
        }]
    );
    assert_eq!(terrain.ground_heights()[0], 100);
    assert_eq!(terrain.mutation_sequence(), 1);
}

#[test]
fn direct_session_commits_house_action_53_trace_before_reclaim() {
    let (package, closure) = fixture_paths();
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load_with_owner_cache(
        package,
        closure,
        private.join("generated/level1-unity-asset-cache"),
    )
    .expect("validated package M and owner cache");
    let mut session = world.session();
    let initial_terrain_hash = session.terrain.deterministic_hash();
    session
        .live_world
        .inject_damage(11, 28_001, session.state.entity_index.cast_signed())
        .expect("fatal house damage");

    session.step(PlayerCommand::default());
    let dying = session
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == 11)
        .expect("house 11");
    assert!(dying.active);
    assert_eq!(dying.action, crate::house::HOUSE_REMOVE_ACTION);
    assert_eq!(
        session.terrain.mutation_sequence(),
        2,
        "the first source turn applies two action-0 village terrain effects"
    );

    session.step(PlayerCommand::default());
    let removed = session
        .live_world
        .houses()
        .iter()
        .find(|house| house.entity_index == 11)
        .expect("house 11 retained for deterministic history");
    assert!(!removed.active);
    assert_eq!(removed.occupants, 0);
    assert_eq!(removed.rng, world.entities()[11].entity_rng);
    assert_eq!(
        session.terrain.mutation_sequence(),
        3,
        "house removal follows the two source-ordered ambient mutations"
    );
    assert_ne!(session.terrain.deterministic_hash(), initial_terrain_hash);
    assert_eq!(
        session
            .pending_house_effects
            .iter()
            .filter_map(|event| match event {
                HouseStepEvent::ResidentRequested { model, action, .. } => Some((*model, *action)),
                _ => None,
            })
            .collect::<Vec<_>>(),
        [(4, 33), (12, 97)]
    );

    let mut replay = world.session();
    replay
        .live_world
        .inject_damage(11, 28_001, replay.state.entity_index.cast_signed())
        .expect("fatal replay damage");
    replay.step(PlayerCommand::default());
    replay.step(PlayerCommand::default());
    assert_eq!(replay.live_world, session.live_world);
    assert_eq!(replay.terrain, session.terrain);
    assert_eq!(replay.mission, session.mission);
    assert_eq!(replay.pending_house_effects, session.pending_house_effects);

    let mut exhausted = world.session();
    exhausted
        .live_world
        .inject_damage(11, 28_001, exhausted.state.entity_index.cast_signed())
        .expect("fatal house damage");
    let destruction_started = exhausted
        .live_world
        .step_house_source_slot(11, &exhausted.terrain);
    assert!(matches!(
        destruction_started.as_slice(),
        [HouseStepEvent::DestructionStarted { .. }]
    ));
    while exhausted
        .mission
        .spawn_house_resident(Position::default(), 4, 33, 152)
        .unwrap()
        .is_some()
    {}
    let live_before = exhausted.live_world.clone();
    let terrain_before = exhausted.terrain.clone();
    let mission_before = exhausted.mission.clone();
    let effects_before = exhausted.pending_house_effects.clone();
    let removal = exhausted
        .live_world
        .step_house_source_slot(11, &exhausted.terrain);
    let frozen_source_views =
        level1_turn_start_source_views(&exhausted.mission, &exhausted.state, &exhausted.live_world);
    assert!(!exhausted.process_house_events(&removal, &frozen_source_views));
    exhausted.live_world = live_before.clone();
    assert_eq!(exhausted.live_world, live_before);
    assert_eq!(exhausted.terrain, terrain_before);
    assert_eq!(exhausted.mission, mission_before);
    assert_eq!(exhausted.pending_house_effects, effects_before);
}

#[test]
fn native_session_dispatches_an_ordinary_castle_defender_from_action_zero_to_one() {
    let (package, closure) = fixture_paths();
    let world = NativeWorld::load(package, closure).expect("validated package M");
    let mut session = world.session();
    let controller_slot = session
        .mission
        .spawn_castle_defense_controller(
            Position {
                x: 100 << 8,
                y: 100 << 8,
                z: 384,
            },
            session.state.entity_index,
        )
        .expect("ordinary Level 1 source pool has a controller slot");
    assert_eq!(
        session.mission.castle_defense_controllers()[0].action_state,
        0
    );

    session.step(PlayerCommand::default());

    let controller = session
        .mission
        .castle_defense_controllers()
        .iter()
        .find(|controller| controller.source_entity_index == controller_slot)
        .unwrap();
    assert_eq!(controller.action_state, 1);
}

#[test]
fn level_two_direct_starting_spells_feed_requested_castle_route() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    assert!(
        inspection.campaign_castle_stage_footprints.contains_key(&1),
        "Castle public route requires the validated stage-1 BUILD footprint"
    );
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 requested-Castle session");
    session.select_campaign_entry_stage();
    let baseline_hash = session.campaign_state_hash();
    let baseline_shared_hash = session.shared_spells().reset_hash();
    let baseline_economy_hash = session.world_objects().reset_hash();
    let initial_shared = session.shared_spells().clone();

    assert_eq!(SOURCE_SPELL_INDEX_MAP[2], CASTLE_SPELL_FAMILY);
    let local_player = &session.shared_spells().local_player;
    assert_eq!(
        &local_player.enabled_spell_holders[..4],
        &[115, 116, 117, 118]
    );
    assert_eq!(session.world_objects().free_slot_count(), 881);
    let fire = session
        .context
        .spell_fire
        .as_ref()
        .expect("Level 2 spell-fire context");
    assert!(
        fire.holders
            .iter()
            .any(|holder| holder.model == CASTLE_SPELL_FAMILY)
    );
    let requested_cast = PlayerCommand {
        opcode: 6,
        argument_1: 2,
        flags: 0x40,
        argument_6: 17,
        argument_8: (-23_i16).cast_unsigned(),
        ..PlayerCommand::default()
    };
    session.state.actual_speed = 37;
    session.state.target_speed = 37;
    session.state.entity_fov = 29;
    let transferred_a4_byte = 7;
    {
        let mut shared = session.fixture_shared_spells_mut();
        let player_index = shared.player_entity.index;
        let player = shared
            .players
            .iter_mut()
            .find(|player| player.entity_index == player_index)
            .expect("qualified local Level 2 player row");
        player
            .type_str_164_auxiliary
            .as_mut()
            .expect("Level 2 player A4 carrier")
            .byte_0x154_340 = transferred_a4_byte;
        player.record[PLAYER_LEGACY_RECORD_BYTES + 16] = transferred_a4_byte;
        shared.local_player = player.clone();
    }
    session.step_outer_turn(requested_cast, 0);
    assert_eq!(
        session.world_objects().player_castle_entity_index(),
        0,
        "sub_5F660 arms the holder without a Castle relation"
    );
    assert!(
        session.world_objects().castle().is_none(),
        "the class-9 flyer is not the class-3 Castle root"
    );
    let flyer = session
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.active)
        .copied()
        .expect("successful holder callback creates a live Castle flyer");
    assert_eq!((flyer.source_class, flyer.source_model), (9, 10));
    let mut expected_launch_position = session.state.position;
    crate::move_entity(
        &mut expected_launch_position,
        session.state.yaw.wrapping_sub(512),
        0,
        256,
    );
    if session
        .canonical_terrain()
        .ground_height(expected_launch_position)
        > expected_launch_position.z
    {
        expected_launch_position = session.state.position;
    }
    expected_launch_position.z = expected_launch_position
        .z
        .wrapping_add(session.entities()[usize::from(session.state.entity_index)].array_fov());
    assert_eq!(
        flyer.position, expected_launch_position,
        "selected 0x40 uses the source left-hand displacement, strict terrain rollback, and live collision height"
    );
    assert_eq!(flyer.yaw, 17_i16.wrapping_add(session.state.yaw));
    assert_eq!(
        flyer.pitch,
        (-23_i16).wrapping_add(session.state.display_pitch),
        "sub_69AB0 wraps the parent A4 pitch word with the live display pitch"
    );
    let mut expected_axis_position = session.state.position;
    crate::move_entity(
        &mut expected_axis_position,
        17_i16.wrapping_add(session.state.yaw),
        0,
        4_096,
    );
    expected_axis_position.z = session
        .canonical_terrain()
        .ground_height(expected_axis_position);
    assert_eq!(
        flyer.axis_position, expected_axis_position,
        "sub_69AB0 derives the Castle target from the undisplaced parent position"
    );
    assert_eq!(flyer.source_subspell_index, 0);
    assert_eq!(flyer.source_mana, 9);
    assert_eq!(flyer.source_a4_byte_154, transferred_a4_byte);
    let local_player_after_launch = session
        .shared_spells()
        .players
        .iter()
        .find(|player| player.entity_index == session.state.entity_index)
        .expect("qualified local player remains materialized");
    assert_eq!(
        local_player_after_launch
            .type_str_164_auxiliary()
            .expect("Level 2 A4 carrier")
            .byte_0x154_340,
        0,
        "successful allocation transfers and clears the parent A4 byte"
    );
    assert_eq!(
        session
            .shared_spells()
            .activation_events()
            .iter()
            .filter(|event| matches!(
                event,
                FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::InitialCastleLaunch,
                    sound_id: 15,
                    ..
                }
            ))
            .count(),
        1,
        "successful sub_69AB0 allocation emits exactly one launch sound 15"
    );
    let player_actual_speed_after_callback = session.state.actual_speed;
    assert_ne!(player_actual_speed_after_callback, 0);
    assert_eq!(
        flyer.actual_speed,
        384_i16.wrapping_add(player_actual_speed_after_callback)
    );
    assert_eq!(flyer.minimum_speed, 384);
    assert_eq!((flyer.source_byte_43, flyer.source_byte_44), (3, 2));
    assert_eq!(flyer.target_castle_slot, 0);
    assert!(
        session
            .world_objects()
            .events()
            .iter()
            .all(|event| { !matches!(event, EconomyEvent::CastleBuilt { .. }) })
    );

    let request_family38_receipts = session
        .dispatch_events()
        .iter()
        .filter_map(|event| {
            if let Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleProjectile,
                ..
            } = event
            {
                Some((
                    *source_slot,
                    session.world_objects().slot_generation(*source_slot),
                ))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        request_family38_receipts.len(),
        1,
        "the live higher-slot Castle callback emits exactly one family38 receipt"
    );
    assert_eq!(
        request_family38_receipts[0].0, flyer.source_entity_index,
        "the receipt is bound to the allocated flyer source row"
    );
    assert!(!session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::CastleRoot,
            ..
        }
    )));

    // Source sub_66D00 spends the birth visit admitting the site. The
    // next callback takes a guided flight step, with the Castle allocated
    // only when a real landing predicate succeeds.
    let mut expected_flight = crate::spells::castle::CastleFlight {
        position: flyer.position,
        yaw: flyer.yaw,
        pitch: flyer.pitch,
        speed: flyer.actual_speed,
        minimum_speed: flyer.minimum_speed,
    };
    expected_flight.advance(flyer.axis_position);
    session.step_outer_turn(PlayerCommand::default(), 0);
    let moving_flyer = session.world_objects().castle_projectiles().iter()
        .find(|row| row.active && row.source_entity_index == flyer.source_entity_index)
        .expect("the first guided movement is clear of the ground and Castle");
    assert_eq!(moving_flyer.position, expected_flight.position);
    assert_eq!(moving_flyer.life, flyer.life - 1);
    assert!(session.world_objects().castle().is_none());

    let life_bound = moving_flyer.life + 1;
    for _ in 0..life_bound {
        session.step_outer_turn(PlayerCommand::default(), 0);
        if session.world_objects().castle().is_some() {
            break;
        }
        assert!(session.world_objects().castle_projectiles().iter().any(|row|
            row.active && row.source_entity_index == flyer.source_entity_index));
    }
    assert!(session.world_objects().castle_projectiles().iter().all(|row| !row.active));
    let landed = session.world_objects().castle().expect("a landed flyer allocates the seed");
    let root_slot = landed.source_entity_index;
    assert_eq!(session.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::DynamicArena { source_slot, kind: ArenaObjectKind::CastleRoot, .. }
            if *source_slot == root_slot)), root_slot > flyer.source_entity_index,
        "the source cursor visits a new Castle seed in the landing pass if its address lies ahead");
    if root_slot < flyer.source_entity_index {
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::DynamicArena { source_slot, kind: ArenaObjectKind::CastleRoot, .. }
                if *source_slot == root_slot)));
    }
    let root = session
        .world_objects()
        .castle()
        .expect("the landed flyer allocates a class-3/model-2 Castle seed");
    assert_eq!((root.source_class, root.source_model), (3, 2));
    assert_eq!(root.action, 5);
    assert_eq!(root.source_word_2e, 4);
    assert_eq!(root.level, 1);
    assert_eq!(
        session.world_objects().player_castle_entity_index(),
        root.source_entity_index,
        "the higher-slot root callback runs in the allocation pass and publishes its child relation"
    );
    assert!(session.dispatch_events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            kind: ArenaObjectKind::CastleChild,
            ..
        }
    )));
    assert!(
        session
            .world_objects()
            .events()
            .iter()
            .all(|event| { !matches!(event, EconomyEvent::CastleBuilt { .. }) })
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    let completed_root = session
        .world_objects()
        .castle()
        .expect("Castle seed remains live after construction child");
    assert_eq!(
        session.world_objects().player_castle_entity_index(),
        completed_root.source_entity_index,
        "sub_60480 publishes the relation only after child allocation"
    );
    assert_eq!(completed_root.action, 5);
    assert_eq!(completed_root.source_word_2e, 4);
    assert_eq!(
        (completed_root.shift_yaw, completed_root.shift_fov),
        (-8_192, 0x4000)
    );
    assert!(
        !session
            .world_objects()
            .events()
            .iter()
            .any(|event| matches!(event, EconomyEvent::CastleBuilt { .. }))
    );

    session.reset();
    assert_eq!(
        session.shared_spells().dynamic_pickups,
        initial_shared.dynamic_pickups
    );
    assert_eq!(session.shared_spells().players, initial_shared.players);
    assert_eq!(
        session.shared_spells().player_entities,
        initial_shared.player_entities
    );
    assert_eq!(
        session.shared_spells().local_player,
        initial_shared.local_player
    );
    assert_eq!(
        session.shared_spells().player_mana,
        initial_shared.player_mana
    );
    assert_eq!(
        session.shared_spells().spell_levels,
        initial_shared.spell_levels
    );
    assert_eq!(session.shared_spells().reset_hash(), baseline_shared_hash);
    assert_eq!(session.world_objects().reset_hash(), baseline_economy_hash);
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}

#[test]
fn level_two_castle_public_hands_apply_source_launch_displacement() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");

    for (label, assignment_opcode, flags, yaw, yaw_delta, orientation, height) in [
        ("left", Some(31_i8), 0x10_i8, 0, -512_i16, 1700, 132_i16),
        ("right", Some(32_i8), 0x20_i8, 512, 512_i16, 31, 187_i16),
        ("selected", None, 0x40_i8, 1024, -512_i16, 861, 93_i16),
    ] {
        let mut session = inspection
            .level2_reset_session()
            .expect("Level 2 Castle hand-displacement session");
        session.select_campaign_entry_stage();
        if let Some(opcode) = assignment_opcode {
            session.step_outer_turn(
                PlayerCommand {
                    opcode,
                    argument_1: CASTLE_SPELL_FAMILY.cast_signed(),
                    argument_2: 0,
                    ..PlayerCommand::default()
                },
                0,
            );
        }

        session.state.position = Position {
            x: 384,
            y: 62_080,
            z: 256,
        };
        session.state.yaw = yaw;
        session.state.actual_speed = 0;
        session.state.target_speed = 0;
        session.state.entity_fov = orientation;
        let owner = session.state.entity_index;
        session.session.state.live.arena.entities[usize::from(owner)].record[92..94]
            .copy_from_slice(&height.to_le_bytes());
        let mana = session.shared_spells().player_entity().mana;
        session.step_outer_turn(
            PlayerCommand {
                opcode: if assignment_opcode.is_none() { 6 } else { 0 },
                argument_1: if assignment_opcode.is_none() {
                    CASTLE_SPELL_FAMILY.cast_signed()
                } else {
                    0
                },
                flags,
                ..PlayerCommand::default()
            },
            0,
        );

        let flyer = session
            .world_objects()
            .castle_projectiles()
            .iter()
            .find(|projectile| projectile.active)
            .copied()
            .unwrap_or_else(|| panic!("{label} public hand allocates a live Castle flyer"));
        let mut expected = session.state.position;
        crate::move_entity(
            &mut expected,
            session.state.yaw.wrapping_add(yaw_delta),
            0,
            256,
        );
        if session.canonical_terrain().ground_height(expected) > expected.z {
            expected = session.state.position;
        }
        assert_ne!(session.state.entity_fov, height);
        expected.z = expected.z.wrapping_add(height);
        assert_eq!(
            flyer.position, expected,
            "{label} hand follows sub_68E50 displacement and adds the current source collision height"
        );
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(session.shared_spells().player_entity().mana, mana - 1000);
        assert_eq!(
            session
                .shared_spells()
                .activation_events()
                .iter()
                .filter(|event| matches!(
                    event,
                    FlightEvent::PrepareSound {
                        audio_site: crate::MissionAudioSite::InitialCastleLaunch,
                        sound_id: 15,
                        ..
                    }
                ))
                .count(),
            1,
            "{label} successful allocation emits one launch sound"
        );
    }
}

#[test]
fn level_two_castle_public_route_rejects_invalid_input_and_allocation_failures() {
    let package = level_two_fixture_path();
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection = NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
        .expect("qualified Level 2 gameplay component");
    let request = PlayerCommand {
        opcode: 6,
        argument_1: 2,
        flags: 0x40,
        ..PlayerCommand::default()
    };

    let mut no_cast = inspection
        .level2_reset_session()
        .expect("Level 2 flags-negative session");
    no_cast.select_campaign_entry_stage();
    no_cast.step_outer_turn(
        PlayerCommand {
            flags: 0,
            ..request
        },
        0,
    );
    assert_eq!(no_cast.world_objects().player_castle_entity_index(), 0);
    assert!(no_cast.world_objects().castle().is_none());
    assert!(
        no_cast
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active)
    );

    let mut missing_holder = inspection
        .level2_reset_session()
        .expect("Level 2 missing-holder session");
    missing_holder.select_campaign_entry_stage();
    let holder_index = missing_holder
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("family-2 holder")
        .index;
    {
        let mut shared = missing_holder.fixture_shared_spells_mut();
        shared
            .dynamic_pickups
            .retain(|holder| holder.index != holder_index);
        shared.local_player.enabled_spell_holders[usize::from(CASTLE_SPELL_FAMILY)] = 0;
        shared.players[0].enabled_spell_holders[usize::from(CASTLE_SPELL_FAMILY)] = 0;
    }
    let fire = missing_holder
        .context
        .spell_fire
        .as_mut()
        .expect("Level 2 spell-fire context");
    fire.enabled_holder_indices[usize::from(CASTLE_SPELL_FAMILY)] = 0;
    fire.selected_holder_index = 0;
    fire.holders
        .retain(|holder| holder.entity_index != holder_index);
    missing_holder.step_outer_turn(request, 0);
    assert_eq!(missing_holder.world_objects().player_castle_entity_index(), 0);
    assert!(missing_holder.world_objects().castle().is_none());
    assert!(
        missing_holder
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active)
    );

    let mut allocation_failed = inspection
        .level2_reset_session()
        .expect("Level 2 projectile-allocation failure session");
    allocation_failed.select_campaign_entry_stage();
    let baseline_hash = allocation_failed.campaign_state_hash();
    let holder_before = allocation_failed
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .cloned()
        .expect("family-2 holder");
    let word24_before = 0x1357_u16;
    let word36_before = 3_u16;
    {
        let mut shared_view = allocation_failed.fixture_shared_spells_mut();
        let holder = shared_view
            .dynamic_pickups
            .iter_mut()
            .find(|holder| holder.index == holder_before.index)
            .expect("family-2 holder for source word offsets");
        holder.record[40..42].copy_from_slice(&word24_before.to_le_bytes());
        holder.record[58..60].copy_from_slice(&word36_before.to_le_bytes());
    }
    let retained_a4_byte = 11;
    {
        let mut shared = allocation_failed.fixture_shared_spells_mut();
        let player_entity_index = shared.player_entity.index;
        let player = shared
            .players
            .iter_mut()
            .find(|player| player.entity_index == player_entity_index)
            .expect("qualified local Level 2 player row");
        player
            .type_str_164_auxiliary
            .as_mut()
            .expect("Level 2 player A4 carrier")
            .byte_0x154_340 = retained_a4_byte;
        player.record[PLAYER_LEGACY_RECORD_BYTES + 16] = retained_a4_byte;
        shared.local_player = player.clone();
    }
    allocation_failed.fixture_world_objects_mut().slots.free_slots.clear();
    allocation_failed.step_outer_turn(request, 0);
    assert_eq!(allocation_failed.world_objects().player_castle_entity_index(), 0);
    assert!(allocation_failed.world_objects().castle().is_none());
    assert!(
        allocation_failed
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active)
    );
    let holder_after = allocation_failed
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("family-2 holder remains after allocation failure");
    assert_eq!(holder_after.index, holder_before.index);
    // `sub_5F660`/`sub_68DE0` still arm the holder and charge through the
    // source mana-regeneration side effect; only the absent flyer is
    // rolled back by the failed NewEvent allocation.
    assert_eq!(
        holder_after.active_value,
        holder_after.activation_value as i16,
        "failed flyer allocation retains the fresh source countdown for retry"
    );
    let caster_after_failure = allocation_failed.shared_spells().player_entity();
    assert!(caster_after_failure.mana <= 0 || caster_after_failure.mana_regen <= -holder_after.max_mana,
        "the source charges before the failed allocation: mana={}, regen={}, price={}",
        caster_after_failure.mana, caster_after_failure.mana_regen, holder_after.max_mana);
    assert_eq!(
        u16::from_le_bytes([holder_after.record[40], holder_after.record[41]]),
        word24_before,
        "Castle action-6 must leave package word24 untouched"
    );
    assert_eq!(
        u16::from_le_bytes([holder_after.record[58], holder_after.record[59]]),
        word36_before - 1,
        "Castle action-6 decrements package word36 at bytes 58..60"
    );
    assert_eq!(
        allocation_failed
            .shared_spells()
            .local_player
            .type_str_164_auxiliary()
            .expect("Level 2 A4 carrier")
            .byte_0x154_340,
        retained_a4_byte,
        "failed NewEvent allocation leaves the source parent A4 byte untouched"
    );
    assert!(
        allocation_failed
            .shared_spells()
            .activation_events()
            .iter()
            .all(|event| !matches!(
                event,
                FlightEvent::PrepareSound {
                    audio_site: crate::MissionAudioSite::InitialCastleLaunch,
                    sound_id: 15,
                    ..
                }
            )),
        "failed NewEvent allocation emits no Castle launch sound"
    );
    allocation_failed.reset();
    assert_eq!(allocation_failed.campaign_state_hash(), baseline_hash);

    let mut site_rejected = inspection
        .level2_reset_session()
        .expect("Level 2 terrain-site rejection session");
    site_rejected.select_campaign_entry_stage();
    let blocked_tile = (0_u16..=u16::from(u8::MAX))
        .flat_map(|x| (0_u16..=u16::from(u8::MAX)).map(move |y| (x as u8, y as u8)))
        .find(|&(x, y)| {
            (0_u8..8).any(|row| {
                (0_u8..8).any(|column| {
                    site_rejected
                        .canonical_terrain()
                        .angle_flags(crate::Tile {
                            x: x.wrapping_sub(8).wrapping_add(column),
                            y: y.wrapping_sub(8).wrapping_add(row),
                        })
                        .cast_signed()
                        < 0
                })
            })
        })
        .expect("qualified Day terrain has a signed-negative site window");
    let blocked_position = Position {
        x: u16::from(blocked_tile.0) << 8,
        y: u16::from(blocked_tile.1) << 8,
        z: site_rejected.canonical_terrain().ground_height(Position {
            x: u16::from(blocked_tile.0) << 8,
            y: u16::from(blocked_tile.1) << 8,
            z: 0,
        }),
    };
    site_rejected.state.position = blocked_position;
    let site_holder_index = site_rejected
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("family-2 holder")
        .index;
    site_rejected.step_outer_turn(request, 0);
    let family38_receipts = site_rejected
        .dispatch_events()
        .iter()
        .filter_map(|event| {
            if let Mc2DispatchEvent::DynamicArena {
                source_slot,
                kind: ArenaObjectKind::CastleProjectile,
                ..
            } = event
            {
                Some(*source_slot)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert!(
        family38_receipts.is_empty(),
        "a blocked first flyer callback returns false without a DynamicArena receipt"
    );
    assert!(
        !site_rejected.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                kind: ArenaObjectKind::CastleRoot,
                ..
            }
        )),
        "a blocked first flyer cannot produce a same-call Castle root"
    );
    let hidden_projectile = site_rejected
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.site_rejected && !projectile.active)
        .copied()
        .expect("blocked flyer remains hidden until the next source prepass");
    let hidden_generation = site_rejected
        .world_objects()
        .slot_generation(hidden_projectile.source_entity_index);
    assert!(hidden_projectile.drawing_disabled);
    assert!(
        site_rejected
            .world_objects()
            .map_chains()
            .is_linked(hidden_projectile.source_entity_index),
        "DisableEntityDrawing leaves the map relation reserved"
    );
    assert!(
        !site_rejected
            .world_objects()
            .slots.free_slots
            .contains(&hidden_projectile.source_entity_index),
        "the hidden flyer slot is not reusable in the same pass"
    );
    assert_eq!(
        site_rejected
            .world_objects()
            .slot_generation(hidden_projectile.source_entity_index),
        hidden_generation,
        "the hidden row keeps its source generation before following-pass reclaim"
    );
    site_rejected.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(site_rejected.world_objects().player_castle_entity_index(), 0);
    assert!(site_rejected.world_objects().castle().is_none());
    assert!(
        site_rejected
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| projectile.source_entity_index
                != hidden_projectile.source_entity_index)
    );
    assert!(
        site_rejected
            .world_objects()
            .slots.free_slots
            .contains(&hidden_projectile.source_entity_index),
        "the following source prepass reclaims the hidden flyer"
    );
    assert!(
        !site_rejected
            .world_objects()
            .map_chains()
            .is_linked(hidden_projectile.source_entity_index)
    );
    let holder_projections = site_rejected
        .shared_spells()
        .holders
        .iter()
        .chain(site_rejected.shared_spells().dynamic_pickups.iter())
        .filter(|holder| holder.index == site_holder_index)
        .map(|holder| (holder.active_value, holder.record[50], holder.record[51]))
        .collect::<Vec<_>>();
    assert_eq!(holder_projections, vec![(0, 0, 0)]);
}

#[test]
fn level_two_castle_collector_cave_sound_and_damage_reach_source_consumers() {
    // Controlled Cave-route regression on the qualified Day package. The
    // collector is made by the real Castle constructor; terrain, travel,
    // target relation and damage mailbox are declared branch prerequisites.
    // This is scheduled consumer evidence, not a Cave mission playthrough.
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let player = session.state.entity_index;
    let position = session.state.position;
    session.state.actual_speed = 0;
    session.state.target_speed = 0;
    let root = session.fixture_world_objects_mut().build_castle(position, player).unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy.castle_at_mut(root).unwrap();
        castle.level = 1;
        castle.action = 4;
        castle.build_state = 0;
        castle.phase = 1; // Keep this pass's explicitly selected target.
        economy.maintain_castle_defenders(root);
    }
    let collector = session.world_objects().castle_at(root).unwrap().defender_slots[0];
    let source_position = Position {
        z: session.canonical_terrain().ground_height(position).wrapping_add(520),
        ..position
    };
    let target = session.fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(905, source_position, 0, 123, 300, 0)
        .unwrap() as u16;
    {
        let terrain = session.canonical_terrain_mut();
        terrain.map_type = MapType::Cave;
        terrain.planes.angles.fill(8);
        terrain.planes.secondary_heights.fill(255);
    }
    {
        let mut economy = session.fixture_world_objects_mut();
        let child = economy.castle_children.iter_mut()
            .find(|row| row.source_entity_index == collector).unwrap();
        child.position = source_position;
        // A neutral target takes the source's relation-mismatch branch:
        // no horizontal movement, but the common Cave settle tail still runs.
        child.target_sphere_slot = target;
        child.control_flags = 0;
        child.cave_collision_cooldown = 0;
        child.pending_attacker_entity_index = player;
        child.pending_damage = 1;
    }
    let listener = session.state.position;
    let cursor = session.effect_journal().records().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().all(|event|
        !matches!(event, Mc2DispatchEvent::Error { .. })), "{:?}", session.dispatch_events());
    assert_eq!(session.state.position, listener, "the controlled listener stays still");
    let sounds = session.effect_journal().records()[cursor..].iter().filter(|record|
        matches!(record.effect,
            crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                audio_site: crate::MissionAudioSite::CastleCollectorCave,
                entity_index, sound_id: 22, ..
            }) if entity_index == collector)).collect::<Vec<_>>();
    assert_eq!(sounds.len(), 1, "the source transition reaches client audio exactly once");
    let audio = sounds[0].audio.expect("collector sound is prepared for the actual client");
    assert_eq!(audio.play_type, 1);
    assert_eq!(audio.command.rate_delta_percent, 0);
    assert_eq!(audio.command.relative_z,
        i32::from(source_position.z) - i32::from(listener.z),
        "60D50 prepares sound before settling and copying the actor's position");
    let child = session.world_objects().castle_children().iter()
        .find(|row| row.source_entity_index == collector).unwrap();
    assert_ne!(child.position.z, source_position.z, "the scheduled settle actually ran");
    assert_eq!(child.pending_attacker_entity_index, 0, "60EA0 consumes nonlethal ownership");
    assert_eq!(session.shared_spells().global_special_state().damage_flash_ticks, 4,
        "the nonplayer A4 feedback reaches its actual global owner");
    let cursor = session.effect_journal().records().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(!session.effect_journal().records()[cursor..].iter().any(|record|
        matches!(record.effect,
            crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                entity_index, sound_id: 22, ..
            }) if entity_index == collector)), "the existing cooldown prevents repeat playback");
}

#[test]
fn level_two_castle_public_route_consumes_configured_build_footprint() {
    let spells = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/remc2-native-runtime/CD_Files/DATA/SPELLS.DAT"))
        .expect("actual owner SPELLS.DAT");
    assert_eq!(spells.len(), 26 * 80);
    for tier in 0_u8..3 {
        let offset = 2 * 80 + 2 + usize::from(tier) * 26;
        let row = &spells[offset..offset + 26];
        let profile = crate::spell_activation::spell_tier_profile(2, tier).unwrap();
        assert_eq!(profile.subspell_index, i32::from_le_bytes(row[0..4].try_into().unwrap()) as u16);
        assert_eq!(profile.max_mana, i32::from_le_bytes(row[4..8].try_into().unwrap()));
        assert_eq!(profile.mana_regen, i32::from_le_bytes(row[8..12].try_into().unwrap()));
        assert_eq!(profile.word_0x30, u16::from_le_bytes(row[22..24].try_into().unwrap()));
        assert_eq!(row[24], tier, "the controller coefficient is this owner row's life byte");
    }
    let initial = installed_level_two_session_with_gameplay();
    let mut results = Vec::new();
    for material in [0x10_u8, 0x11] {
        let mut session = initial.clone();
        let mut cells = vec![0xff; 8 * 8 * 2];
        for cell in cells.chunks_exact_mut(2) {
            cell.copy_from_slice(&[material, 4]);
        }
        let footprint = CastleBuildFootprint::from_owner_cells(1, 8, 8, &cells)
            .expect("controlled valid stage-one BUILD binding");
        assert!(session.fixture_world_objects_mut().set_castle_stage_footprint(1, footprint));
        session.select_campaign_entry_stage();
        let sound_cursor = session.effect_journal().records().len();
        session.step_outer_turn(PlayerCommand {
            opcode: 6,
            argument_1: 2,
            flags: 0x40,
            ..PlayerCommand::default()
        }, 0);
        assert!(session.world_objects().castle_projectiles().iter().any(|row| {
            (row.source_class, row.source_model) == (9, 10)
        }), "the ordinary hand input must allocate the Castle flyer");
        let mut saw_construction_child = false;
        let mut saw_prepared_sound = false;
        for _ in 0..128 {
            saw_construction_child |= session.world_objects().castle_children().iter()
                .any(|child| child.active && child.model == 42 && child.action == 44);
            if !saw_prepared_sound && let Some(root) = session.world_objects().castle() {
                for record in &session.effect_journal().records()[sound_cursor..] {
                    if matches!(record.effect,
                        crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                            entity_index, sound_id: 10, ..
                        }) if entity_index == root.source_entity_index)
                    {
                        let audio = record.audio.expect("Castle construction prepares client audio");
                        assert_eq!(audio.play_type, 1);
                        assert_eq!(audio.command.relative_x,
                            i32::from(root.position.x) - i32::from(session.state.position.x));
                        assert_eq!(audio.command.relative_y,
                            i32::from(root.position.y) - i32::from(session.state.position.y));
                        saw_prepared_sound = true;
                    }
                }
            }
            if session.world_objects().castle().is_some_and(|root| {
                (root.level, root.action, root.build_state) == (1, 4, 0)
            }) {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        let root = session.world_objects().castle().expect("public cast creates the real root");
        assert_eq!((root.level, root.action, root.build_state), (1, 4, 0));
        assert_eq!(root.source_id_entity_index, session.state.entity_index);
        assert!(saw_construction_child, "the actual model-42 child consumes BUILD");
        assert!(saw_prepared_sound, "construction sound reaches the prepared client journal");
        results.push((root.anchor_position, session.canonical_terrain().planes().terrain_types.clone()));
    }
    assert_eq!(results[0].0, results[1].0, "only the BUILD material varies");
    assert_ne!(results[0].1, results[1].1,
        "the configured BUILD binding must affect the live construction terrain");
}

#[test]
fn public_castle_build_buries_authored_dolmen_and_reclaims_its_consumers() {
    use crate::campaign::{
        CampaignSession,
        schedule::{CurrentOccupant, ScheduleReceipt},
        spec::CampaignSelection,
    };
    use crate::native_world::source_target;

    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/ribbon-20261104-integration/group-zero-owner-package-v4/level2");
    let features = crate::mission_content::authored_feature::parse_authored_features(
        &std::fs::read(package.join("authored-level.bin")).unwrap(),
    ).unwrap();
    let feature = features[411];
    assert_eq!((feature.kind, feature.subtype, feature.activation_group, feature.tile_x, feature.tile_y),
        (2, 2, 0, 148, 209));
    let mut game = CampaignSession::open(package, CampaignSelection::LEVEL2)
        .expect("the unchanged whole Level2 campaign opens");
    let original = game.simulation().source_arena().handle(108).unwrap();
    let baseline = game.simulation().ordinary().dolmens().iter()
        .find(|row| row.entity().index == 108).unwrap().entity().clone();
    assert_eq!((baseline.class, baseline.model, baseline.action), (2, 2, 6));
    let player = game.simulation().state.entity_index;
    assert_ne!(baseline.source_id, player, "57390 preserves same-ID scenery");
    assert!(game.simulation().source_arena().map_chains.is_linked(108));
    assert!(game.simulation().campaign_entity_presentations(game.simulation().state.yaw)
        .unwrap().iter().any(|dto| dto.entity_index == 108 && dto.position == baseline.position));

    // Declared carried Castle and player funding; all scenery, terrain,
    // source allocator, NPCs and construction timers retain their defaults.
    assert_eq!(game.rebuild_for_spell_carry(&[2], Some(2)).unwrap(), Some(2));
    let sim = game.simulation_mut();
    assert_eq!(sim.source_arena().handle(108), Some(original));
    assert!(sim.world_objects().castle_for_owner(player).is_none());
    let player_handle = sim.source_arena().handle(player).unwrap();
    let footprint = sim.world_objects().castle_stage_footprints.get(&1)
        .expect("the live campaign binds its actual retained BUILD1").clone();
    assert_eq!((footprint.width, footprint.height), (8, 8));
    {
        let live = &mut sim.session.state.live;
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.max_mana = 20_000;
        parent.record[144..148].copy_from_slice(&20_000_i32.to_le_bytes());
        parent.set_mana(20_000);
        parent.set_mana_regen(0);
        let parent = parent.clone();
        live.shared_spells.sync_player_entity_from_authority(&parent);
        live.shared_spells.player_mana = parent.mana;
        live.shared_spells.caster.mana = parent.mana;
        live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = parent.mana; }
    }
    let ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 2).unwrap() as i8;
    game.step(PlayerCommand { opcode: 31, argument_1: ui, argument_2: 0, ..Default::default() }, 0);
    let sim = game.simulation();
    assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    let holder = sim.shared_spells().local_player().enabled_spell_holders[2];
    let holder_handle = sim.source_arena().handle(holder).unwrap();
    let holder_row = sim.shared_spells().pickup(holder).unwrap();
    let price = holder_row.max_mana;
    assert!(price > 0 && sim.entities()[usize::from(player)].mana >= price);
    assert_eq!(sim.session.state.live.core.context.spell_fire.as_ref().unwrap().left_holder_index, holder);
    assert_eq!((sim.entities()[usize::from(player)].class, sim.entities()[usize::from(player)].model), (3, 0));

    // One fixed near-vertical public shot. The left-hand offset is selected
    // by the actual 0x10 activation; do not pre-stage the direction bits.
    let hand_yaw = (0_i16.wrapping_sub(sim.shared_spells().beyond_sight_auxiliary().next_entity)
        .wrapping_sub(512)) & 2047;
    // House11's source extents reject the Dolmen center. Two tiles north
    // clears its inclusive 5,248-unit site radius while BUILD1 still spans
    // the Dolmen's unmodified map cell.
    let mut target = baseline.position;
    target.y = target.y.wrapping_sub(512);
    let mut origin = target;
    crate::move_entity(&mut origin, hand_yaw.wrapping_add(1024), 0, 256);
    let ground = sim.canonical_terrain().ground_height(origin)
        .max(sim.canonical_terrain().ground_height(target));
    origin.z = ground.wrapping_add(sim.profile().ground_clearance);
    let mut muzzle = origin;
    crate::move_entity(&mut muzzle, hand_yaw, 0, 256);
    assert!(sim.canonical_terrain().ground_height(muzzle) <= origin.z);
    assert!(!sim.world_objects().castle_projectile_site_blocked(muzzle, sim.entities(), sim.canonical_terrain()),
        "the real first-visit Castle site admits this declared shot");
    assert_eq!(crate::resolve_legacy_movement(&mut crate::FlightState::default(), origin, origin,
        sim.profile(), sim.canonical_terrain()), crate::MovementResolution::Accept(origin));
    game.simulation_mut().set_entity_position(player, origin).unwrap();
    let mut no_cast = game.clone();

    let (mut flyer, mut root, mut child) = (None, None, None);
    let (mut paid, mut hidden_turn, mut landed_root) = (false, None, false);
    let mut burial = Vec::new();
    let mut elapsed = 0;
    for turn in 0..128 {
        if turn == 0 { game.simulation_mut().set_level2_player_aim_for_test(0, 512); }
        crate::native_world::economy::test_support::watch_castle_burial(original);
        game.step(PlayerCommand { flags: if turn == 0 { 0x10 } else { 0 }, ..Default::default() }, 0);
        burial.extend(crate::native_world::economy::test_support::take_castle_burial());
        elapsed += 1;
        let sim = game.simulation();
        assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "ordinary Castle source turn {turn}: {:?}", sim.dispatch_events());
        for row in sim.world_objects().castle_projectiles().iter().filter(|row|
            row.active && row.owner_entity_index == player && row.holder_entity_index == holder) {
            let handle = sim.source_arena().handle(row.source_entity_index).unwrap();
            if let Some((old, _)) = flyer { assert_eq!(old, handle); }
            else { flyer = Some((handle, *row)); }
        }
        if let Some(castle) = sim.world_objects().castle().filter(|row| row.active && row.owner_entity_index == player) {
            let handle = sim.source_arena().handle(castle.source_entity_index).unwrap();
            if let Some(old) = root { assert_eq!(old, handle); } else { root = Some(handle); }
            if let Some((flyer_handle, _)) = flyer
                && sim.world_objects().slot_generation(flyer_handle.source_slot) == flyer_handle.generation
                && let Some(row) = sim.world_objects().castle_projectiles().iter().find(|row|
                    row.source_entity_index == flyer_handle.source_slot && row.drawing_disabled)
            {
                let (expected_root, _) = crate::native_world::castle_root_positions(
                    sim.canonical_terrain(), &footprint, row.position);
                assert_eq!((castle.position.x, castle.position.y), (expected_root.x, expected_root.y),
                    "the real flyer landing produces this root address");
                landed_root = true;
            }
            for row in sim.world_objects().castle_children().iter().filter(|row|
                row.active && row.source_class == 10 && row.model == 42 && row.action == 44
                    && row.parent_entity_index == castle.source_entity_index) {
                let handle = sim.source_arena().handle(row.source_entity_index).unwrap();
                if let Some((old, _)) = child { assert_eq!(old, handle); }
                else { child = Some((handle, *row)); }
            }
        }
        for receipt in sim.cf10_production_schedule_receipts() {
            let ScheduleReceipt::EpilogueCompleted { slot, original: before,
                current: CurrentOccupant::Known { selector: after, .. }, .. } = receipt else { continue };
            if slot != player { continue; }
            if let (Some(before), Some(after)) = (before.observed_player_resources(), after.observed_player_resources()) {
                paid |= before.0 == player_handle && after.0 == player_handle && before.2 <= -price
                    && after.1 == before.1.wrapping_add(before.2).clamp(0, after.3)
                    && before.1 - after.1 >= price;
            }
        }
        if sim.source_arena().handle(108) == Some(original) && sim.entities()[108].drawing_disabled() {
            hidden_turn = Some(turn);
            break;
        }
    }
    let (flyer_handle, flyer_row) = flyer.expect("the paid public hand produced the real Castle flyer");
    let root = root.expect("the real flyer landed into an owned Castle root");
    let (child_handle, child_row) = child.expect("the same root produced the 10/42 BUILD child");
    assert_eq!((flyer_row.source_class, flyer_row.source_model, flyer_row.source_word_96), (9, 10, 0));
    assert_eq!((child_row.parent_entity_index, child_row.id_entity_index, child_row.cave_collision_cooldown),
        (root.source_slot, player, 1));
    assert_ne!(child_row.control_flags & 0x10000, 0);
    assert!(burial.iter().any(|receipt| receipt.child == child_handle
        && receipt.watched == original && receipt.stage == 1
        && receipt.cell == (feature.tile_x as u8, feature.tile_y as u8)
        && receipt.owner == player && receipt.flags_before & 0x400 == 0
        && receipt.flags_after & 0x400 != 0),
        "the actual BUILD cell hides this exact original generation: {burial:?}");
    let cx = (child_row.position.x.wrapping_add(128) >> 8) as u8;
    let cy = (child_row.position.y.wrapping_add(128) >> 8) as u8;
    assert!((0..footprint.width).any(|n| cx.wrapping_sub(footprint.width / 2).wrapping_add(n) == feature.tile_x as u8)
        && (0..footprint.height).any(|n| cy.wrapping_sub(footprint.height / 2).wrapping_add(n) == feature.tile_y as u8),
        "the actual child BUILD1 footprint contains the original Dolmen");
    assert!(paid && landed_root && hidden_turn.is_some(), "real payment, flyer landing and BUILD hide: flyer={flyer_handle:?} root={root:?} child={child_handle:?}");
    let sim = game.simulation();
    assert!(sim.source_arena().map_chains.is_linked(108), "hidden source remains linked until the following pass");
    let receipts = sim.cf10_production_schedule_receipts();
    let child_callback = receipts.iter().position(|receipt| matches!(receipt,
        ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == child_handle.source_slot))
        .expect("the actual BUILD child ran on the hiding turn");
    let dolmen_callback = receipts.iter().position(|receipt| matches!(receipt,
        ScheduleReceipt::CallbackCompleted { slot: 108, .. }))
        .expect("the original Dolmen still receives its ordinary source callback");
    let (dolmen_tail, previous_phase) = receipts.iter().enumerate().find_map(|(index, receipt)| {
        let ScheduleReceipt::EpilogueCompleted { slot: 108, original, .. } = receipt else { return None };
        original.observed_phase().map(|phase| (index, phase))
    }).expect("the original Dolmen receives its common phase tail");
    assert_ne!(child_handle.source_slot, 108);
    if child_handle.source_slot < 108 {
        assert!(child_callback < dolmen_callback && dolmen_callback < dolmen_tail,
            "a same-pass hidden Dolmen still runs its later callback and tail");
    } else {
        assert!(dolmen_callback < dolmen_tail && dolmen_tail < child_callback,
            "an earlier Dolmen runs its callback and tail before the BUILD child");
    }
    let typed = sim.ordinary().dolmens().iter().find(|row| row.entity().index == 108).unwrap().entity();
    let raw = &sim.entities()[108];
    assert_eq!((typed.phase, raw.phase, raw.record_bytes()[66]),
        (previous_phase.wrapping_add(1), previous_phase.wrapping_add(1), previous_phase.wrapping_add(1)),
        "the reached callback advances the same typed and raw source phase once");
    assert!(!sim.campaign_entity_presentations(sim.state.yaw).unwrap().iter().any(|dto| dto.entity_index == 108));

    game.step(PlayerCommand::default(), 0);
    elapsed += 1;
    let sim = game.simulation();
    assert!(sim.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    assert_ne!(sim.source_arena().handle(108), Some(original), "following pass reclaims the original incarnation");
    assert!(sim.source_arena().resolve(original).is_none());
    assert!(!sim.ordinary().dolmens().iter().any(|row| row.entity().index == 108 && row.entity().active),
        "no retired typed Dolmen may schedule old contact");
    assert!(!sim.dispatch_events().iter().any(|event| matches!(event,
        Mc2DispatchEvent::Dolmen { step, .. } if step.source_slot == 108)));
    if sim.source_arena().handle(108).is_none() {
        assert!(!sim.source_arena().map_chains.is_linked(108));
        assert!(!sim.source_arena().map_chains.entity_chain(feature.tile_x as u8, feature.tile_y as u8)
            .contains(&108), "ordinary map discovery cannot find the retired Dolmen");
        let live = &sim.session.state.live;
        // A nonzero fixed source address remains readable after 57F20.
        // It must now expose the cleared physical packet, never the old
        // allocated Dolmen identity or an obsolete typed carrier.
        let raw = &sim.entities()[108];
        let current = source_target::read(sim.source_arena(),
            source_target::Context::from_ordinary(&live.goats, &live.ordinary), 108)
            .unwrap().expect("the retained physical source packet remains readable");
        assert_eq!((raw.active, raw.class, raw.record_bytes()[67]), (false, 0, 0));
        assert_eq!((current.slot, current.source_id, current.active, current.class,
            current.model, current.position, current.life, current.control_flags),
            (raw.index, raw.source_id, raw.active, raw.class, raw.model,
                raw.position, raw.life, raw.control_flags));
        assert!(sim.source_arena().objects.free_source_slots().contains(&108),
            "the actual allocator owns the reclaimed address");
        assert!(!sim.campaign_entity_presentations(sim.state.yaw).unwrap().iter().any(|dto| dto.entity_index == 108));
    }
    for turn in 0..elapsed {
        if turn == 0 { no_cast.simulation_mut().set_level2_player_aim_for_test(0, 512); }
        no_cast.step(PlayerCommand::default(), 0);
        assert!(no_cast.simulation().dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(no_cast.simulation().source_arena().handle(108), Some(original));
    assert!(!no_cast.simulation().entities()[108].drawing_disabled());
    game.reset();
    let sim = game.simulation();
    let restored = sim.ordinary().dolmens().iter().find(|row| row.entity().index == 108).unwrap().entity();
    assert_eq!((restored.position, restored.phase, restored.control_flags),
        (baseline.position, baseline.phase, baseline.control_flags));
    let raw = &sim.entities()[108];
    assert_eq!((raw.position, raw.phase, raw.control_flags),
        (baseline.position, baseline.phase, baseline.control_flags));
    let live = &sim.session.state.live;
    assert_eq!(source_target::read(sim.source_arena(), source_target::Context::from_ordinary(
        &live.goats, &live.ordinary), 108).unwrap().unwrap().position, baseline.position);
    assert!(sim.campaign_entity_presentations(sim.state.yaw).unwrap().iter().any(|dto| dto.entity_index == 108 && dto.position == baseline.position));
}

#[test]
fn level_two_castle_controller_exhaustion_keeps_constructed_prefix() {
    let mut session = installed_level_two_session_with_gameplay();
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand {
        opcode: 6,
        argument_1: 2,
        flags: 0x40,
        ..PlayerCommand::default()
    }, 0);
    for _ in 0..128 {
        if session.world_objects().castle().is_some_and(|root| {
            (root.level, root.action, root.build_state) == (1, 4, 0)
        }) {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let root = session.world_objects().castle().expect("public cast creates a root");
    assert_eq!((root.level, root.action, root.build_state), (1, 4, 0));
    let root_handle = session.session.state.live.arena.handle(root.source_entity_index).unwrap();

    // Controlled source-visit prerequisites: stage two has a tier-two
    // controller coefficient and only two allocator slots. The actual
    // constructor must commit model42 and one of four model79 controllers.
    let free = session.world_objects().slots.free_slots.clone();
    assert!(free.len() >= 2);
    {
        let mut economy = session.fixture_world_objects_mut();
        assert!(economy.set_castle_controller_coefficient_for_owner(root.owner_entity_index, 2, 2));
        {
            let staged_root = economy.castle_at_mut(root.source_entity_index).unwrap();
            // 5FA70 case 0 enters 60480 and upgrades to stage two.
            // Case 3 reconstructs the current stage via 5FBD0.
            staged_root.action = 5;
            staged_root.build_state = 0;
            staged_root.source_word_2e = 0;
        }
        let _ = economy.exhaust_new_event_capacity_for_test();
        economy.slots.free_slots = free[free.len() - 2..].to_vec();
        assert!(economy.step_castle_action(root.source_entity_index));
    }
    let staged = session.world_objects().castle_at(root.source_entity_index).unwrap();
    assert_eq!((staged.level, staged.build_state, staged.controller_chain_count), (2, 4, 1));
    let child_slot = staged.construction_slot;
    let controller_slot = staged.controller_chain_head;
    assert_eq!(staged.controller_chain_tail, controller_slot);
    assert_ne!(child_slot, controller_slot);
    assert!(session.world_objects().slots.free_slots.is_empty());
    let child = session.world_objects().castle_children().iter()
        .find(|row| row.active && row.source_entity_index == child_slot).unwrap();
    assert_eq!((child.model, child.action, child.parent_entity_index), (42, 44, root.source_entity_index));
    let controller = session.world_objects().castle_children().iter()
        .find(|row| row.active && row.source_entity_index == controller_slot).unwrap();
    assert_eq!((controller.model, controller.action, controller.source_byte_43), (79, 0x56, 2));
    assert_eq!((controller.chain_previous_slot, controller.chain_next_slot), (root.source_entity_index, 0));
    assert_eq!(session.session.state.live.arena.handle(root.source_entity_index), Some(root_handle));
    // Restoring capacity cannot silently complete a failed controller prefix:
    // source 613D0 stops on allocation failure rather than scheduling retry.
    session.fixture_world_objects_mut().slots.free_slots = free[..free.len() - 2].to_vec();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.world_objects().castle_at(root.source_entity_index).unwrap().controller_chain_count, 1);
}

#[test]
fn level_two_castle_upgrade_fixed_target_and_product_failure_controls() {
    let mut session = installed_level_two_session_with_gameplay();
    session.select_campaign_entry_stage();
    session.step_outer_turn(PlayerCommand {
        opcode: 6, argument_1: 2, flags: 0x40, ..PlayerCommand::default()
    }, 0);
    for _ in 0..128 {
        if session.world_objects().castle().is_some_and(|root| {
            (root.level, root.action, root.build_state) == (1, 4, 0)
        }) { break; }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    let root = session.world_objects().castle().expect("public cast creates the Castle");
    assert_eq!((root.level, root.action, root.build_state), (1, 4, 0));
    let holder = session.shared_spells().local_player.enabled_spell_holders[2];
    // The following direct flyer and root mutation are controlled failure
    // prerequisites. Ordinary paid tier production is covered by the public
    // route below; these controls isolate the later fixed-address callback.
    let flyer = session.fixture_world_objects_mut().spawn_castle_projectile(
        root.position, root.owner_entity_index, holder, 0, 0, 0,
    ).expect("controlled upgrade flyer");
    let shape = crate::combat::area::Shape {
        vertical_offset: root.shift_yaw, half_width: root.shift_pitch,
        half_depth: root.shift_roll, half_height: root.shift_fov,
    };
    let mut exhausted = session.clone();
    let free = exhausted.world_objects().slots.free_slots.clone();
    assert!(!free.is_empty());
    let original_life = exhausted.world_objects().castle_projectiles().iter()
        .find(|row| row.source_entity_index == flyer).unwrap().life;
    let _ = exhausted.fixture_world_objects_mut().exhaust_new_event_capacity_for_test();
    let visit = {
        let live = &mut exhausted.session.state.live;
        live.arena.objects.step_castle_projectile_slot_with_target(
            flyer, &live.arena.entities, &live.terrain, Some((root.position, shape)),
        )
    };
    assert!(visit.live, "failed NewEvent keeps the actual flyer for retry");
    assert_eq!(visit.clear_holder_owner, Some(root.owner_entity_index));
    assert_eq!(exhausted.world_objects().castle_projectiles().iter()
        .find(|row| row.source_entity_index == flyer).unwrap().life, original_life,
        "a collision retry does not decrement the source flight lifetime");
    exhausted.fixture_world_objects_mut().slots.free_slots.push(*free.last().unwrap());
    let visit = {
        let live = &mut exhausted.session.state.live;
        live.arena.objects.step_castle_projectile_slot_with_target(
            flyer, &live.arena.entities, &live.terrain, Some((root.position, shape)),
        )
    };
    assert!(!visit.live && visit.clear_holder_owner.is_none());
    assert!(exhausted.world_objects().castle_children().iter().any(|child| {
        child.active && child.model == 43 && child.id_entity_index == root.owner_entity_index
    }), "restored capacity permits the actual model43 product");

    let mut reused = session.clone();
    let replacement_position = Position { x: root.position.x.wrapping_add(256), ..root.position };
    let visit = {
        let live = &mut reused.session.state.live;
        live.arena.objects.step_castle_projectile_slot_with_target(
            flyer, &live.arena.entities, &live.terrain, Some((replacement_position, shape)),
        )
    };
    assert!(!visit.live);
    let product = reused.world_objects().castle_children().iter().find(|child| {
        child.active && child.model == 43 && child.id_entity_index == root.owner_entity_index
    }).expect("current target replacement receives the flight contact");
    assert_eq!(product.position, replacement_position,
        "66B30 observes the current fixed-slot target, not a cached Castle pose");

    // Controlled changed-relation case: the owner now points at a genuine
    // newly allocated sphere record. The ordinary numeric product callback
    // must write that current physical row, not the original Castle root.
    let product_slot = product.source_entity_index;
    let mut changed = reused.clone();
    let particle = changed.session.definition.presentation.particles[41];
    assert!(changed.fixture_world_objects_mut().bind_castle_upgrade_particle(product_slot, &particle));
    crate::native_world::source_target::bind_castle_upgrade_record(
        &mut changed.session.state.live.arena, product_slot, &particle,
    ).expect("controlled product has the actual particle41 binding");
    let sphere_slot = changed.fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, replacement_position, 0, 0x1234, 300, 0)
        .and_then(|slot| u16::try_from(slot).ok())
        .expect("controlled current replacement record");
    {
        let mut economy = changed.fixture_world_objects_mut();
        let sphere = economy.spheres.iter_mut()
            .find(|row| row.source_entity_index == sphere_slot).unwrap();
        sphere.position = replacement_position;
        sphere.collision_yaw = (particle.rotation_speed / 2) as i16;
        sphere.collision_pitch = 512;
        sphere.collision_roll = 512;
        sphere.collision_fov = 512;
    }
    let old_root_mailbox = {
        let root = changed.world_objects().castle_at(root.source_entity_index).unwrap();
        (root.source_word_7c, root.source_word_80)
    };
    changed.session.state.live.core.players.iter_mut()
        .find(|player| player.entity_index == root.owner_entity_index).unwrap()
        .record[42..44].copy_from_slice(&sphere_slot.to_le_bytes());
    assert!(changed.step_dynamic_arena(0, product_slot, ArenaObjectKind::CastleChild));
    let current = &changed.session.state.live.arena.entities[usize::from(sphere_slot)].record;
    assert_eq!(u16::from_le_bytes([current[128], current[129]]), 10);
    assert_eq!(u16::from_le_bytes([current[132], current[133]]), root.owner_entity_index);
    let root_after = changed.world_objects().castle_at(root.source_entity_index).unwrap();
    assert_eq!((root_after.source_word_7c, root_after.source_word_80), old_root_mailbox);

    let mut missing = session.clone();
    missing.fixture_world_objects_mut().castle_at_mut(root.source_entity_index).unwrap().active = false;
    let visit = {
        let live = &mut missing.session.state.live;
        live.arena.objects.step_castle_projectile_slot_with_target(
            flyer, &live.arena.entities, &live.terrain, Some((root.position, shape)),
        )
    };
    assert!(!visit.live, "a freed fixed target record can still land its model43 product");
    let product = missing.world_objects().castle_children().iter().find(|child| {
        child.active && child.model == 43 && child.id_entity_index == root.owner_entity_index
    }).copied().expect("source landing does not require a live Castle root");
    assert_eq!(product.parent_entity_index, 0);
    assert!(missing.fixture_world_objects_mut().step_castle_child_terminal_slot(product.source_entity_index));
    assert_eq!(missing.world_objects().castle_upgrade_product_missing_root_owner(product.source_entity_index),
        Some(root.owner_entity_index), "389F0 must release the owner's current holder on miss");
}

#[test]
fn level_two_castle_public_route_retries_root_and_child_failures_and_upgrades() {
    let request = PlayerCommand {
        opcode: 6,
        argument_1: 2,
        flags: 0x40,
        ..PlayerCommand::default()
    };

    let mut root_failed = installed_level_two_session_with_gameplay();
    root_failed.select_campaign_entry_stage();
    root_failed.step_outer_turn(request, 0);
    let free_slots = root_failed.world_objects().slots.free_slots.clone();
    root_failed.fixture_world_objects_mut().slots.free_slots.clear();
    let mut free_before_root_tick = Vec::new();
    for _ in 0..32 {
        // Other live source actors can be reclaimed between outer turns.
        // In this owner package Bee 46 is reclaimed before the Castle flyer
        // lands, so keep the failure prerequisite exhausted on each turn.
        root_failed.fixture_world_objects_mut().slots.free_slots.clear();
        free_before_root_tick = root_failed.world_objects().slots.free_slots.clone();
        root_failed.step_outer_turn(PlayerCommand::default(), 0);
        if root_failed.world_objects().castle().is_some() {
            break;
        }
    }
    assert_eq!(root_failed.world_objects().player_castle_entity_index(), 0);
    assert!(
        root_failed.world_objects().castle().is_none(),
        "unexpected root slot {:?}, generation {:?}; free stack before tick: len {}, next {:?}; after tick: len {}, next {:?}",
        root_failed.world_objects().castle().map(|root| root.source_entity_index),
        root_failed.world_objects().castle().map(|root| root_failed.world_objects().slot_generation(root.source_entity_index)),
        free_before_root_tick.len(),
        free_before_root_tick.last(),
        root_failed.world_objects().slots.free_slots.len(),
        root_failed.world_objects().slots.free_slots.last(),
    );
    assert!(
        root_failed
            .world_objects()
            .castle_projectiles()
            .iter()
            .any(|projectile| projectile.active)
    );
    root_failed.fixture_world_objects_mut().slots.free_slots = vec![
        *free_slots
            .last()
            .expect("the qualified arena retains a root retry slot"),
    ];
    let mut root = None;
    for _ in 0..32 {
        root_failed.step_outer_turn(PlayerCommand::default(), 0);
        root = root_failed.world_objects().castle();
        if root.is_some() {
            break;
        }
    }
    let root = root.expect("root allocation retries after the arena is restored");
    assert_eq!(
        (root.source_class, root.source_model, root.action),
        (3, 2, 5)
    );
    assert_eq!(root.source_word_2e, 0);
    assert_eq!(root_failed.world_objects().player_castle_entity_index(), 0);

    let mut child_failed = installed_level_two_session_with_gameplay();
    child_failed.select_campaign_entry_stage();
    let failure_sound_cursor = child_failed.effect_journal().records().len();
    child_failed.step_outer_turn(request, 0);
    let free_slots = child_failed.world_objects().slots.free_slots.clone();
    child_failed.fixture_world_objects_mut().slots.free_slots = vec![free_slots[0]];
    for _ in 0..32 {
        // Admit exactly the seed slot until landing, despite unrelated source
        // rows reclaimed during earlier turns. The construction child then
        // encounters the real empty stack in the same source pass.
        child_failed.fixture_world_objects_mut().slots.free_slots = vec![free_slots[0]];
        child_failed.step_outer_turn(PlayerCommand::default(), 0);
        if child_failed.world_objects().castle().is_some() {
            break;
        }
    }
    let root_slot = child_failed
        .world_objects()
        .castle()
        .expect("Castle root seed")
        .source_entity_index;
    let failed_root = child_failed
        .world_objects()
        .castle()
        .expect("root remains after child allocation failure");
    assert_eq!(failed_root.source_entity_index, root_slot);
    assert!(child_failed.effect_journal().records()[failure_sound_cursor..].iter().all(|record| {
        !matches!(record.effect,
            crate::campaign::journal::CampaignEffect::Flight(FlightEvent::PrepareSound {
                entity_index, sound_id: 10, ..
            }) if entity_index == root_slot)
    }), "failed model42 allocation must not prepare construction audio");
    assert_eq!(failed_root.source_word_2e, 0);
    assert_eq!(
        failed_root.phase,
        (root_slot as u8).wrapping_add(1),
        "the initial Castle callback's allocation-failure return still receives the common source epilogue"
    );
    assert_eq!(child_failed.world_objects().player_castle_entity_index(), 0);
    assert!(
        !child_failed
            .world_objects()
            .events()
            .iter()
            .any(|event| matches!(event, EconomyEvent::CastleBuilt { .. }))
    );
    child_failed.fixture_world_objects_mut().slots.free_slots = free_slots;
    for _ in 0..8 {
        child_failed.step_outer_turn(PlayerCommand::default(), 0);
        if child_failed
            .world_objects()
            .castle()
            .is_some_and(|castle| castle.source_word_2e == 4)
        {
            break;
        }
    }
    let completed_root = child_failed.world_objects().castle().expect("root after retry");
    assert_eq!(
        child_failed.world_objects().player_castle_entity_index(),
        completed_root.source_entity_index
    );
    assert_eq!(completed_root.source_word_2e, 4);
    assert!(
        !child_failed
            .world_objects()
            .events()
            .iter()
            .any(|event| matches!(event, EconomyEvent::CastleBuilt { .. }))
    );

    let mut occupied = installed_level_two_session_with_gameplay();
    occupied.select_campaign_entry_stage();
    occupied.step_outer_turn(request, 0);
    for _ in 0..32 {
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        if occupied.world_objects().castle().is_some() {
            break;
        }
    }
    let root_slot = occupied
        .world_objects()
        .castle()
        .expect("Castle root before construction callback")
        .source_entity_index;
    let busy_holder_value = occupied
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("family-2 holder remains busy during construction")
        .active_value;
    assert_ne!(busy_holder_value, 0);
    occupied.step_outer_turn(request, 0);
    assert!(
        occupied
            .world_objects()
            .castle_projectiles()
            .iter()
            .all(|projectile| !projectile.active),
        "nonzero family-2 cooldown rejects an early public recast"
    );
    assert_eq!(
        occupied.world_objects().castle().map(|castle| castle.build_state),
        Some(4),
        "the early recast leaves the model-42 construction child active"
    );
    let construction_slot = occupied
        .world_objects()
        .castle()
        .expect("Castle root with construction slot")
        .construction_slot;
    let construction_child_before_turn = occupied
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| {
            child.active && child.source_entity_index == construction_slot && child.model == 42
        })
        .copied()
        .expect("model-42 construction child before source reclaim");
    let construction_generation = occupied.world_objects().slot_generation(construction_slot);
    let mut construction_finished = false;
    for _ in 0..64 {
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        if occupied
            .world_objects()
            .castle()
            .is_some_and(|castle| (castle.action, castle.build_state) == (4, 0))
        {
            construction_finished = true;
            break;
        }
    }
    assert!(
        construction_finished,
        "37BC0 construction completes in bounded turns"
    );
    let completed_root = occupied
        .world_objects()
        .castle()
        .expect("completed callback root");
    assert_eq!((completed_root.action, completed_root.build_state), (4, 0));
    // The higher-slot BUILD callback hides the child after the lower-slot
    // root was already visited. On the next UpdateEntities invocation the
    // prologue reclaims that hidden row, then the root consumes build-state 2
    // and enters action 4. Therefore observing the completed root also means
    // the old child identity has already crossed its following-pass boundary.
    let following = occupied.clone();
    let old_identity_still_live = following.world_objects().castle_children().iter().any(|child| {
        child.active
            && child.source_entity_index == construction_slot
            && child.source_class == construction_child_before_turn.source_class
            && child.model == construction_child_before_turn.model
            && child.action == construction_child_before_turn.action
            && child.id_entity_index == construction_child_before_turn.id_entity_index
            && child.owner_entity_index == construction_child_before_turn.owner_entity_index
            && child.parent_entity_index == construction_child_before_turn.parent_entity_index
    });
    assert!(
        !old_identity_still_live
            || following.world_objects().slot_generation(construction_slot) != construction_generation,
        "following UpdateEntities prologue must remove the old model-42 generation"
    );
    let slot_owner = following
        .world_objects()
        .live_arena_cursor_rows()
        .into_iter()
        .find(|row| row.source_slot == construction_slot);
    match slot_owner {
        None => {
            assert!(
                !following
                    .world_objects()
                    .map_chains()
                    .is_linked(construction_slot)
            );
            assert!(following.world_objects().slots.free_slots.contains(&construction_slot));
        }
        Some(row) => {
            // The source cursor may reuse the reclaimed lowest slot in
            // the following ordinary turn; require a new owner generation.
            assert_ne!(row.generation, construction_generation);
            assert_eq!(row.kind, ArenaObjectKind::CastleDefender);
            assert!(!following.world_objects().slots.free_slots.contains(&construction_slot));
            assert!(
                following
                    .world_objects()
                    .map_chains()
                    .is_linked(construction_slot)
            );
        }
    }
    assert_eq!(
        occupied
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
            .expect("family-2 holder remains authoritative after root consumption")
            .active_value,
        0,
        "root state 2 consumes the busy holder in the same source-ordered pass"
    );
    assert_eq!(completed_root.shift_yaw, -8_192);
    assert_eq!(completed_root.shift_fov, 0x4000);
    // The real completed root also supplies the state-3 retry control.
    // sub_5F890 runs before the constructor whether NewEvent succeeds or
    // fails. Only arena capacity differs between these two source visits.
    for allocation_available in [false, true] {
        let mut retry = occupied.clone();
        let holder_slot = retry.shared_spells().local_player.enabled_spell_holders[2];
        assert_eq!(retry.shared_spells().pickup(holder_slot).unwrap().active_value, 0);
        {
            let mut economy = retry.fixture_world_objects_mut();
            let root = economy.castle_at_mut(root_slot).unwrap();
            root.action = 5;
            root.build_state = 3;
            root.source_word_2e = 3;
        }
        if !allocation_available {
            retry.fixture_world_objects_mut().slots.free_slots.clear();
        }
        retry.step_outer_turn(PlayerCommand::default(), 0);
        assert!(retry.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Castle source retry must dispatch: {:?}", retry.dispatch_events());
        assert_ne!(retry.shared_spells().pickup(holder_slot).unwrap().active_value, 0,
            "state 3 marks its actual holder busy before allocation, available={allocation_available}");
        assert_eq!(retry.world_objects().castle_at(root_slot).unwrap().build_state,
            if allocation_available { 4 } else { 3 },
            "only the successful constructor advances the real root");
    }
    for (valid_parent, holder_enabled) in [(true, true), (false, true), (true, false)] {
        let mut release = occupied.clone();
        let holder_slot = release.shared_spells().local_player.enabled_spell_holders[2];
        {
            let mut economy = release.fixture_world_objects_mut();
            let root = economy.castle_at_mut(root_slot).unwrap();
            root.action = 5;
            root.build_state = 2;
            root.source_word_2e = 2;
            root.auxiliary_cooldown = 37;
        }
        if !valid_parent {
            let live = &mut release.session.state.live;
            let mut holder = live.shared_spells.pickup(holder_slot).unwrap().clone();
            holder.record[44..46].copy_from_slice(&0_u16.to_le_bytes());
            live.shared_spells.sync_pickup_from_authority(&holder);
            live.arena.entities[usize::from(holder_slot)] = holder;
        }
        if !holder_enabled {
            let live = &mut release.session.state.live;
            let owner = live.core.state.entity_index;
            assert!(live.core.players.iter_mut().find(|player| player.entity_index == owner)
                .unwrap().set_enabled_spell_holder_index(2, 0));
            assert!(live.shared_spells.local_player.set_enabled_spell_holder_index(2, 0));
            if let Some(player) = live.shared_spells.players.iter_mut()
                .find(|player| player.entity_index == owner)
            {
                assert!(player.set_enabled_spell_holder_index(2, 0));
            }
        }
        release.step_outer_turn(PlayerCommand::default(), 0);
        assert!(release.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Castle state-2 release must dispatch: {:?}", release.dispatch_events());
        let root = release.world_objects().castle_at(root_slot).unwrap();
        assert_eq!((root.action, root.build_state, root.source_word_2e), (4, 0, 0));
        assert_eq!(root.auxiliary_cooldown, if holder_enabled { 0 } else { 37 },
            "5F890 tests the owner's current holder address, not that record's parent");
    }
    let occupied_holder = occupied
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("family-2 holder remains authoritative after construction");
    let occupied_mana_cost = occupied_holder.mana_cost;
    let holder_max_mana = occupied_holder.max_mana;
    let occupied_tier = crate::spell_activation::applied_spell_tier(occupied_holder.level_gate)
        .expect("the acquired Castle holder has an applied source tier");
    let next_castle_stage = occupied
        .world_objects()
        .castle()
        .expect("the first upgrade retains its real Castle")
        .level
        .checked_add(1)
        .expect("this ordinary upgrade has a following Castle stage");
    // sub_68D50 gates on the holder's full maxMana. The profile's mana
    // field is only the per-pulse projectile payload, not the cast price.
    let repeat_cost = occupied
        .shared_spells()
        .physical_spell_profile(
            CASTLE_SPELL_FAMILY,
            occupied_tier,
            occupied.state.entity_index,
            Some(i32::from(next_castle_stage)),
        )
        .expect("the actual next-stage Castle price is defined")
        .max_mana;
    let required_capacity = occupied_mana_cost.max(repeat_cost);
    // The real reset capacity is only 1,000. Waiting at the Castle cannot
    // fund an upgrade until the player actually owns more mana. The final
    // repeated cast pays the new stage's price, so collect its capacity too.
    // Use the ordinary row-11 switch and its authored group-1 spheres,
    // followed by hand casts and the normal ownership/capacity boundary.
    // Position and aim are controlled inputs to this focused regression;
    // no mana, capacity, ownership mailbox or mission completion is granted.
    let player_slot = occupied.state.entity_index;
    // Flight now follows the actual source trajectory, so the Castle need
    // not land at the launch point. Controlled travel returns to its real
    // completed root before waiting for ordinary recharge.
    let recharge_position = completed_root.position;
    let recharge_yaw = occupied.state.yaw;
    let switch_position = occupied
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 11)
        .expect("the package retains the ordinary group-1 switch")
        .world_position(0);
    let mana_positions = occupied
        .mission()
        .authored_features()
        .iter()
        .filter(|feature| feature.activation_group == 1 && feature.kind == 10 && feature.subtype == 39)
        .map(|feature| {
            let position = feature.world_position(0);
            (position.x, position.y)
        })
        .collect::<BTreeSet<_>>();
    assert!(!mana_positions.is_empty());
    // Source class-11/model-0 tests overlap only when phase & 7 == 0.
    // Construction has already advanced that phase; hold the declared
    // position input through one complete eight-visit source cadence.
    for _ in 0..8 {
        occupied
            .set_entity_position(player_slot, switch_position)
            .expect("controlled overlap with the real mana switch");
        assert!(occupied.authored_switch_matches(11).unwrap());
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        assert!(occupied.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "the ordinary mana producer must commit: {:?}", occupied.dispatch_events());
        if occupied.world_objects().spheres().iter().any(|sphere| {
            sphere.active && !sphere.pending_delete
                && mana_positions.contains(&(sphere.position.x, sphere.position.y))
        }) {
            break;
        }
    }
    assert!(occupied.world_objects().spheres().iter().any(|sphere| {
        sphere.active && !sphere.pending_delete
            && mana_positions.contains(&(sphere.position.x, sphere.position.y))
    }), "the real switch must expose its authored model-39 products");
    let mana_sources = occupied.world_objects().spheres().iter()
        .filter(|sphere| sphere.active && !sphere.pending_delete
            && mana_positions.contains(&(sphere.position.x, sphere.position.y)))
        .map(|sphere| occupied.session.state.live.arena.handle(sphere.source_entity_index)
            .expect("the ordinary producer publishes a generation-bound mana row"))
        .collect::<Vec<_>>();
    assert!(!mana_sources.is_empty());
    for _ in 0..128 {
        if occupied.world_objects().spheres().iter().any(|sphere| {
            sphere.active && !sphere.pending_delete && sphere.player_entity_index == 0
                && sphere.vertical_velocity == 0
                && mana_positions.contains(&(sphere.position.x, sphere.position.y))
        }) {
            break;
        }
        occupied.step_outer_turn(PlayerCommand::default(), 0);
    }
    let possession_ui = crate::SOURCE_SPELL_INDEX_MAP.iter()
        .position(|family| *family == 1).expect("public Possession menu family") as i8;
    let acquire_mana = |occupied: &mut Mc2Simulation, required_capacity: i32, require_switch_product: bool| {
    for claim in 0..mana_sources.len() {
        if occupied.shared_spells().player_entity().max_mana >= required_capacity {
            break;
        }
        // Retire the previous player's flyer and impact before attributing
        // another public cast. Attraction fields remain live as in the game.
        for _ in 0..32 {
            if occupied.world_objects().possession_effects().iter().all(|effect| {
                    !effect.active || effect.source_id_entity_index != player_slot
                })
                && occupied.world_objects().possession_projectiles().iter().all(|projectile| {
                    !projectile.active || projectile.source_id_entity_index != player_slot
                })
            {
                break;
            }
            occupied.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert!(occupied.world_objects().possession_effects().iter().all(|effect| {
            !effect.active || effect.source_id_entity_index != player_slot
        }));
        assert!(occupied.world_objects().possession_projectiles().iter().all(|projectile| {
            !projectile.active || projectile.source_id_entity_index != player_slot
        }));
        occupied.set_entity_position(player_slot, recharge_position).unwrap();
        let holder_slot = occupied.shared_spells().local_player.enabled_spell_holders[1];
        for _ in 0..32 {
            let holder = occupied.shared_spells().pickup(holder_slot)
                .expect("the real player retains its Possession holder");
            if holder.active_value == 0 && occupied.shared_spells().caster.mana >= holder.mana_cost {
                break;
            }
            occupied.step_outer_turn(PlayerCommand::default(), 0);
        }
        // A source merge immediately reclaims the absorbed slot, so the
        // original handles cannot identify every remaining mana sphere. The
        // first claim still proves the switch product; later casts may claim
        // any live, eligible sphere produced by this ordinary session.
        // The acquisition callback runs after source mana movement. A sphere
        // absorbed by a merge on the launch turn already has no targetable row.
        let mut forecast = occupied.clone();
        forecast.step_outer_turn(PlayerCommand::default(), 0);
        let first_visit = forecast.clone();
        forecast.step_outer_turn(PlayerCommand::default(), 0);
        let sphere = occupied.world_objects().spheres().iter()
            .filter(|sphere| sphere.active && !sphere.pending_delete
                && forecast.world_objects().spheres().iter().any(|future|
                    future.active && !future.pending_delete && future.id == sphere.id
                    && forecast.world_objects().slot_generation(future.source_entity_index)
                       == occupied.world_objects().slot_generation(sphere.source_entity_index))
                // Spheres roll and rival carriers can move/claim them.
                // Tier-0 Possession admits an unprotected different owner,
                // rather than only neutral rows still at their birth point.
                && sphere.player_entity_index != player_slot
                && sphere.control_flags & 0x0020_0000 == 0
                && occupied.session.state.live.arena.handle(sphere.source_entity_index)
                    .is_some_and(|handle| !require_switch_product || claim != 0 || mana_sources.contains(&handle)))
            .min_by_key(|sphere| {
                let original = occupied.session.state.live.arena.handle(sphere.source_entity_index)
                    .is_some_and(|handle| mana_sources.contains(&handle));
                (!original, sphere.attraction_source_entity_index != 0,
                    i32::from(sphere.velocity_x).abs() + i32::from(sphere.velocity_y).abs(),
                    crate::distance_3d_wrapped(recharge_position, sphere.position))
            })
            .copied().unwrap_or_else(|| panic!(
                "actual authored mana must remain claimable before both Castle casts are affordable: claim={claim}, max={}, first_cost={occupied_mana_cost}, repeat_cost={repeat_cost}, required={required_capacity}, owned={}, sources={mana_sources:?}, current={:?}",
                occupied.shared_spells().player_entity().max_mana,
                occupied.world_objects().owner_mana_aggregate(player_slot),
                occupied.world_objects().spheres().iter().map(|sphere| (
                    sphere.source_entity_index, sphere.position, sphere.player_entity_index,
                    sphere.control_flags, sphere.mana, sphere.active, sphere.pending_delete,
                )).collect::<Vec<_>>()));
        let target = first_visit.possession_guidance_target_top_for_test(sphere.source_entity_index)
            .expect("the same live sphere supplies its next-visit guidance top");
        // Place the left hand one flight step behind the real sphere. The
        // player origin is offset sideways and below the projectile muzzle.
        let speed = crate::spells::possession::POSSESSION_PROJECTILE_SPEED;
        let yaw = 512i16;
        let mut hand = target;
        crate::move_entity(&mut hand, yaw.wrapping_add(1024), 0, speed);
        let fov = occupied.shared_spells().player_entity().array_fov();
        let parent_yaw = yaw.wrapping_sub(occupied.shared_spells().beyond_sight_auxiliary().next_entity);
        let mut approach = hand;
        crate::move_entity(&mut approach, parent_yaw.wrapping_add(512), 0, 256);
        // The source falls back to the player origin if the offset hand is
        // underground before adding FOV. Keep both sites above their actual
        // terrain and account for the real (possibly negative) FOV.
        let terrain = occupied.canonical_terrain();
        let parent_height = i32::from(terrain.ground_height(approach)) + 1;
        let hand_height = i32::from(terrain.ground_height(hand)) + 1;
        let target_height = i32::from(target.z) - i32::from(fov);
        approach.z = i16::try_from(parent_height.max(hand_height).max(target_height))
            .expect("the admitted source launch height fits the player coordinate");
        hand.z = approach.z.wrapping_add(fov);
        let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(hand, target);
        occupied.set_entity_position(player_slot, approach).unwrap();
        occupied.state.target_speed = 0;
        occupied.state.actual_speed = 0;
        occupied.set_level2_player_aim_for_test(yaw, pitch);
        let capacity_before_claim = occupied.shared_spells().player_entity().max_mana;
        let owned_before = occupied.world_objects().spheres().iter()
            .filter(|row| row.active && row.player_entity_index == player_slot)
            .map(|row| (row.id, row.mana))
            .collect::<Vec<_>>();
        let event_start = occupied.world_objects().events().len();
        WorldObjectState::start_owner_mana_projection_trace();
        occupied.step_outer_turn(PlayerCommand {
            opcode: 6,
            argument_1: possession_ui,
            flags: 0x40,
            ..PlayerCommand::default()
        }, 0);
        let mut saw_flyer = false;
        let mut saw_effect = false;
        let mut claimed_sphere = None;
        let mut flyer_slot = None;
        let mut ownership_trace = Vec::new();
        for turn in 0..32 {
            ownership_trace.push((
                turn,
                occupied.session.state.live.arena.handle(sphere.source_entity_index),
                occupied.world_objects().spheres().iter()
                    .find(|row| row.source_entity_index == sphere.source_entity_index).copied(),
                occupied.world_objects().possession_projectiles().iter()
                    .filter(|row| row.source_id_entity_index == player_slot)
                    .copied().collect::<Vec<_>>(),
                occupied.world_objects().possession_effects().iter()
                    .filter(|row| row.source_id_entity_index == player_slot)
                    .copied().collect::<Vec<_>>(),
                occupied.state.position,
            ));
            if let Some(flyer) = occupied.world_objects().possession_projectiles().iter()
                .find(|row| row.source_id_entity_index == player_slot)
            {
                saw_flyer = true;
                flyer_slot.get_or_insert(flyer.source_entity_index);
            }
            saw_effect |= occupied.world_objects().possession_effects().iter()
                .any(|row| row.source_id_entity_index == player_slot
                    && Some(row.projectile_entity_index) == flyer_slot);
            claimed_sphere = claimed_sphere.or_else(|| occupied.world_objects().events()[event_start..].iter().find_map(|event| match event {
                EconomyEvent::ManaSphereClaimed { sphere_id, owner_entity_index }
                    if *owner_entity_index == player_slot && (!require_switch_product || claim != 0 || *sphere_id == sphere.id) => Some(*sphere_id),
                _ => None,
            }));
            assert!(occupied.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "public Possession must commit: {:?}", occupied.dispatch_events());
            if claimed_sphere.is_some() {
                break;
            }
            occupied.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert!(saw_flyer && saw_effect && claimed_sphere.is_some(),
            "claim {claim} must use the real hand, flyer, effect and owner mailbox: flyer={saw_flyer}, effect={saw_effect}, claim={claimed_sphere:?}, target={sphere:?}, source_trace={ownership_trace:#?}");
        // Claiming is not allowed to publish sub_60F00's capacity early.
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        let owned_after = occupied.world_objects().spheres().iter()
            .filter(|row| row.active && row.player_entity_index == player_slot)
            .map(|row| (row.id, row.mana))
            .collect::<Vec<_>>();
        assert!(owned_after.iter().any(|(id, _)| Some(*id) == claimed_sphere),
            "the claimed sphere must remain player-owned: claim={claim}, claimed={claimed_sphere:?}, target={sphere:?}, owned_after={owned_after:?}, events={:#?}",
            &occupied.world_objects().events()[event_start..]);
        // A rival can provisionally change its target after sub_60F00's
        // scan, so the current sphere rows need not equal the published
        // census until the next source boundary. Compare the actual scan.
        let publications = WorldObjectState::take_owner_mana_projection_trace();
        let (_, census_rows) = publications.last().expect("the claim crosses a source census");
        assert!(census_rows.iter().any(|row| Some(u32::from(row.source_entity_index)) == claimed_sphere
            && row.player_entity_index == player_slot && row.active),
            "the published census must contain the owned claimed sphere: {census_rows:?}");
        let census_mana: i32 = census_rows.iter()
            .filter(|row| row.active && row.player_entity_index == player_slot
                && ((row.source_class == 3 && matches!(row.source_model, 2 | 3))
                    || row.source_class == 5
                    || (row.source_class == 10 && matches!(row.source_model, 39 | 45 | 58))))
            .map(|row| row.mana).sum();
        let baseline = occupied.world_objects().owner_base_max_mana[&player_slot];
        assert_eq!(occupied.shared_spells().player_entity().max_mana,
            baseline + census_mana,
            "source capacity must match the frozen census: claim={claim}, claimed={claimed_sphere:?}, target={sphere:?}, before={capacity_before_claim}, after={}, owned_before={owned_before:?}, owned_after={owned_after:?}, census={census_rows:?}, spheres={:#?}, events={:#?}, source_trace={ownership_trace:#?}",
            occupied.shared_spells().player_entity().max_mana,
            occupied.world_objects().spheres(),
            &occupied.world_objects().events()[event_start..]);
        if claim == 0 && occupied.shared_spells().player_entity().max_mana < required_capacity {
            // Group 1 contains only 28 spheres. The stage-two recast costs
            // 20,000, so use the real area-exit/entry chain for group 3's
            // remaining authored mana rather than granting capacity.
            let switch = occupied.mission().authored_features().iter()
                .find(|feature| feature.index == 41)
                .copied().expect("the source group-1 exit switch");
            assert_eq!((switch.kind, switch.subtype, switch.stage_tag), (11, 1, 2));
            if !occupied.session.state.live.activation.consumed.contains(&42) {
                let mut outside = switch.world_position(0);
                outside.x = outside.x.wrapping_add(48 * 256);
                outside.z = occupied.canonical_terrain().ground_height(outside).wrapping_add(512);
                let mut published = false;
                for _ in 0..16 {
                    occupied.set_entity_position(player_slot, outside).unwrap();
                    occupied.state.target_speed = 0;
                    occupied.state.actual_speed = 0;
                    occupied.step_outer_turn(PlayerCommand::default(), 0);
                    published |= occupied.dispatch_events().iter().any(|event| matches!(event,
                        Mc2DispatchEvent::AuthoredGroupActivated { group: 2, authored_indices, .. }
                            if authored_indices.contains(&42)));
                    if published { break; }
                }
                assert!(published, "the actual area-exit must publish group 2");
            }
            if !occupied.session.state.live.activation.consumed.contains(&43) {
                let entry = occupied.mission().authored_features().iter()
                    .find(|feature| feature.index == 42)
                    .copied().expect("the source group-2 entry switch");
                assert_eq!((entry.kind, entry.subtype, entry.stage_tag), (11, 0, 3));
                let mut inside = entry.world_position(0);
                inside.z = occupied.canonical_terrain().ground_height(inside).wrapping_add(512);
                let mut published = false;
                for _ in 0..16 {
                    occupied.set_entity_position(player_slot, inside).unwrap();
                    occupied.state.target_speed = 0;
                    occupied.state.actual_speed = 0;
                    occupied.step_outer_turn(PlayerCommand::default(), 0);
                    published |= occupied.dispatch_events().iter().any(|event| matches!(event,
                        Mc2DispatchEvent::AuthoredGroupActivated { group: 3, authored_indices, .. }
                            if authored_indices.contains(&43)));
                    if published { break; }
                }
                assert!(published, "the actual area-entry must publish group 3");
            }
        }
    }
    };
    acquire_mana(&mut occupied, required_capacity, true);
    occupied.set_entity_position(player_slot, recharge_position).unwrap();
    assert!(occupied.world_objects().player_castle_shift_aabb_overlap(
        occupied.shared_spells().player_entity()
    ), "controlled return must actually reach the completed Castle");
    occupied.state.yaw = recharge_yaw;
    occupied.state.display_pitch = 0;
    occupied.state.effective_pitch = 0;
    occupied.state.target_speed = 0;
    occupied.state.actual_speed = 0;
    assert!(occupied.shared_spells().player_entity().max_mana >= required_capacity,
        "actual owned source mana must supply both Castle cast capacities: max={}, first_cost={occupied_mana_cost}, repeat_cost={repeat_cost}, sources={mana_sources:?}, current={:?}",
        occupied.shared_spells().player_entity().max_mana,
        occupied.world_objects().spheres());

    // Start each higher-tier cast from this same genuinely acquired holder,
    // stage-one root and earned mana. Only the carried spell progression is
    // staged; the selected physical profile, price, payment and upgrade all
    // go through the normal public session and source callbacks.
    for (tier, expected_cost, expected_coefficient) in [(1_u8, 12_500, 256_u16), (2, 15_000, 512)] {
        let mut higher = occupied.clone();
        assert_eq!(higher.world_objects().castle_at(root_slot).unwrap().level, 1);
        assert_eq!(higher.spell_menu_help(2).unwrap().tier_mana_costs,
            [10_000, 12_500, 15_000],
            "the actual stage-one root determines each menu price");
        let root_handle = higher.session.state.live.arena.handle(root_slot).unwrap();
        let holder_slot = higher.shared_spells().local_player.enabled_spell_holders
            [usize::from(CASTLE_SPELL_FAMILY)];
        let holder_handle = higher.session.state.live.arena.handle(holder_slot).unwrap();
        higher.apply_carried_spell_progression(&[CarriedSpellProgress {
            family: CASTLE_SPELL_FAMILY,
            persistent_experience: SPELL_TIER_THRESHOLDS[usize::from(CASTLE_SPELL_FAMILY)]
                [usize::from(tier)],
            runtime_experience: 0,
            unlocked_tier: tier as i8,
            selected_tier: tier as i8,
        }]).expect("controlled carried Castle progression");
        higher.step_outer_turn(PlayerCommand {
            opcode: 31,
            argument_1: 2,
            argument_2: tier as i8,
            ..PlayerCommand::default()
        }, 0);
        let holder = higher.shared_spells().pickup(holder_slot).unwrap().clone();
        assert_eq!((holder.level_gate, holder.max_mana), (tier as i8, expected_cost));
        assert_eq!(higher.spell_menu_help(2).unwrap().tier_mana_costs[usize::from(tier)],
            holder.max_mana, "the selected hand and menu quote the same price");
        assert_eq!(higher.session.state.live.arena.handle(holder_slot), Some(holder_handle));
        assert!(higher.shared_spells().player_entity().max_mana >= expected_cost);
        higher.set_entity_position(player_slot, recharge_position).unwrap();
        higher.state.yaw = recharge_yaw;
        higher.state.display_pitch = 0;
        higher.state.effective_pitch = 0;
        higher.state.target_speed = 0;
        higher.state.actual_speed = 0;
        for _ in 0..32 {
            if higher.shared_spells().player_entity().mana >= expected_cost {
                break;
            }
            higher.step_outer_turn(PlayerCommand::default(), 0);
        }
        let before = higher.shared_spells().player_entity().mana;
        assert!(before >= expected_cost,
            "tier {tier} requires normal paid mana: mana={before}, regen={}, capacity={}, position={:?}, root={:?}, overlap={}",
            higher.shared_spells().player_entity().mana_regen,
            higher.shared_spells().player_entity().max_mana,
            higher.state.position,
            higher.world_objects().castle_at(root_slot),
            higher.world_objects().player_castle_shift_aabb_overlap(higher.shared_spells().player_entity()));
        higher.step_outer_turn(request, 0);
        let after = higher.shared_spells().player_entity();
        assert!(before - after.mana >= expected_cost || after.mana_regen <= -expected_cost,
            "tier {tier} must consume or queue its full physical price: before={before}, after={}, regen={}", after.mana, after.mana_regen);
        assert!(higher.world_objects().castle_projectiles().iter().any(|projectile| {
            projectile.target_castle_slot == root_slot
                && (projectile.source_byte_43, projectile.source_byte_44) == (10, 43)
        }), "tier {tier} public input must create the real upgrade flyer");
        assert_eq!(higher.world_objects().castle_stage_coefficient_for_owner(player_slot, 2), expected_coefficient);
        assert_eq!(higher.world_objects().castle_controller_coefficients_for_owner(player_slot)[2], tier);
        for _ in 0..128 {
            if higher.world_objects().castle_at(root_slot).is_some_and(|root| {
                (root.level, root.action, root.build_state) == (2, 4, 0)
            }) {
                break;
            }
            higher.step_outer_turn(PlayerCommand::default(), 0);
            assert!(higher.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        }
        let root = higher.world_objects().castle_at(root_slot).expect("tier upgrade retains the Castle");
        assert_eq!((root.level, root.action, root.build_state), (2, 4, 0));
        assert_eq!(higher.spell_menu_help(2).unwrap().tier_mana_costs,
            [20_000, 25_000, 30_000],
            "the real upgrade immediately changes the next menu prices");
        assert_eq!(higher.session.state.live.arena.handle(root_slot), Some(root_handle));
        assert_eq!((root.source_id_entity_index, root.player_entity_index), (player_slot, player_slot));
        let (base_life, capacity) = crate::native_world::world_types::castle_stage_stats(2);
        assert_eq!(root.max_life, base_life * i32::from(expected_coefficient) / 256);
        assert_eq!(root.mana_capacity, capacity);
        let sprites = higher.campaign_entity_presentations(0).expect("tier Castle presentation");
        assert!(sprites.iter().any(|row| row.entity_index == root_slot && row.source_id == player_slot));
    }
    let player_before_recharge = occupied.shared_spells().player_entity().clone();
    let overlap_before_recharge = occupied
        .world_objects()
        .player_castle_shift_aabb_overlap(&player_before_recharge);
    let mut recharge_turns = 0_u8;
    while recharge_turns < 32 && occupied.shared_spells().caster.mana < occupied_mana_cost {
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        recharge_turns = recharge_turns.saturating_add(1);
    }
    assert!(
        occupied.shared_spells().caster.mana >= occupied_mana_cost,
        "ordinary public upkeep must reach the holder cost before recast: turns={recharge_turns}, cost={occupied_mana_cost}, holder_max={holder_max_mana}, start_mana={}, start_regen={}, start_max={}, start_position={:?}, start_overlap={overlap_before_recharge}, end_mana={}, end_regen={}, end_max={}, end_position={:?}, end_overlap={}",
        player_before_recharge.mana,
        player_before_recharge.mana_regen,
        player_before_recharge.max_mana,
        player_before_recharge.position,
        occupied.shared_spells().caster.mana,
        occupied.shared_spells().player_entity().mana_regen,
        occupied.shared_spells().player_entity().max_mana,
        occupied.shared_spells().player_entity().position,
        occupied.world_objects().player_castle_shift_aabb_overlap(occupied.shared_spells().player_entity()),
    );
    occupied.step_outer_turn(request, 0);
    let upgrade = occupied
        .world_objects()
        .castle_projectiles()
        .iter()
        .find(|projectile| projectile.target_castle_slot == root_slot)
        .copied()
        .expect("occupied Castle allocates an upgrade flyer");
    assert_eq!((upgrade.source_byte_43, upgrade.source_byte_44), (10, 43));
    assert_eq!(upgrade.source_word_96, root_slot);
    assert_eq!(upgrade.target_castle_slot, root_slot);
    assert!(!upgrade.active);
    assert!(upgrade.drawing_disabled);
    assert_eq!(
        occupied
            .world_objects()
            .live_arena_slots()
            .iter()
            .filter(|(_, kind)| *kind == ArenaObjectKind::CastleRoot)
            .count(),
        1
    );
    let upgrade_product_before = occupied
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 43 && child.action == 45)
        .copied()
        .expect("the source landing constructs its actual 10/43 product");
    let particle41 = occupied.session.definition.presentation.particles[41];
    assert_eq!((upgrade_product_before.visual_index, upgrade_product_before.yaw),
        (41, particle41.rotation_speed / 2),
        "the public flyer binds the actual model43 particle before its visit");
    let product_raw = &occupied.session.state.live.arena.entities
        [usize::from(upgrade_product_before.source_entity_index)].record;
    assert_eq!(u16::from_le_bytes([product_raw[94], product_raw[95]]), 41);
    let upgrade_product_generation = occupied
        .world_objects()
        .slot_generation(upgrade_product_before.source_entity_index);
    let upgrade_product_handle = occupied.session.state.live.arena
        .handle(upgrade_product_before.source_entity_index)
        .expect("the landed product has a source generation");
    let product_dispatched = |session: &Mc2Simulation| {
        session.dispatch_events().iter().any(|event| {
            matches!(event, Mc2DispatchEvent::DynamicArena {
            pass: 0, source_slot, kind: ArenaObjectKind::CastleChild,
        } if *source_slot == upgrade_product_before.source_entity_index)
        })
    };
    let mut product_callback_prediction = None;
    if !product_dispatched(&occupied) {
        // Observe the exact source producer on an immutable execution clone
        // before the ordinary numeric pass can also consume its mailbox.
        let mut callback_probe = occupied.clone();
        assert!(callback_probe.step_dynamic_arena(
            0,
            upgrade_product_before.source_entity_index,
            ArenaObjectKind::CastleChild
        ));
        let probe_root = callback_probe
            .world_objects()
            .castle()
            .expect("real callback target");
        assert_eq!(probe_root.source_word_7c, 10);
        assert_eq!(probe_root.source_word_80, upgrade.owner_entity_index);
        product_callback_prediction = callback_probe
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == upgrade_product_before.source_entity_index)
            .copied();
        assert!(
            upgrade_product_before.source_entity_index < upgrade.source_entity_index,
            "only a real lower-slot product can await the next source scan: flyer={upgrade:?} product={upgrade_product_before:?} dispatch={:?}",
            occupied.dispatch_events()
        );
        assert_eq!(
            upgrade_product_before.control_flags & ENTITY_DRAW_DISABLED_BIT,
            0
        );
        assert_eq!(upgrade_product_before.life, 8);
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(
            occupied
                .world_objects()
                .slot_generation(upgrade_product_before.source_entity_index),
            upgrade_product_generation
        );
    }
    assert!(
        product_dispatched(&occupied),
        "the generation-qualified 10/43 product must run on its first reachable numeric source visit"
    );
    assert!(
        occupied.dispatch_events().iter().all(|event| !matches!(
            event,
            Mc2DispatchEvent::DynamicArena {
                kind: ArenaObjectKind::CastleProjectile,
                ..
            }
        )),
        "the immediately consumed flyer does not publish a live-projectile callback"
    );
    let upgrade_spawn_position = upgrade.position;
    let landed_root = occupied.world_objects().castle().expect("live Castle root");
    let same_pass_consumer = if landed_root.source_word_80 == 0 {
        assert!(
            upgrade_product_before.source_entity_index < root_slot,
            "only an earlier source product can have its mailbox consumed by this root in the same pass"
        );
        assert_eq!((landed_root.action, landed_root.build_state), (5, 0));
        assert_eq!(landed_root.source_word_80, 0);
        assert_eq!(landed_root.source_word_7c, 10);
        assert_ne!(landed_root.control_flags & 0x40, 0);
        assert!(occupied.cf10_production_schedule_receipts().iter().any(|receipt| matches!(receipt,
            crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot, selector, .. }
                if *slot == root_slot
                    && selector.registry_key().selector == crate::campaign::spec::BehaviorSelector::ClassAction {
                        class: 3, action: 4,
                    })), "the exact real action4 consumer must run after the product");
        Some(landed_root)
    } else {
        assert_eq!(landed_root.source_word_7c, 10);
        assert_eq!(landed_root.source_word_80, upgrade.owner_entity_index);
        None
    };
    let upgrade_product_slot = occupied
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.active && child.model == 43 && child.action == 45)
        .map(|child| child.source_entity_index)
        .expect("the 10/43 callback leaves its disabled product live");
    let upgrade_product = occupied
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == upgrade_product_slot)
        .expect("landed 10/43 product");
    assert_eq!(
        upgrade_product.position, upgrade_spawn_position,
        "the flyer terrain landing is carried unchanged into the higher-slot 10/43 product"
    );
    if let Some(predicted) = product_callback_prediction {
        assert_eq!(
            *upgrade_product, predicted,
            "the ordinary source visit must match the exact unmodified producer callback prediction"
        );
    }
    assert_eq!(upgrade_product.parent_entity_index, 0);
    assert_eq!(upgrade_product.id_entity_index, player_slot);
    assert_ne!(upgrade_product.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_ne!(upgrade_product.control_flags & 0x2, 0);
    assert!(
        occupied
            .world_objects()
            .map_chains()
            .is_linked(upgrade_product_slot)
    );
    assert!(
        !occupied
            .world_objects()
            .slots.free_slots
            .contains(&upgrade_product_slot)
    );
    occupied.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(occupied.world_objects().player_castle_entity_index(), root_slot);
    assert!(occupied.world_objects().castle_projectiles().is_empty());
    assert!(occupied.session.state.live.arena.resolve(upgrade_product_handle).is_none(),
        "the old model-43 generation must be reclaimed at the next source boundary");
    assert!(!occupied.world_objects().castle_children().iter().any(|child| {
        child.source_entity_index == upgrade_product_slot && child.model == 43 && child.action == 45
    }), "the old model-43 child must not survive beside a replacement");
    let replacement = occupied.world_objects().live_arena_cursor_rows().into_iter()
        .find(|row| row.source_slot == upgrade_product_slot);
    if let Some(replacement) = replacement {
        assert_ne!(replacement.generation, upgrade_product_generation);
        assert_eq!(replacement.kind, ArenaObjectKind::CastleChild);
        let child = occupied.world_objects().castle_children().iter()
            .find(|child| child.source_entity_index == upgrade_product_slot)
            .expect("reused slot is the real construction child");
        assert_eq!((child.source_class, child.model, child.action, child.parent_entity_index),
            (10, 42, 44, root_slot));
        assert!(child.active);
        assert_eq!(child.control_flags & 0x4, 0);
        // Source sub_50370 copies position directly; model42 is not map-linked.
        assert!(!occupied.world_objects().map_chains().is_linked(upgrade_product_slot));
        assert!(!occupied.world_objects().slots.free_slots.contains(&upgrade_product_slot));
    } else {
        assert!(!occupied.world_objects().map_chains().is_linked(upgrade_product_slot));
        assert!(occupied.world_objects().slots.free_slots.contains(&upgrade_product_slot));
    }
    let mailbox_root = same_pass_consumer.unwrap_or_else(|| {
        occupied
            .world_objects()
            .castle()
            .expect("Castle root after its first mailbox-consumer visit")
    });
    assert_eq!((mailbox_root.action, mailbox_root.build_state), (5, 0));
    assert_ne!(mailbox_root.control_flags & 0x40, 0);
    assert_eq!(mailbox_root.source_word_80, 0);
    assert!(
        !occupied
            .world_objects()
            .events()
            .iter()
            .any(|event| matches!(event, EconomyEvent::CastleBuilt { .. }))
    );
    let mut holder_cleared = false;
    for _ in 0..32 {
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        holder_cleared = occupied
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
            .is_some_and(|holder| holder.active_value == 0);
        if holder_cleared {
            break;
        }
    }
    assert!(
        holder_cleared,
        "upgrade construction eventually releases holder"
    );
    let recast_holder = occupied
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
        .expect("the real Castle holder survives its release")
        .clone();
    let recast_mana_before = occupied.shared_spells().caster.mana;
    // Holder release is distinct from paying for another upgrade. Reuse the
    // same ordinary upkeep path that funded the first public cast; no mana
    // or capacity is granted to make a repeated cast succeed.
    for _ in 0..4 {
        acquire_mana(&mut occupied, recast_holder.mana_cost, false);
        occupied.set_entity_position(player_slot, recharge_position).unwrap();
        occupied.state.yaw = recharge_yaw;
        occupied.state.display_pitch = 0;
        occupied.state.effective_pitch = 0;
        occupied.state.target_speed = 0;
        occupied.state.actual_speed = 0;
        for _ in 0..32 {
            if occupied.shared_spells().caster.mana >= recast_holder.mana_cost {
                break;
            }
            occupied.step_outer_turn(PlayerCommand::default(), 0);
        }
        if occupied.shared_spells().caster.mana >= recast_holder.mana_cost {
            break;
        }
    }
    assert!(
        occupied.shared_spells().caster.mana >= recast_holder.mana_cost,
        "ordinary upkeep must fund the actual repeat cost: before={recast_mana_before}, after={}, cost={}, max={}, root={:?}, position={:?}, overlap={}",
        occupied.shared_spells().caster.mana,
        recast_holder.mana_cost,
        occupied.shared_spells().player_entity().max_mana,
        occupied.world_objects().castle(),
        occupied.state.position,
        occupied.world_objects().player_castle_shift_aabb_overlap(occupied.shared_spells().player_entity()),
    );
    let recast_caster = occupied.shared_spells().player_entity().clone();
    let recast_root = occupied.world_objects().castle().expect("live stage-two root");
    assert_eq!((recast_root.source_entity_index, recast_root.level), (root_slot, 2));
    let root_generation = occupied.world_objects().slot_generation(root_slot);
    occupied.step_outer_turn(request, 0);
    assert!(
        occupied
            .world_objects()
            .castle_projectiles()
            .iter()
            .any(|projectile| {
                (projectile.source_byte_43, projectile.source_byte_44) == (10, 43)
            }),
        "a funded later public recast allocates a new upgrade flyer even when occupied-root contact retires it in the same pass: holder={recast_holder:?}, caster={recast_caster:?}, root={recast_root:?}, after_caster={:?}, events={:?}, dispatch={:?}",
        occupied.shared_spells().player_entity(),
        occupied.world_objects().events(),
        occupied.dispatch_events(),
    );
    assert!(
        occupied
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|holder| holder.model == CASTLE_SPELL_FAMILY)
            .is_some_and(|holder| holder.active_value > 0),
        "the successful recast advances the family-2 holder lifecycle"
    );
    let after_launch = occupied.shared_spells().player_entity();
    assert!(after_launch.mana < recast_caster.mana || after_launch.mana_regen <= -recast_holder.mana_cost,
        "the public recast must apply or queue the full source charge: before={}, after={}, regen={}, cost={}",
        recast_caster.mana, after_launch.mana, after_launch.mana_regen, recast_holder.mana_cost);
    let mut completed = false;
    for _ in 0..128 {
        if occupied.world_objects().castle_at(root_slot).is_some_and(|castle| {
            (castle.level, castle.action, castle.build_state) == (3, 4, 0)
        }) {
            completed = true;
            break;
        }
        occupied.step_outer_turn(PlayerCommand::default(), 0);
        assert!(occupied.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "the real repeat upgrade must continue dispatching: {:?}", occupied.dispatch_events());
    }
    assert!(completed, "the funded repeat must finish the actual stage-three Castle");
    let root = occupied.world_objects().castle_at(root_slot).expect("upgraded Castle root");
    assert_eq!(occupied.world_objects().slot_generation(root_slot), root_generation);
    assert_eq!((root.source_id_entity_index, root.player_entity_index, root.mana_capacity),
        (player_slot, player_slot, 38_800));
    assert_eq!(occupied.world_objects().player_castle_entity_index(), root_slot);
    assert!(occupied.shared_spells().pickup(occupied.shared_spells().local_player.enabled_spell_holders[2])
        .is_some_and(|holder| holder.active_value == 0), "completed construction releases its real holder");
    let sprites = occupied.campaign_entity_presentations(0).expect("Castle presentation census");
    let sprite = sprites.iter().find(|row| row.entity_index == root_slot)
        .expect("upgraded live Castle reaches presentation");
    assert_eq!((sprite.source_id, sprite.render_parameter_index, sprite.base_tmap),
        (player_slot, 177, 96));

    // Continue this very same public, paid Castle through its source 5FF50
    // producer. Only encounter geometry is controlled below: the actor,
    // callbacks, targeting, projectiles and all damage remain scheduled.
    let mut defense = occupied.clone();
    let mut child_slot = 0;
    for _ in 0..64 {
        child_slot = defense.world_objects().castle_at(root_slot).unwrap().auxiliary_slots[0];
        if child_slot != 0 { break; }
        defense.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_ne!(child_slot, 0, "the public stage-three Castle must produce its model-15 child");
    let child = *defense.world_objects().castle_defenders().iter()
        .find(|row| row.active && row.source_entity_index == child_slot)
        .expect("the root relation reaches the real defender carrier");
    let root_handle = defense.session.state.live.arena.handle(root_slot).unwrap();
    let child_handle = defense.session.state.live.arena.handle(child_slot).unwrap();
    assert_eq!(child.castle_owner, Some(root_handle));
    assert_eq!((child.id_entity_index, child.player_entity_index), (player_slot, player_slot));
    assert_eq!(child.mana, 0, "source 4C1E0 starts this Castle defender with no mana");
    assert!(defense.campaign_entity_presentations(0).unwrap().iter()
        .any(|row| row.entity_index == child_slot && row.source_id == player_slot),
        "the produced generation must reach the original sprite consumer");
    let initial_child_position = child.position;
    // The constructor-census helper is only valid at reset; after the paid
    // Castle route use the current actual rival and its arena generation.
    let rival = defense.entities().iter().find(|row| row.active && row.class == 3
        && row.model == 1 && row.source_id != player_slot && row.life >= 0)
        .expect("the live authored Level 2 rival").index;
    let rival_handle = defense.session.state.live.arena.handle(rival).unwrap();
    let mut away = defense.entities()[usize::from(rival)].position;
    away.x = away.x.wrapping_add(0x5000);
    away.z = defense.canonical_terrain().ground_height(away).wrapping_add(512);
    defense.set_entity_position(rival, away).unwrap();
    for _ in 0..256 {
        let upkeep = defense.nyphur_common_upkeep().unwrap();
        if upkeep.word_0x159 == 0 && !upkeep.high_upkeep { break; }
        defense.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(defense.session.state.live.arena.handle(rival), Some(rival_handle));
    }
    let upkeep = defense.nyphur_common_upkeep().unwrap();
    assert_eq!(upkeep.word_0x159, 0, "the real rival's protection must expire naturally");
    assert!(!upkeep.high_upkeep, "the rival must be outside its own Castle");
    // Wait for the real 121 scan window; neither its phase nor action is
    // assigned. This leaves the rival closer to its first scheduled shot.
    for _ in 0..32 {
        let current = defense.world_objects().castle_defenders().iter()
            .find(|row| row.active && row.source_entity_index == child_slot)
            .expect("the originally produced defender survives the protected approach");
        if current.action == 121 && current.source_byte_3e % 15 == 0 { break; }
        defense.step_outer_turn(PlayerCommand::default(), 0);
    }
    let current = *defense.world_objects().castle_defenders().iter()
        .find(|row| row.active && row.source_entity_index == child_slot && row.action == 121
            && row.source_byte_3e % 15 == 0)
        .expect("ordinary source phase reaches its attack scan");
    let mut contact = current.position;
    crate::move_entity(&mut contact, current.yaw as i16, 0, 512);
    contact.z = defense.canonical_terrain().ground_height(contact).wrapping_add(256);
    defense.set_entity_position(rival, contact).unwrap();
    let event_start = defense.world_objects().events().len();
    let mut moved = false;
    let mut aimed = false;
    let mut arrow = false;
    let mut arrow_handles = Vec::new();
    let mut arrow_sound = false;
    let mut arrow_audio = false;
    let mut trace = Vec::new();
    for _ in 0..256 {
        let Some(current) = defense.world_objects().castle_defenders().iter()
            .find(|row| row.active && row.source_entity_index == child_slot).copied() else { break };
        moved |= current.position != initial_child_position;
        aimed |= current.action == 122 && current.target_sphere_slot == rival;
        defense.step_outer_turn(PlayerCommand::default(), 0);
        assert!(defense.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        for row in defense.world_objects().authored_class5_archer_children().iter().filter(|row|
            row.source_class == 9 && row.model == 13 && row.entity_id == player_slot
                && row.word_0x96 == rival)
        {
            arrow = true;
            if let Some(handle) = defense.session.state.live.arena.handle(row.source_entity_index)
                && !arrow_handles.contains(&handle) { arrow_handles.push(handle); }
        }
        arrow_sound |= defense.world_objects().events()[event_start..].iter().any(|event| matches!(event,
            EconomyEvent::PreparedSound { source_entity_index, sound_id: 33 | 34, .. }
                if arrow_handles.iter().any(|handle| handle.source_slot == *source_entity_index)));
        arrow_audio |= defense.effect_journal().records().iter().any(|record|
            matches!(record.effect, crate::campaign::journal::CampaignEffect::Flight(
                FlightEvent::PrepareSound { audio_site: crate::MissionAudioSite::ArcherArrow,
                    entity_index, player_index: -1, sound_id: 33 | 34 }
            ) if arrow_handles.iter().any(|handle| handle.source_slot == entity_index))
                && record.audio.is_some_and(|audio| audio.play_type == 3));
        if trace.len() < 48 {
            trace.push((current.source_byte_3e, current.action, current.position,
                defense.entities()[usize::from(rival)].position,
                defense.world_objects().authored_class5_archer_children().iter().filter(|row|
                    row.entity_id == player_slot && row.word_0x96 == rival)
                    .map(|row| (row.source_entity_index, row.position, row.life, row.yaw, row.pitch))
                    .collect::<Vec<_>>()));
        }
        if moved && aimed && arrow && arrow_sound && arrow_audio { break; }
    }
    assert!(moved && aimed && arrow && arrow_sound && arrow_audio,
        "public Castle defender must roam, aim and emit 9/13 with source audio: moved={moved} aimed={aimed} arrow={arrow} sound={arrow_sound} audio={arrow_audio}, defender={:?}, rival={:?}, trace={:?}",
        defense.world_objects().castle_defenders().iter().find(|row| row.source_entity_index == child_slot),
        defense.entities()[usize::from(rival)], trace);
    assert_eq!(defense.session.state.live.arena.handle(child_slot), Some(child_handle));

    // Exercise the source's last upgrade without farming through intermediate
    // stages. The acquired holder and root are real; the stage-five entry,
    // full stage-six Castle mana and player balance are controlled late-game
    // prerequisites, not a claim of earned campaign progression or mana.
    let mut upper = occupied.clone();
    let root_handle = upper.session.state.live.arena.handle(root_slot).unwrap();
    let holder_slot = upper.shared_spells().local_player.enabled_spell_holders
        [usize::from(CASTLE_SPELL_FAMILY)];
    let holder_handle = upper.session.state.live.arena.handle(holder_slot).unwrap();
    {
        let mut economy = upper.fixture_world_objects_mut();
        let root = economy.castle_at_mut(root_slot).unwrap();
        root.level = 5;
        root.action = 5;
        // Source state 0 advances to the next stage; state 3 rebuilds the
        // existing stage after damage.
        root.build_state = 0;
        assert!(economy.step_castle_action(root_slot));
        let root = economy.castle_at(root_slot).unwrap();
        assert_eq!((root.level, root.mana_capacity), (6, 317_400));
    }
    for _ in 0..128 {
        let ready = upper.world_objects().castle_at(root_slot).is_some_and(|root| {
            (root.level, root.action, root.build_state) == (6, 4, 0)
        }) && upper.shared_spells().pickup(holder_slot).is_some_and(|holder| holder.active_value == 0);
        if ready { break; }
        upper.step_outer_turn(PlayerCommand::default(), 0);
        assert!(upper.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(upper.world_objects().castle_at(root_slot).map(|root| (root.level, root.action, root.build_state)), Some((6, 4, 0)));
    assert_eq!(upper.session.state.live.arena.handle(root_slot), Some(root_handle));
    assert_eq!(upper.session.state.live.arena.handle(holder_slot), Some(holder_handle));
    assert_eq!(upper.shared_spells().pickup(holder_slot).unwrap().active_value, 0);
    assert!(upper.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(root_slot, 317_400));
    upper.step_outer_turn(PlayerCommand::default(), 0);
    upper.step_outer_turn(PlayerCommand {
        opcode: 31, argument_1: 2, argument_2: 0, ..PlayerCommand::default()
    }, 0);
    let holder = upper.shared_spells().pickup(holder_slot).unwrap().clone();
    assert_eq!(holder.max_mana, 320_000, "source stage-six tier-zero price");
    let max_mana = upper.shared_spells().player_entity().max_mana;
    assert!(max_mana >= holder.max_mana + 1_000,
        "the staged Castle and actual owned spheres must fund the source price: max={max_mana}");
    let staged_mana = holder.max_mana + 1_000;
    upper.fixture_shared_spells_mut().set_local_player_mana_for_test(staged_mana);
    upper.arena.entities[usize::from(player_slot)].set_mana(staged_mana);
    if let Some(fire) = upper.context.spell_fire.as_mut() { fire.caster.mana = staged_mana; }
    upper.set_entity_position(player_slot, recharge_position).unwrap();
    upper.state.yaw = recharge_yaw;
    upper.state.display_pitch = 0;
    upper.state.effective_pitch = 0;
    upper.state.target_speed = 0;
    upper.state.actual_speed = 0;
    let before = upper.shared_spells().player_entity().mana;
    upper.step_outer_turn(request, 0);
    let after = upper.shared_spells().player_entity();
    assert!(before - after.mana >= holder.max_mana || after.mana_regen <= -holder.max_mana,
        "last upgrade pays the actual source price: before={before}, after={}, regen={}", after.mana, after.mana_regen);
    let flyer = upper.world_objects().castle_projectiles().iter().find(|projectile| {
        projectile.target_castle_slot == root_slot && (projectile.source_byte_43, projectile.source_byte_44) == (10, 43)
    }).copied().expect("public input launches the last real Castle upgrade");
    let flyer_handle = upper.session.state.live.arena.handle(flyer.source_entity_index);
    let product = upper.world_objects().castle_children().iter().find(|child| {
        child.active && child.model == 43 && child.action == 45
            && child.parent_entity_index == 0 && child.id_entity_index == player_slot
    }).copied().expect("the last upgrade lands as the real model-43 child");
    let product_handle = upper.session.state.live.arena.handle(product.source_entity_index)
        .expect("the real upgrade child has a source generation");
    for _ in 0..128 {
        if upper.world_objects().castle_at(root_slot).is_some_and(|root| {
            (root.level, root.action, root.build_state) == (7, 4, 0)
        }) { break; }
        upper.step_outer_turn(PlayerCommand::default(), 0);
        assert!(upper.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    let root = upper.world_objects().castle_at(root_slot).expect("maximum Castle root");
    assert_eq!((root.level, root.action, root.build_state, root.mana_capacity), (7, 4, 0, 300_000_000));
    assert_eq!((root.source_id_entity_index, root.player_entity_index), (player_slot, player_slot));
    assert_eq!(upper.session.state.live.arena.handle(root_slot), Some(root_handle));
    assert_eq!(upper.session.state.live.arena.handle(holder_slot), Some(holder_handle));
    if let Some(flyer_handle) = flyer_handle {
        assert_ne!(upper.session.state.live.arena.handle(flyer.source_entity_index), Some(flyer_handle),
            "the completed upgrade flyer generation is reclaimed");
    }
    assert_ne!(upper.session.state.live.arena.handle(product.source_entity_index), Some(product_handle),
        "the completed model-43 child generation is reclaimed");
    assert!(upper.campaign_entity_presentations(0).unwrap().iter().any(|row| {
        row.entity_index == root_slot && row.source_id == player_slot
    }), "maximum Castle reaches the real presentation consumer");
    for _ in 0..32 {
        if upper.shared_spells().pickup(holder_slot).is_some_and(|holder| holder.active_value == 0) { break; }
        upper.step_outer_turn(PlayerCommand::default(), 0);
    }
    upper.step_outer_turn(PlayerCommand {
        opcode: 31, argument_1: 2, argument_2: 0, ..PlayerCommand::default()
    }, 0);
    let capped_holder = upper.shared_spells().pickup(holder_slot).unwrap();
    assert_eq!((capped_holder.active_value, capped_holder.max_mana), (0, 300_000_000));
    assert!(upper.shared_spells().player_entity().max_mana < capped_holder.max_mana,
        "the real stage-seven sentinel must remain unaffordable in this controlled state");
    upper.step_outer_turn(request, 0);
    for _ in 0..4 { upper.step_outer_turn(PlayerCommand::default(), 0); }
    assert_eq!(upper.world_objects().castle_at(root_slot).unwrap().level, 7);
    assert!(!upper.world_objects().castle_projectiles().iter().any(|projectile| projectile.active
        && projectile.target_castle_slot == root_slot), "the unaffordable boundary cannot create another upgrade flyer");

    // A controlled full stage-seven Castle can fund the source's sentinel
    // price. This is not earned mana: it drives the actual public producer
    // through the otherwise unreachable 609E0 mailbox guard without changing
    // that price, manufacturing the child, or writing the result mailbox.
    assert_eq!(upper.world_objects().castle_at(root_slot).unwrap().mana_capacity, 300_000_000);
    assert!(upper.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(root_slot, 300_000_000));
    upper.step_outer_turn(PlayerCommand::default(), 0);
    upper.step_outer_turn(PlayerCommand::default(), 0);
    let max_mana = upper.shared_spells().player_entity().max_mana;
    assert!(max_mana >= 300_001_000, "the staged Castle and owned spheres must publish the real capacity: {max_mana}");
    assert_eq!(upper.shared_spells().pickup(holder_slot).unwrap().active_value, 0);
    upper.fixture_shared_spells_mut().set_local_player_mana_for_test(300_001_000);
    upper.arena.entities[usize::from(player_slot)].set_mana(300_001_000);
    if let Some(fire) = upper.context.spell_fire.as_mut() { fire.caster.mana = 300_001_000; }
    let before = upper.shared_spells().player_entity().mana;
    upper.step_outer_turn(request, 0);
    let after = upper.shared_spells().player_entity();
    assert!(before - after.mana >= 300_000_000 || after.mana_regen <= -300_000_000,
        "funded boundary must consume or queue the full source sentinel price");
    assert!(upper.world_objects().castle_projectiles().iter().any(|projectile| {
        projectile.target_castle_slot == root_slot && (projectile.source_byte_43, projectile.source_byte_44) == (10, 43)
    }), "funded stage-seven input must still launch the real upgrade flyer");
    let boundary_product = upper.world_objects().castle_children().iter().find(|child| {
        child.active && child.model == 43 && child.action == 45
            && child.parent_entity_index == 0 && child.id_entity_index == player_slot
    }).copied().expect("the funded stage-seven flyer lands as the real model-43 child");
    let boundary_handle = upper.session.state.live.arena.handle(boundary_product.source_entity_index)
        .expect("the stage-seven child has a source generation");
    let mut product_visited = false;
    let mut root_visited_after_product = false;
    for _ in 0..16 {
        for event in upper.dispatch_events() {
            match event {
                Mc2DispatchEvent::DynamicArena { source_slot, kind: ArenaObjectKind::CastleChild, .. }
                    if *source_slot == boundary_product.source_entity_index => product_visited = true,
                // Existing roots publish the Castle receipt; DynamicArena's
                // CastleRoot receipt is only for a root born in this pass.
                Mc2DispatchEvent::Castle { source_slot, advanced: true, .. }
                    if *source_slot == root_slot && product_visited => root_visited_after_product = true,
                _ => {}
            }
        }
        if product_visited && root_visited_after_product
            && upper.session.state.live.arena.handle(boundary_product.source_entity_index) != Some(boundary_handle) { break; }
        upper.step_outer_turn(PlayerCommand::default(), 0);
        assert!(upper.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert!(product_visited && root_visited_after_product,
        "the real upgrade child and its root must both receive their ordered source visits: product_visited={product_visited}, root_visited_after_product={root_visited_after_product}, product={boundary_product:?}, root={:?}, events={:?}",
        upper.world_objects().castle_at(root_slot), upper.dispatch_events());
    assert_ne!(upper.session.state.live.arena.handle(boundary_product.source_entity_index), Some(boundary_handle),
        "the stage-seven model-43 child is reclaimed on the following pass");
    let root = upper.world_objects().castle_at(root_slot).unwrap();
    assert_eq!((root.level, root.action, root.build_state, root.source_word_80), (7, 4, 0, 0),
        "the maximum-stage owner mailbox is consumed without constructing stage eight");
    assert_eq!(upper.session.state.live.arena.handle(root_slot), Some(root_handle));
    assert!(upper.shared_spells().pickup(holder_slot).unwrap().active_value > 0,
        "the successful maximum-stage hit retains the source holder instead of the missed-product cleanup");
}

#[test]
fn level_two_castle_upgrade_product_reclaims_at_next_entity_pass() {
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection =
        NativeWorld::inspect_level2_with_owner_cache(level_two_fixture_path(), &gameplay_cache)
            .expect("qualified Level 2 gameplay component");
    let mut session = inspection
        .level2_reset_session()
        .expect("multi-pass Castle upgrade session");
    let owner_entity_index = session.state.entity_index;
    let root_slot = session
        .fixture_world_objects_mut()
        .build_castle(
            Position {
                x: 8_192,
                y: 8_192,
                z: 0,
            },
            owner_entity_index,
        )
        .expect("real Castle relation");
    let root_position = session.world_objects().castle().expect("Castle root").position;
    let holder_slot = session
        .shared_spells()
        .dynamic_pickups
        .iter()
        .find(|holder| holder.model == 2)
        .expect("family-2 holder")
        .index;
    let flyer_slot = session
        .fixture_world_objects_mut()
        .spawn_castle_projectile(root_position, owner_entity_index, holder_slot, 0, 0, 0)
        .expect("occupied Castle flyer");
    let flyer_generation = session.world_objects().slot_generation(flyer_slot);
    let slot_generations_before = session.world_objects().slots.slot_generations.clone();

    session.step_outer_turn(PlayerCommand::default(), 1);
    let product_event = session
        .dispatch_events()
        .iter()
        .find_map(|event| match event {
            Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: ArenaObjectKind::CastleChild,
            } => Some((*pass, *source_slot)),
            _ => None,
        })
        .expect("pass-zero landing dispatches the 10/43 product");
    assert_eq!(product_event.0, 0);
    let product_slot = product_event.1;
    let product_generation_before = slot_generations_before
        .get(&product_slot)
        .copied()
        .unwrap_or_default();
    assert_ne!(
        (product_slot, product_generation_before),
        (flyer_slot, flyer_generation),
        "the class-10 landing product has its own source identity"
    );
    assert_eq!(
        session
            .dispatch_events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Mc2DispatchEvent::DynamicArena {
                        pass: 1,
                        source_slot,
                        ..
                    } if *source_slot == product_slot
                )
            })
            .count(),
        0,
        "the next source-pass prologue reclaims the disabled product before the cursor"
    );
    assert_eq!(session.world_objects().player_castle_entity_index(), root_slot);
    assert!(!session.world_objects().castle_children().iter().any(|child| {
        child.active && child.source_class == 10 && child.model == 43 && child.action == 45
    }));
    assert!(!session.world_objects().castle_children().iter().any(|child| {
        child.source_entity_index == product_slot && child.source_class == 10 && child.model == 43 && child.action == 45
    }), "the old product row must not survive inactive beside a replacement");
    let product_generation = product_generation_before.wrapping_add(1);
    let product_handle = crate::campaign::source_arena::SourceEntityHandle {
        source_slot: product_slot,
        generation: product_generation,
    };
    assert!(session.session.state.live.arena.resolve(product_handle).is_none(),
        "the original model-43 generation must not resolve after the source prepass");
    let final_generation = session.world_objects().slot_generation(product_slot);
    let replacement = session
        .world_objects()
        .live_arena_cursor_rows()
        .iter()
        .find(|row| row.source_slot == product_slot)
        .copied();
    if let Some(replacement) = replacement {
        assert!(
            final_generation > product_generation,
            "same-slot reuse must advance the source generation"
        );
        assert_eq!(replacement.kind, ArenaObjectKind::CastleChild);
        let child = session.world_objects().castle_children().iter()
            .find(|child| child.source_entity_index == product_slot)
            .expect("reused slot is the construction child");
        assert_eq!((child.source_class, child.model, child.action, child.parent_entity_index),
            (10, 42, 44, root_slot));
        assert!(child.active);
        assert_eq!(child.control_flags & 0x4, 0);
        assert!(!session.world_objects().map_chains().is_linked(product_slot),
            "sub_50370 constructs model42 without map linkage");
        assert!(!session.world_objects().slots.free_slots.contains(&product_slot));
    } else {
        assert_eq!(final_generation, product_generation);
        assert!(!session.world_objects().map_chains().is_linked(product_slot));
        assert!(session.world_objects().slots.free_slots.contains(&product_slot));
    }
}
