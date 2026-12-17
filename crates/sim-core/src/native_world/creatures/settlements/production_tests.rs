use super::*;
use crate::campaign::{CampaignSession, spec::CampaignSelection};
use std::{collections::BTreeMap, path::PathBuf};

fn ordinary_level_two() -> crate::native_world::Mc2Simulation {
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let package = std::env::var_os("MC_CAMPAIGN_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| private.join("generated/mc-1pb-16-level2-full-build-v2"));
    // The current packet carries the complete retained BUILD bank. The
    // normal simulation entry needs no separately bound presentation or
    // Castle cache; an explicitly supplied cache still gets its full
    // identity validation through the existing cached entry point.
    let session = if let Some(cache) = std::env::var_os("MC_LEVEL2_GAMEPLAY_CACHE_V5") {
        CampaignSession::open_with_owner_cache(
            package,
            PathBuf::from(cache),
            CampaignSelection::LEVEL2,
        )
    } else {
        CampaignSession::open(package, CampaignSelection::LEVEL2)
    };
    session
        .expect("actual Level2 package with its retained owner BUILD bank")
        .simulation()
        .clone()
}

fn ordinary_level_seven() -> crate::native_world::Mc2Simulation {
    let package = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
        || crate::campaign::test_fixtures::installed_ordinary_package(7),
        PathBuf::from,
    );
    CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
        .expect("actual ordinary Level7 package")
        .simulation()
        .clone()
}

#[test]
fn house_born_villager_death_feedback_uses_kill_credit() {
    let mut session = ordinary_level_two();
    let player = session.state.entity_index;
    let live = &mut session.session.state.live;
    let house = live.ordinary.houses.houses()[0];
    let slot = live
        .arena
        .allocate_house_resident(
            house.entity_index,
            0,
            crate::world::settlement::HouseResidentRequest {
                position: house.position,
                model: 13,
                action: 105,
                attacker_entity_index: 0,
            },
            &mut live.terrain,
        )
        .unwrap();
    let resident = live
        .arena
        .house_residents
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    // The combat mailbox has already selected action108 and kill credit.
    // Current attacker deliberately differs to check the returned consumer key.
    resident.action = 108;
    resident.reset_counter = 0;
    resident.kill_credit_entity = player;
    resident.current_attacker = 0;
    let resident = *resident;
    resident.publish_source(&mut live.arena.entities[usize::from(slot)]);
    let models = std::array::from_fn(|_| Vec::new());
    let step = live
        .ordinary
        .step_settlement_source(
            &mut live.arena,
            &mut live.terrain,
            slot,
            &[],
            &mut live.core.runtime,
            &models,
            &[player],
            &session.session.definition.presentation.particles,
        )
        .unwrap()
        .unwrap();
    assert_eq!(step.feedback_entity, Some(player));
    assert_eq!(live.arena.entities[usize::from(slot)].action, 109);
}

#[test]
fn house_born_settlements_consume_forced_motion_latch_once() {
    let mut session = ordinary_level_two();
    let live = &mut session.session.state.live;
    let house = live.ordinary.houses.houses()[0];
    let models = std::array::from_fn(|_| Vec::new());
    for (model, action) in [(12, 97), (13, 105), (14, 113)] {
        let slot = live
            .arena
            .allocate_house_resident(
                house.entity_index,
                0,
                crate::world::settlement::HouseResidentRequest {
                    position: house.position,
                    model,
                    action,
                    attacker_entity_index: 0,
                },
                &mut live.terrain,
            )
            .unwrap();
        let resident = live
            .arena
            .house_residents
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        resident.phase = 1;
        // Controlled output of sub_33340: the wind has already supplied
        // this position/yaw and requests skipping one ground move.
        resident.control_flags |= 0x800;
        let before = *resident;
        before.publish_source(&mut live.arena.entities[usize::from(slot)]);
        live.ordinary
            .step_settlement_source(
                &mut live.arena,
                &mut live.terrain,
                slot,
                &[],
                &mut live.core.runtime,
                &models,
                &[],
                &session.session.definition.presentation.particles,
            )
            .unwrap()
            .expect("ordinary settlement callback");
        let after = live
            .arena
            .house_residents
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(
            (after.position, after.yaw),
            (before.position, before.yaw),
            "model {model}"
        );
        assert_eq!(after.control_flags & 0x800, 0, "model {model}");
        assert_eq!(after.phase, 2, "the callback epilogue still advances");
        assert_eq!(
            live.arena.entities[usize::from(slot)].control_flags & 0x800,
            0
        );
    }
}

#[test]
fn ordinary_level_seven_reset_traders_preserve_packets_and_reach_callbacks() {
    let mut session = ordinary_level_seven();
    let before = session
        .session
        .state
        .live
        .arena
        .reset_hash_with_terrain(&session.session.state.live.terrain);
    session
        .session
        .state
        .live
        .arena
        .adopt_reset_settlement_sources();
    assert_eq!(
        session
            .session
            .state
            .live
            .arena
            .reset_hash_with_terrain(&session.session.state.live.terrain,),
        before,
        "reset adoption must be idempotent, without RNG or allocator changes"
    );
    let rows = session
        .world_objects()
        .house_residents()
        .iter()
        .filter(|row| row.initial_package && row.model == TRADER_MODEL)
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .map(|row| row.source_entity_index)
            .collect::<Vec<_>>(),
        [101, 102, 103, 104]
    );
    for row in &rows {
        assert_eq!((row.action, row.stage_var_1, row.stage_var_2), (113, 0, 0));
        let original = &session.entities()[usize::from(row.source_entity_index)];
        let mut projected = original.clone();
        row.publish_source(&mut projected);
        assert_eq!(
            projected.record_bytes(),
            original.record_bytes(),
            "adopted Trader {} changed its source packet",
            row.source_entity_index
        );
    }
    session.step_level2_source_pass(0);
    assert!(
        !session
            .dispatch_events()
            .iter()
            .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
        "ordinary Level7 source dispatch failed: {:?}",
        session.dispatch_events()
    );
    for old in rows {
        let current = session
            .world_objects()
            .house_residents()
            .iter()
            .find(|row| row.source_entity_index == old.source_entity_index)
            .unwrap();
        assert_eq!(current.phase, old.phase.wrapping_add(1));
        assert_eq!(
            session.entities()[usize::from(current.source_entity_index)].phase,
            current.phase
        );
        eprintln!(
            "actual Level7 reset Trader {} -> action {} phase {} target {} at {:?}",
            current.source_entity_index,
            current.action,
            current.phase,
            current.target_entity_index,
            current.position
        );
    }
}

fn village_placement_through_authoring() -> crate::native_world::Mc2Simulation {
    use crate::campaign::backend::load_mc2_campaign;
    use crate::game_definition::{
        ChangeSetBuilder, PublicationFault, RequestedTiming, WorkspaceStore, default_catalog,
    };
    use crate::level_definition::TilePosition;
    let private = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let package = std::env::var_os("MC_CAMPAIGN_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| private.join("generated/mc-1pb-16-level2-full-build-v2"));
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&package, &catalog).unwrap();
    let id = sim_definition::adapter::stable_entity_id("creature.villager.at_123_179").unwrap();
    let workspace = std::env::temp_dir().join(format!(
        "mc-1pb-16-settlement-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let store = WorkspaceStore::create(&workspace, "settlement-placement", base.clone()).unwrap();
    let change = ChangeSetBuilder::new(
        "settlement-placement",
        &base,
        "villager-near-real-house",
        RequestedTiming::SessionReset,
    )
    .move_entity_from(
        id,
        TilePosition { x: 123, y: 179 },
        // Retained terrain tile 72/84 is clear ground (type 2), outside
        // House 12's BUILD footprint and within its entry range. Slot 78
        // has no reset target; slot 77 already targets distant House 21.
        TilePosition { x: 72, y: 84 },
    )
    .build()
    .unwrap();
    let validation = store.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let mut session = CampaignSession::open(&package, CampaignSelection::LEVEL2).unwrap();
    let published = store.active_definition().unwrap();
    session
        .apply_semantic_level_variant(published.level_definition().unwrap())
        .unwrap();
    eprintln!(
        "actual Level2 typed placement workspace {}",
        workspace.display()
    );
    session.simulation().clone()
}

fn ordinary_group_three_through_controls(session: &mut crate::native_world::Mc2Simulation) {
    session.select_campaign_entry_stage();
    let features = session.mission().authored_features().to_vec();
    let point = |index| {
        features
            .iter()
            .find(|row| row.index == index)
            .unwrap()
            .world_position(0)
    };
    let player = session.state.entity_index;
    let step_at = |session: &mut crate::native_world::Mc2Simulation, position, turns| {
        for _ in 0..turns {
            session
                .set_entity_position(player, position)
                .unwrap();
            session.step_outer_turn(crate::PlayerCommand::default(), 0);
        }
    };
    step_at(session, point(11), 1);
    if !session
        .world_objects()
        .authored_switch_producers()
        .iter()
        .any(|row| row.authored_index == 42)
    {
        let row = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|row| row.authored_index == 41)
            .copied()
            .expect("ordinary row11 produced area-exit41");
        let mut outside = row.position;
        outside.x = outside.x.wrapping_add(0x8000);
        step_at(session, outside, 16);
    }
    step_at(session, point(42), 16);
    assert_eq!(
        session
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|row| row.model == 14 && (125..=151).contains(&row.authored_index))
            .count(),
        27
    );
}

fn household_counts(session: &crate::native_world::Mc2Simulation) -> BTreeMap<u16, i32> {
    let live = &session.session.state.live;
    live.arena
        .settlement_source_views(
            &live.ordinary.houses,
            live.ordinary.villagers.villagers(),
            &live.ordinary.house_parameters,
        )
        .iter()
        .filter(|row| (row.class, row.model) == (10, 45))
        .filter_map(|row| {
            crate::native_world::creatures::settlements::trader::target_in_arena(
                &live.arena,
                &live.ordinary.houses,
                row.source_entity_index,
            )
            .map(|target| (target.entity_index, target.dword_0x10))
        })
        .collect()
}

#[test]
fn authored_villager_placement_joins_the_authoritative_household() {
    let mut session = village_placement_through_authoring();
    let slot = 78;
    let placed = session
        .ordinary()
        .villagers()
        .iter()
        .find(|row| row.entity_index == slot)
        .unwrap();
    assert_eq!((placed.position.x >> 8, placed.position.y >> 8), (72, 84));
    assert_eq!(placed.target_entity_index, None);
    assert_eq!((placed.stage_var_1, placed.stage_var_2), (0, 0));
    // Two ordinary 40-phase decisions select and enter the nearby home.
    for pass in 0..128_u16 {
        let before = household_counts(&session);
        session.step_level2_source_pass((pass % 3) as u8);
        let villager = session
            .ordinary()
            .villagers()
            .iter()
            .find(|row| row.entity_index == slot)
            .unwrap_or_else(|| {
                panic!("authored Villager {slot} reclaimed before household entry at pass {pass}")
            });
        assert!(
            villager.life >= 0,
            "authored Villager died at pass {pass}: {villager:?}"
        );
        if villager.action == 108 && villager.reset_counter == 1 {
            let target = villager
                .target_entity_index
                .expect("accepted household remains the target");
            assert_eq!(target, 12);
            let occupants = household_counts(&session)[&target];
            assert_eq!(occupants, before[&target] + 1);
            assert_eq!(
                session.entities()[usize::from(target)].source_dword_10(),
                occupants
            );
            eprintln!(
                "actual Level2 Villager {} -> House {} occupants {} at source pass {}",
                villager.entity_index, target, occupants, pass
            );
            session.step_level2_source_pass(0);
            assert!(session.entities()[usize::from(slot)].drawing_disabled());
            session.step_level2_source_pass(1);
            assert_eq!(session.entities()[usize::from(slot)].class, 0);
            return;
        }
    }
    panic!(
        "ordinary imported villagers never joined a household; live rows {:?}; eligible houses {:?}",
        session.ordinary().villagers(),
        session
            .ordinary()
            .houses()
            .iter()
            .filter(|house| house.parameter.produces_villagers())
            .map(|house| (
                house.entity_index,
                house.position,
                house.occupants,
                house.capacity
            ))
            .collect::<Vec<_>>()
    );
}

#[test]
fn ordinary_authored_traders_follow_their_source_stage_route() {
    let mut session = ordinary_level_two();
    ordinary_group_three_through_controls(&mut session);
    use crate::native_world::creatures::archer::ArcherStageRuntime;
    let route = |index| session.runtime().descriptor(index).unwrap();
    assert_eq!(
        (
            route(1).kind,
            route(1).next,
            route(1).point.x,
            route(1).point.y
        ),
        (1, 2, 116 << 8, 13 << 8)
    );
    assert_eq!(
        (route(2).kind, route(2).next, route(2).scalar),
        (6, 3, 2000)
    );
    assert_eq!(
        (
            route(3).kind,
            route(3).next,
            route(3).point.x,
            route(3).point.y
        ),
        (1, 4, 2 << 8, 153 << 8)
    );
    assert_eq!(
        (route(4).kind, route(4).next, route(4).scalar),
        (6, 5, 2020)
    );
    assert_eq!((route(5).kind, route(5).next), (1, 0));
    let before = *session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.authored_index == 125)
        .unwrap();
    for pass in 0..64 {
        session.step_level2_source_pass(pass % 3);
    }
    let row = session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.source_entity_index == before.source_entity_index)
        .unwrap();
    let behavior =
        session.session.state.live.arena.house_residents.traders[&row.source_entity_index];
    // These actors follow three waypoints and 4020 waiting passes before
    // free trade. Bypassing their StageVars must not satisfy this gate.
    assert_eq!((row.action, behavior.index, behavior.mode), (119, 1, 1));
    assert_eq!(row.word_0x96_150, 0);
    assert_eq!(row.source_byte_3e, before.source_byte_3e.wrapping_add(64));
    assert_ne!(row.position, before.position);
    let raw = &session.entities()[usize::from(row.source_entity_index)];
    assert_eq!(raw.position, row.position);
    assert_eq!((raw.action, raw.phase), (row.action, row.source_byte_3e));
    assert_eq!((raw.record_bytes()[76], raw.record_bytes()[77]), (1, 1));
    assert!(
        session
            .world_objects()
            .map_chains
            .is_linked(row.source_entity_index)
    );
    eprintln!(
        "actual group3 Trader {} follows source route 1 in action119 at {:?}",
        row.source_entity_index, row.position
    );
}

#[test]
fn ordinary_level_seven_reset_trader_joins_the_authoritative_household() {
    let mut session = ordinary_level_seven();
    for pass in 0..1024_u16 {
        let before = household_counts(&session);
        session.step_level2_source_pass((pass % 3) as u8);
        if pass % 64 == 0 && std::env::var_os("MC_SETTLEMENT_TRACE").is_some() {
            let trader = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|row| row.initial_package && row.model == TRADER_MODEL);
            let target = trader.and_then(|row| {
                crate::native_world::creatures::settlements::trader::target_in_arena(
                    &session.session.state.live.arena,
                    &session.session.state.live.ordinary.houses,
                    row.target_entity_index,
                )
            });
            eprintln!("ordinary Level7 Trader pass {pass}: {trader:?}; target {target:?}");
        }
        if let Some(row) = session.world_objects().house_residents().iter().find(|row| {
            row.initial_package
                && row.model == TRADER_MODEL
                && row.action == 116
                && row.reset_counter == 1
        }) {
            let slot = row.source_entity_index;
            let target = row.target_entity_index;
            let occupants = household_counts(&session)[&target];
            assert!(occupants > before[&target]);
            assert_eq!(
                session.entities()[usize::from(target)].source_dword_10(),
                occupants
            );
            eprintln!(
                "actual Level7 reset Trader {} -> House {} occupants {} at source pass {}",
                slot, target, occupants, pass
            );
            session.step_level2_source_pass(0);
            assert!(session.entities()[usize::from(slot)].drawing_disabled());
            session.step_level2_source_pass(1);
            assert!(
                !session
                    .world_objects()
                    .house_residents()
                    .iter()
                    .any(|row| row.source_entity_index == slot)
            );
            return;
        }
    }
    panic!(
        "ordinary free Level7 Traders never joined a household; final rows {:?}; dispatch {:?}",
        session
            .world_objects()
            .house_residents()
            .iter()
            .filter(|row| row.model == TRADER_MODEL)
            .collect::<Vec<_>>(),
        session.dispatch_events()
    );
}

#[test]
fn authored_trader_household_write_survives_the_next_house_callback() {
    let mut session = ordinary_level_two();
    let house = *session
        .ordinary()
        .houses()
        .iter()
        .find(|house| house.active && house.parameter.produces_villagers())
        .unwrap();
    let live = &mut session.session.state.live;
    let source = live
        .arena
        .objects
        .allocate_authored_trader(
            125,
            house.position,
            TRADER_CLASS_PROPERTIES.max_life,
            &live.terrain,
        )
        .unwrap();
    let slot = source.source_entity_index;
    let source = live
        .arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|source| source.source_entity_index == slot)
        .unwrap();
    source.word_0x96_150 = house.entity_index;
    source.source_byte_3e = 0;
    // The source control input is a selected near household. No house
    // capacity or population is changed to arrange a successful result.
    session.step_level2_source_pass(0);
    let owned = *session
        .ordinary()
        .houses()
        .iter()
        .find(|candidate| candidate.entity_index == house.entity_index)
        .unwrap();
    assert_eq!(owned.occupants, house.occupants + 1);
    assert_eq!(
        session.entities()[usize::from(house.entity_index)].source_dword_10(),
        owned.occupants
    );
    let trader = session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|source| source.source_entity_index == slot)
        .unwrap();
    assert_eq!((trader.action, trader.dword_0x10), (116, 1));
    session.step_level2_source_pass(1);
    assert!(session.entities()[usize::from(slot)].drawing_disabled());
    assert!(
        session
            .ordinary()
            .houses()
            .iter()
            .find(|candidate| candidate.entity_index == house.entity_index)
            .unwrap()
            .occupants
            >= owned.occupants
    );
    session.step_level2_source_pass(2);
    assert!(
        !session
            .world_objects()
            .authored_class5()
            .iter()
            .any(|source| source.source_entity_index == slot)
    );
    assert!(
        !session
            .session
            .state
            .live
            .arena
            .objects
            .house_residents
            .traders
            .contains_key(&slot)
    );
}

#[test]
fn staged_settlement_expiry_reaches_effect_and_following_pass_reclaim() {
    let mut session = ordinary_level_two();
    let slot = session.ordinary().villagers()[0].entity_index;
    let parent = session.state.entity_index;
    let live = &mut session.session.state.live;
    let actor = live
        .ordinary
        .villagers
        .villagers_mut()
        .iter_mut()
        .find(|row| row.entity_index == slot)
        .unwrap();
    // Controlled regression input to the real scheduled callback, distinct
    // from the ordinary owner-data household proof above.
    actor.stage_var_2 = 16;
    actor.stage.parent = parent;
    actor.stage.remaining = 0;
    actor.action = 105;
    actor.publish_source(&mut live.arena.entities[usize::from(slot)]);
    let effect_position = actor.position;
    let effects_before = live
        .arena
        .entities
        .iter()
        .filter(|row| row.active && (row.class, row.model) == (10, 0))
        .map(|row| row.index)
        .collect::<std::collections::BTreeSet<_>>();
    session.step_level2_source_pass(0);
    assert!(session.entities()[usize::from(slot)].drawing_disabled());
    assert_eq!(session.entities()[usize::from(slot)].class, 5);
    assert!(session.entities().iter().any(|row| row.active
        && (row.class, row.model) == (10, 0)
        && !effects_before.contains(&row.index)
        && row.position.x == effect_position.x
        && row.position.y == effect_position.y
        && row.subspell_index == 400
        && row.array_pitch() == 128
        && row.array_fov() == 128));
    session.step_level2_source_pass(1);
    assert_eq!(session.entities()[usize::from(slot)].class, 0);
    assert!(
        !session
            .ordinary()
            .villagers()
            .iter()
            .any(|row| row.entity_index == slot)
    );
}

#[test]
fn settlement_contact_preserves_selected_target_and_source_mailbox_rules() {
    let mut session = ordinary_level_two();
    let live = &mut session.session.state.live;
    let house = live.ordinary.houses.houses()[0];
    let slot = house.entity_index;
    assert!(
        !live
            .ordinary
            .houses
            .submit_source_damage(slot, 12, house.source_id)
    );
    assert!(
        live.ordinary
            .houses
            .submit_source_contact(slot, 12, house.source_id)
    );
    assert!(live.ordinary.houses.submit_source_contact(slot, 7, 0));
    assert_eq!(live.ordinary.houses.houses()[0].pending_damage, 7);
    assert!(
        live.ordinary
            .houses
            .submit_source_contact(slot, 5, house.source_id)
    );
    assert_eq!(live.ordinary.houses.houses()[0].pending_damage, 12);
    let villager = live.ordinary.villagers.villagers()[0].clone();
    let slot = villager.entity_index;
    assert!(
        !live
            .ordinary
            .villagers
            .submit_source_damage(slot, 12, villager.source_id)
    );
    assert!(
        live.ordinary
            .villagers
            .submit_source_contact(slot, 12, villager.source_id)
    );
    assert!(live.ordinary.villagers.submit_source_contact(slot, 7, 0));
    assert_eq!(live.ordinary.villagers.villagers()[0].pending_damage, 7);
    assert!(
        live.ordinary
            .villagers
            .submit_source_contact(slot, 5, villager.source_id)
    );
    assert_eq!(live.ordinary.villagers.villagers()[0].pending_damage, 12);
}

#[test]
fn ordinary_level_two_villager_death_publishes_and_reclaims_the_actual_target_row() {
    let mut session = ordinary_level_two();
    let initial = session
        .ordinary()
        .villagers()
        .iter()
        .find(|row| row.active && row.action == 105)
        .unwrap()
        .clone();
    let slot = initial.entity_index;
    let attacker = session.state.entity_index;
    session
        .fixture_ordinary_mut()
        .inject_villager_damage(slot, initial.life + 1, attacker.cast_signed())
        .unwrap();
    session.step_level2_source_pass(0);
    let row = session
        .ordinary()
        .villagers()
        .iter()
        .find(|row| row.entity_index == slot)
        .unwrap();
    let raw = &session.entities()[usize::from(slot)];
    assert_eq!(row.life, -1);
    assert_eq!(raw.life, row.life);
    assert_eq!(raw.position, row.position);
    assert_eq!(raw.action, row.action);
    assert_eq!(raw.phase, row.phase);
    assert_eq!(
        u16::from_le_bytes([raw.record_bytes()[42], raw.record_bytes()[43]]),
        attacker
    );
    assert_eq!(row.action, 108);
    for pass in 0..16 {
        session.step_level2_source_pass(pass % 3);
        if let Some(row) = session
            .ordinary()
            .villagers()
            .iter()
            .find(|row| row.entity_index == slot)
            && !row.active
        {
            assert!(
                session.entities()[usize::from(slot)].active,
                "hidden row is retained in this pass"
            );
            assert!(session.entities()[usize::from(slot)].drawing_disabled());
            session.step_level2_source_pass((pass + 1) % 3);
            assert!(
                !session
                    .ordinary()
                    .villagers()
                    .iter()
                    .any(|row| row.entity_index == slot)
            );
            assert_eq!(
                session.entities()[usize::from(slot)].class,
                0,
                "following pass retires the targeting header"
            );
            return;
        }
    }
    panic!("ordinary imported Villager did not reach its phase-gated removal");
}

#[test]
fn public_fireball_kills_reset_villager_and_reclaims_its_target() {
    use crate::PlayerCommand;
    use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt};
    use crate::level_definition::CreatureKind;
    use crate::native_world::{Mc2DispatchEvent, area_damage};
    use crate::villager::VillagerStepEffect;
    use std::collections::BTreeSet;

    let mut session = ordinary_level_two();
    let player = session.state.entity_index;
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    // Only the player's resources and encounter position are controlled.
    {
        let live = &mut session.session.state.live;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, 200_000);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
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
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = 200_000;
        }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    let victim = session
        .ordinary()
        .villagers()
        .iter()
        .find(|row| row.active && row.action == 105 && row.life > 0)
        .expect("a living ordinary reset Villager")
        .clone();
    let handle = session.source_arena().handle(victim.entity_index).unwrap();
    let player_handle = session.source_arena().handle(player).unwrap();
    let page = |session: &crate::native_world::Mc2Simulation| {
        session
            .creature_page_sources()
            .find(|row| row.identity.handle == handle)
    };
    let initial_page = page(&session).expect("the original Villager is publicly observable");
    assert_eq!(initial_page.identity.kind, CreatureKind::Villager);
    assert_eq!(initial_page.health, Some((victim.life, victim.max_life)));
    assert!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| {
                row.entity_index == handle.source_slot
                    && row.source_id == victim.source_id
                    && row.render_parameter_index == victim.render_parameter_index
            }),
        "the living original Villager must reach the real presentation consumer"
    );
    assert!(
        session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Villager)
            .any(|root| root.handle == handle && root.living)
    );
    assert!(session.source_arena().rebuilt_class5_model_slots()[13].contains(&handle.source_slot));
    let fire = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 0)
        .unwrap() as i8;
    let mut launches = BTreeSet::new();
    let mut paid_launches = BTreeSet::new();
    let mut queued_payment: Option<(Vec<(u16, u32, u16)>, i32)> = None;
    let mut births = BTreeSet::new();
    let mut callbacks = Vec::new();
    let mut death = None;
    let mut death_before = None;
    let mut carried_from = None;
    let mut death_carried_from = None;
    let mut hidden = false;
    let mut burst = false;
    let mut reclaimed = false;
    let mut trace = Vec::new();
    for turn in 0..512 {
        let current = session
            .ordinary()
            .villagers()
            .iter()
            .find(|row| row.entity_index == handle.source_slot)
            .cloned();
        let ready = session.shared_spells().pickup(fire).is_some_and(|holder| {
            holder.active_value == 0
                && session.shared_spells().player_entity().mana >= holder.max_mana
        });
        let mut command = PlayerCommand::default();
        if death.is_none()
            && ready
            && session.source_arena().handle(handle.source_slot) == Some(handle)
            && let Some(row) = current.as_ref().filter(|row| row.active && row.life >= 0)
        {
            let yaw = 1024_i16;
            let mut launch = row.position;
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 1536);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw
                .wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity)
                & 0x07ff;
            let hand = if parent.control_flags & 0x0100 != 0 {
                Some(parent_yaw.wrapping_sub(512))
            } else if parent.control_flags & 0x0200 != 0 {
                Some(parent_yaw.wrapping_add(512))
            } else {
                None
            };
            if let Some(hand) = hand {
                crate::move_entity(&mut position, hand.wrapping_add(1024), 0, 256);
            }
            let centre = row.position.z.wrapping_add(row.collision_vertical_offset);
            position.z = centre
                .wrapping_sub(parent.array_fov())
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(position)
                        .wrapping_add(256),
                )
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(launch)
                        .wrapping_add(256),
                );
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                launch,
                Position {
                    z: centre,
                    ..row.position
                },
            );
            session
                .set_entity_position(player, position)
                .unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand {
                opcode: 6,
                argument_1: fire_ui,
                flags: 0x40,
                ..PlayerCommand::default()
            };
        }
        let cost = session.shared_spells().pickup(fire).unwrap().max_mana;
        let callback_start = callbacks.len();
        area_damage::start_effect_damage_trace(handle.source_slot);
        area_damage::start_fireball_launch_trace();
        session.step_outer_turn(command, 0);
        let new_launches = area_damage::take_fireball_launch_trace();
        births.extend(area_damage::take_fireball_impact_birth_trace());
        callbacks.extend(area_damage::take_effect_damage_trace());
        let local_launches = new_launches
            .iter()
            .copied()
            .filter(|launch| launch.2 == player)
            .collect::<Vec<_>>();
        for receipt in session.cf10_production_schedule_receipts() {
            let ScheduleReceipt::EpilogueCompleted {
                slot,
                original,
                current: CurrentOccupant::Known { selector, .. },
                ..
            } = receipt
            else {
                continue;
            };
            let (Some(before), Some(after)) = (
                original.observed_player_resources(),
                selector.observed_player_resources(),
            ) else {
                continue;
            };
            if slot == fire && !local_launches.is_empty() {
                assert!(cost > 0 && queued_payment.is_none());
                let expected_regen = if before.2 >= 0 {
                    -cost
                } else {
                    before.2.wrapping_sub(cost)
                };
                assert_eq!(
                    (before.0, after.0, after.1, after.2),
                    (player_handle, player_handle, before.1, expected_regen),
                    "the real Fireball holder queues its cost at the successful launch"
                );
                queued_payment = Some((local_launches.clone(), expected_regen));
            } else if slot == player
                && let Some((_, regen)) = queued_payment.as_ref()
                && before.0 == player_handle
                && before.2 == *regen
            {
                assert_eq!(
                    (after.0, after.1),
                    (
                        player_handle,
                        before.1.wrapping_add(before.2).clamp(0, before.3)
                    ),
                    "the real player visit debits the queued launch cost"
                );
                paid_launches.extend(queued_payment.take().unwrap().0);
            }
        }
        launches.extend(new_launches);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "turn {turn}: {:?}",
            session.dispatch_events()
        );
        if session.source_arena().handle(handle.source_slot) == Some(handle) {
            if let Some(row) = session
                .ordinary()
                .villagers()
                .iter()
                .find(|row| row.entity_index == handle.source_slot)
            {
                if death.is_none() && row.life < 0 {
                    let current_page =
                        page(&session).expect("lethal Villager is retained until reclaim");
                    assert_eq!(current_page.health, Some((row.life, row.max_life)));
                    assert_eq!(
                        (
                            current_page.pose.x,
                            current_page.pose.y,
                            current_page.pose.z
                        ),
                        (row.position.x, row.position.y, row.position.z)
                    );
                    death = Some((
                        row.life,
                        row.current_attacker,
                        row.kill_credit_entity,
                        row.reset_counter,
                        row.control_flags,
                    ));
                    death_before = current
                        .clone()
                        .map(|before| (before, callback_start, callbacks.len()));
                    death_carried_from = carried_from;
                }
                if !row.active
                    && session.entities()[usize::from(handle.source_slot)].drawing_disabled()
                {
                    assert!(
                        !session
                            .campaign_entity_presentations(0)
                            .unwrap()
                            .iter()
                            .any(|presentation| {
                                presentation.entity_index == handle.source_slot
                            }),
                        "the hidden original Villager must leave presentation immediately"
                    );
                    hidden = true;
                    assert_eq!(
                        page(&session).unwrap().lifecycle,
                        crate::game_session::ActorLifecycle::Hidden
                    );
                }
            }
            burst |= session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::Villager { source_slot, effects, .. } if *source_slot == handle.source_slot
                    && effects.iter().any(|effect| matches!(effect, VillagerStepEffect::DeathBurst { source_entity_index, .. } if *source_entity_index == handle.source_slot))));
            if let Some(row) =
                session.ordinary().villagers().iter().find(|row| {
                    row.entity_index == handle.source_slot && row.active && row.life >= 0
                })
            {
                let mailbox = (row.pending_damage, row.pending_attacker.cast_unsigned());
                if let Some(index) = (callback_start..callbacks.len()).rev().find(|&index| {
                    callbacks[index].mailbox_before != callbacks[index].mailbox_after
                }) {
                    carried_from =
                        (callbacks[index].mailbox_after == Some(mailbox)).then_some(index);
                } else if carried_from
                    .is_some_and(|index| callbacks[index].mailbox_after != Some(mailbox))
                {
                    carried_from = None;
                }
            }
        } else if hidden {
            assert!(
                page(&session).is_none(),
                "the reclaimed birth cannot leave a lingering public row"
            );
            reclaimed = true;
            break;
        }
        if turn % 32 == 0 {
            trace.push((
                turn,
                current.map(|r| (r.life, r.action, r.position)),
                launches.len(),
                births.len(),
                callbacks.len(),
            ));
        }
    }
    let credited = death.expect(&format!(
        "actual Villager death missing: victim={victim:?} trace={trace:?}"
    ));
    assert!(
        credited.0 < 0 && credited.1 == player.cast_signed() && credited.2 == player.cast_signed(),
        "wrong fatal credit: {credited:?}"
    );
    let (before_death, callback_start, callback_end) =
        death_before.expect("pre-death original generation");
    let latest_before = callbacks[..callback_start]
        .iter()
        .rposition(|receipt| receipt.mailbox_before != receipt.mailbox_after);
    let latest_during = callbacks[..callback_end]
        .iter()
        .rposition(|receipt| receipt.mailbox_before != receipt.mailbox_after);
    let paid_hit = callbacks.iter().enumerate().any(|(index, callback)| {
        let impact = callback
            .source_impact
            .map(|(generation, row)| {
                (
                    row.source_entity_index,
                    generation,
                    row.parent_entity_index,
                    row.parent_entity_id,
                    row.subspell_index,
                    row.position,
                )
            })
            .or_else(|| {
                callback
                    .source_raw_impact
                    .as_ref()
                    .and_then(|(generation, row)| {
                        births
                            .iter()
                            .find(|&&(slot, born, _, _, owner)| {
                                slot == row.index && born == *generation && owner == row.source_id
                            })
                            .map(|&(_, _, parent, _, _)| {
                                (
                                    row.index,
                                    *generation,
                                    parent,
                                    row.source_id,
                                    row.subspell_index,
                                    row.position,
                                )
                            })
                    })
            });
        let Some((slot, generation, parent, owner, payload, position)) = impact else {
            return false;
        };
        let lineage = births.iter().any(|&(s, g, p, pg, o)| {
            (s, g, p, o) == (slot, generation, parent, player)
                && paid_launches.contains(&(p, pg, o))
        });
        let mailbox = callback
            .mailbox_before
            .zip(callback.mailbox_after)
            .is_some_and(|(before, after)| {
                let expected = if before.1 == 0 {
                    crate::spells::fireball::FIREBALL_PAYLOAD
                } else {
                    before
                        .0
                        .wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD)
                };
                let fatal = if index < callback_start {
                    Some(index) == latest_before
                        && Some(index) == death_carried_from
                        && before_death.pending_attacker == player.cast_signed()
                        && before_death.pending_damage > before_death.life
                        && after == (before_death.pending_damage, player)
                } else {
                    index < callback_end
                        && Some(index) == latest_during
                        && before_death.pending_attacker == 0
                        && after.0 > before_death.life
                };
                after == (expected, player)
                    && before_death.life >= 0
                    && credited.0 == before_death.life.wrapping_sub(after.0)
                    && fatal
            });
        callback.target_slot == handle.source_slot
            && callback.target_generation == handle.generation
            && callback.source_slot == Some(slot)
            && owner == player
            && lineage
            && payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
            && callback.pulse.owner == player
            && callback.pulse.selector == (u8::MAX, u8::MAX)
            && callback.pulse.payload == payload
            && callback.pulse.position == position
            && mailbox
            && callback.target.is_some_and(|target| {
                crate::combat::collision::source_entities_overlap(
                    position,
                    callback.pulse.half_width,
                    callback.pulse.vertical_offset,
                    callback.pulse.half_height,
                    target.position,
                    target.shape.half_width,
                    target.shape.vertical_offset,
                    target.shape.half_height,
                )
            })
    });
    // KillTownie_23680 hides immediately for a nonzero reset counter;
    // otherwise KillEntity_1C930 emits the burst unless it is suppressed.
    let expects_burst = credited.3 == 0 && credited.4 & 0x0010_0000 == 0;
    assert!(
        paid_hit && hidden && burst == expects_burst && reclaimed,
        "paid_hit={paid_hit} hidden={hidden} burst={burst} expected_burst={expects_burst} reclaimed={reclaimed} credited={credited:?} before_death={before_death:?} callback_range={callback_start}..{callback_end} latest_before={latest_before:?} latest_during={latest_during:?} paid_launches={paid_launches:?} trace={trace:?}"
    );
    // PreKillEntity_1C890 excludes model13 from player creature kills;
    // Rust's source_creature_population likewise excludes models12..15.
    // Check the living root and next-boundary target list directly.
    assert!(
        !session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Villager)
            .any(|root| root.handle == handle && root.living)
    );
    assert!(!session.source_arena().rebuilt_class5_model_slots()[13].contains(&handle.source_slot));
    assert!(
        !session
            .ordinary()
            .villagers()
            .iter()
            .any(|row| row.entity_index == handle.source_slot)
    );
    assert_ne!(session.entities()[usize::from(handle.source_slot)].class, 5);
}

#[test]
fn level_seven_public_house_builder_and_area_skeleton_convert_naturally() {
    use crate::PlayerCommand;
    use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt};
    use crate::campaign::source_arena::CreatureRootOrigin;
    use crate::house::HouseStepEvent;
    use crate::level_definition::CreatureKind;
    use crate::native_world::{Mc2DispatchEvent, area_damage, simulation::Model9ConversionOutcome};
    use std::collections::BTreeSet;

    let mut session = ordinary_level_seven();
    let player = session.state.entity_index;
    let player_handle = session.source_arena().handle(player).unwrap();
    let house = *session
        .ordinary()
        .houses()
        .iter()
        .find(|row| row.entity_index == 85)
        .expect("the real resident-producing Level7 House85");
    assert!(
        house.active
            && house.occupants == 2
            && house.parameter.produces_villagers()
            && house.parameter.destruction_successor == 0
    );
    let house_handle = session.source_arena().handle(house.entity_index).unwrap();
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    // Declared player mana and aim only; the House, its Builder, switch,
    // Skeletons, RNG and source schedule stay under ordinary callbacks.
    {
        let live = &mut session.session.state.live;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, 2_000_000);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        live.shared_spells.set_local_player_mana_for_test(2_000_000);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_mana(2_000_000);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        let parent = parent.clone();
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = 2_000_000;
        }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    // The reset House is in action51 with a construction countdown, not
    // 29 combat health. Wait for its actual source transition to action52.
    let construction_budget = usize::try_from(house.life.max(0))
        .unwrap()
        .saturating_mul(2)
        + 64;
    for _ in 0..construction_budget {
        if session.ordinary().houses().iter().any(|row| {
            row.entity_index == house.entity_index
                && row.active
                && row.action == crate::house::HOUSE_LIVE_ACTION
        }) {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
    }
    assert_eq!(
        session.source_arena().handle(house.entity_index),
        Some(house_handle)
    );
    let house = *session
        .ordinary()
        .houses()
        .iter()
        .find(|row| {
            row.entity_index == house.entity_index
                && row.active
                && row.action == crate::house::HOUSE_LIVE_ACTION
        })
        .expect("House85 must naturally finish its source construction countdown");
    assert_eq!(
        house.life,
        i32::from(house.parameter.life_mana_scalar) * 1_000
    );
    let fire = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 0)
        .unwrap() as i8;
    let holder = session.shared_spells().pickup(fire).unwrap();
    let required_hits =
        usize::try_from(house.life / crate::spells::fireball::FIREBALL_PAYLOAD + 1).unwrap();
    let cast_budget = required_hits + required_hits / 4 + 4;
    let turn_budget = cast_budget * (usize::from(holder.activation_value).max(1) + 2) + 64;
    assert!(
        holder.max_mana > 0
            && session.shared_spells().player_entity().mana
                >= holder
                    .max_mana
                    .checked_mul(i32::try_from(cast_budget).unwrap())
                    .unwrap()
    );
    let mut queued_payment: Option<(Vec<(u16, u32, u16)>, i32)> = None;
    let mut paid = BTreeSet::new();
    let mut impacts = BTreeSet::new();
    let mut callbacks = Vec::new();
    let mut damaged = false;
    let mut demolished = false;
    let mut builder = None;
    let mut house_trace = Vec::new();
    for turn in 0..turn_budget {
        let ready = session.shared_spells().pickup(fire).is_some_and(|holder| {
            holder.active_value == 0
                && session.shared_spells().player_entity().mana >= holder.max_mana
        });
        let mut command = PlayerCommand::default();
        let live_house = session
            .ordinary()
            .houses()
            .iter()
            .find(|row| row.entity_index == house.entity_index);
        if ready
            && builder.is_none()
            && let Some(target_house) = live_house
                .copied()
                .filter(|row| row.active && row.life >= 0)
        {
            let yaw = 1024_i16;
            let mut launch = target_house.position;
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 2304);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw
                .wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity)
                & 0x07ff;
            let hand = if parent.control_flags & 0x0100 != 0 {
                Some(parent_yaw.wrapping_sub(512))
            } else if parent.control_flags & 0x0200 != 0 {
                Some(parent_yaw.wrapping_add(512))
            } else {
                None
            };
            if let Some(hand) = hand {
                crate::move_entity(&mut position, hand.wrapping_add(1024), 0, 256);
            }
            let centre = target_house
                .position
                .z
                .wrapping_add(target_house.collision_vertical_offset);
            position.z = centre
                .wrapping_sub(parent.array_fov())
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(position)
                        .wrapping_add(256),
                )
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(launch)
                        .wrapping_add(256),
                );
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                launch,
                Position {
                    z: centre,
                    ..target_house.position
                },
            );
            session
                .set_entity_position(player, position)
                .unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand {
                opcode: 6,
                argument_1: fire_ui,
                flags: 0x40,
                ..PlayerCommand::default()
            };
        }
        let cost = session.shared_spells().pickup(fire).unwrap().max_mana;
        area_damage::start_effect_damage_trace(house.entity_index);
        area_damage::start_fireball_launch_trace();
        session.step_outer_turn(command, 0);
        let launches = area_damage::take_fireball_launch_trace()
            .into_iter()
            .filter(|launch| launch.2 == player)
            .collect::<Vec<_>>();
        impacts.extend(area_damage::take_fireball_impact_birth_trace());
        callbacks.extend(area_damage::take_effect_damage_trace());
        for receipt in session.cf10_production_schedule_receipts() {
            let ScheduleReceipt::EpilogueCompleted {
                slot,
                original,
                current: CurrentOccupant::Known { selector, .. },
                ..
            } = receipt
            else {
                continue;
            };
            let (Some(before), Some(after)) = (
                original.observed_player_resources(),
                selector.observed_player_resources(),
            ) else {
                continue;
            };
            if slot == fire && !launches.is_empty() {
                assert!(cost > 0 && queued_payment.is_none());
                let regen = if before.2 >= 0 {
                    -cost
                } else {
                    before.2.wrapping_sub(cost)
                };
                assert_eq!(
                    (before.0, after.0, after.1, after.2),
                    (player_handle, player_handle, before.1, regen)
                );
                queued_payment = Some((launches.clone(), regen));
            } else if slot == player
                && let Some((_, regen)) = queued_payment.as_ref()
                && before.0 == player_handle
                && before.2 == *regen
            {
                assert_eq!(
                    (after.0, after.1),
                    (
                        player_handle,
                        before.1.wrapping_add(before.2).clamp(0, before.3)
                    )
                );
                paid.extend(queued_payment.take().unwrap().0);
            }
        }
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        if session.source_arena().handle(house.entity_index) == Some(house_handle) {
            for event in session.dispatch_events() {
                if let Mc2DispatchEvent::House { events, .. } = event {
                    damaged |= events.iter().any(|event| matches!(event, HouseStepEvent::Damaged { entity_index, attacker_entity_index, life, .. }
                        if *entity_index == house.entity_index && *attacker_entity_index == player && *life < house.life));
                    demolished |= events.iter().any(|event| matches!(event, HouseStepEvent::RemoveFootprint { entity_index, attacker_entity_index, .. }
                        if *entity_index == house.entity_index && *attacker_entity_index == player));
                }
            }
        }
        if builder.is_none() {
            builder = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|row| {
                    row.active
                        && row.model == BUILDER_MODEL
                        && row.parent_house_entity_index == house.entity_index
                })
                .and_then(|row| session.source_arena().handle(row.source_entity_index));
        }
        let accepted = callbacks
            .iter()
            .filter(|row| {
                row.target_slot == house.entity_index
                    && row.target_generation == house_handle.generation
                    && row.mailbox_before != row.mailbox_after
                    && row.mailbox_after.is_some_and(|(_, owner)| owner == player)
            })
            .count();
        if turn % 32 == 0 {
            let state = session
                .ordinary()
                .houses()
                .iter()
                .find(|row| row.entity_index == house.entity_index)
                .map(|row| {
                    (
                        row.action,
                        row.life,
                        row.pending_damage,
                        row.pending_attacker,
                        row.position,
                    )
                });
            house_trace.push((
                turn,
                state,
                damaged,
                demolished,
                builder,
                paid.len(),
                impacts.len(),
                accepted,
                session.canonical_player_life_for_test(),
            ));
        }
        if turn == 128 {
            let samples = callbacks
                .iter()
                .rev()
                .take(8)
                .map(|row| {
                    (
                        row.source_slot,
                        row.target_generation,
                        row.pulse,
                        row.target,
                        row.mailbox_before,
                        row.mailbox_after,
                    )
                })
                .collect::<Vec<_>>();
            assert!(
                accepted > 0 && !paid.is_empty(),
                "real paid Fireballs must reach the live House: trace={house_trace:?} paid={paid:?} impacts={impacts:?} recent_callbacks={samples:#?}"
            );
        }
        if builder.is_some() && demolished && !paid.is_empty() {
            break;
        }
        if session.canonical_player_life_for_test() < 0 {
            break;
        }
    }
    let recent_callbacks = callbacks
        .iter()
        .rev()
        .take(8)
        .map(|row| {
            (
                row.source_slot,
                row.target_generation,
                row.pulse,
                row.target,
                row.mailbox_before,
                row.mailbox_after,
            )
        })
        .collect::<Vec<_>>();
    let builder = builder.expect(&format!(
        "public House85 must produce its actual Builder: trace={house_trace:?} paid={paid:?} impacts={impacts:?} recent_callbacks={recent_callbacks:#?}"
    ));
    let paid_house_hit = callbacks.iter().any(|callback| {
        let impact = callback
            .source_impact
            .map(|(generation, row)| {
                (
                    row.source_entity_index,
                    generation,
                    row.parent_entity_index,
                    row.parent_entity_id,
                    row.subspell_index,
                    row.position,
                )
            })
            .or_else(|| {
                callback
                    .source_raw_impact
                    .as_ref()
                    .and_then(|(generation, row)| {
                        impacts
                            .iter()
                            .find(|&&(slot, born, _, _, owner)| {
                                slot == row.index && born == *generation && owner == row.source_id
                            })
                            .map(|&(_, _, parent, _, _)| {
                                (
                                    row.index,
                                    *generation,
                                    parent,
                                    row.source_id,
                                    row.subspell_index,
                                    row.position,
                                )
                            })
                    })
            });
        let Some((slot, generation, parent, owner, payload, position)) = impact else {
            return false;
        };
        let lineage = impacts.iter().any(|&(s, g, p, pg, o)| {
            (s, g, p, o) == (slot, generation, parent, player) && paid.contains(&(p, pg, o))
        });
        let mailbox = callback
            .mailbox_before
            .zip(callback.mailbox_after)
            .is_some_and(|(before, after)| {
                let expected = if before.1 == 0 {
                    crate::spells::fireball::FIREBALL_PAYLOAD
                } else {
                    before
                        .0
                        .wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD)
                };
                after == (expected, player)
            });
        callback.target_slot == house_handle.source_slot
            && callback.target_generation == house_handle.generation
            && callback.source_slot == Some(slot)
            && owner == player
            && lineage
            && payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
            && callback.pulse.owner == player
            && callback.pulse.selector == (u8::MAX, u8::MAX)
            && callback.pulse.payload == payload
            && callback.pulse.position == position
            && mailbox
            && callback.target.is_some_and(|target| {
                crate::combat::collision::source_entities_overlap(
                    position,
                    callback.pulse.half_width,
                    callback.pulse.vertical_offset,
                    callback.pulse.half_height,
                    target.position,
                    target.shape.half_width,
                    target.shape.vertical_offset,
                    target.shape.half_height,
                )
            })
    });
    assert!(
        damaged && demolished && paid_house_hit,
        "House85 paid demolition: {house_trace:?}"
    );
    assert_eq!(
        session.source_arena().handle(builder.source_slot),
        Some(builder)
    );
    // Reset switches are imported raw rows; the typed producer collection
    // holds dynamically published authored switches.
    let switch = session.entities()[279].clone();
    assert_eq!(
        (
            switch.active,
            switch.class,
            switch.model,
            switch.action,
            switch.source_id
        ),
        (true, 11, 0, 0, 19)
    );
    let switch_handle = session.source_arena().handle(switch.index).unwrap();
    assert!(
        session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Builder)
            .any(|root| root.handle == builder
                && root.living
                && root.origin
                    == (CreatureRootOrigin::HouseSpawn {
                        house_slot: house.entity_index
                    }))
    );
    // Position the declared player at the actual reset switch; the group,
    // all its actor positions and every later scan remain source-owned.
    session
        .set_entity_position(player, switch.position)
        .unwrap();
    let _ = session.take_model9_conversion_receipts();
    let mut published = false;
    let mut producers = BTreeSet::new();
    let mut converted = None;
    let mut diagnostics = Vec::new();
    for turn in 0..1200 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "Level7 ordinary conversion turn {turn}: {:?}",
            session.dispatch_events()
        );
        let triggered = session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 19, authored_indices, .. }
                if *source_slot == switch.index && authored_indices.contains(&454)));
        if triggered && !published {
            published = true;
            let census = session.creature_runtime_census();
            producers.extend(
                census
                    .roots_of_kind(CreatureKind::Skeleton)
                    .filter(|row| {
                        row.living
                            && matches!(row.origin,
                    CreatureRootOrigin::AuthoredRecord { authored_record: 430..=445 | 453..=461 })
                    })
                    .map(|row| (row.handle.source_slot, row.handle.generation)),
            );
            let skeleton = census
                .roots_of_kind(CreatureKind::Skeleton)
                .find(|row| {
                    row.living
                        && row.origin
                            == (CreatureRootOrigin::AuthoredRecord {
                                authored_record: 440,
                            })
                })
                .expect("the ordinary group19 publication constructs its actual Skeleton440");
            let mut position =
                session.entities()[usize::from(skeleton.handle.source_slot)].position;
            position.x = position.x.wrapping_add(3_000);
            position.z = session
                .canonical_terrain()
                .ground_height(position)
                .wrapping_add(3_000);
            session
                .set_entity_position(player, position)
                .unwrap();
        }
        for receipt in session.take_model9_conversion_receipts() {
            if let Model9ConversionOutcome::Published { child } = receipt.outcome
                && producers.contains(&(receipt.producer.source_slot, receipt.producer.generation))
            {
                // A real converted Archer may itself produce a Skeleton;
                // retain only children of the already proven generation.
                producers.insert((child.source_slot, child.generation));
                if receipt.prey == builder {
                    converted =
                        Some((receipt.producer, receipt.prey, child, CreatureKind::Builder));
                    break;
                }
            }
        }
        if turn % 100 == 0 {
            let nearest = session
                .ordinary()
                .villagers()
                .iter()
                .find(|row| row.entity_index == 336)
                .map(|row| (row.position, row.action, row.life, row.active));
            let skeletons = session
                .creature_runtime_census()
                .roots_of_kind(CreatureKind::Skeleton)
                .filter(|row| {
                    row.living
                        && matches!(
                            row.origin,
                            CreatureRootOrigin::AuthoredRecord {
                                authored_record: 440 | 456
                            }
                        )
                })
                .map(|identity| {
                    let row = &session.entities()[usize::from(identity.handle.source_slot)];
                    (
                        identity.origin,
                        identity.handle,
                        row.position,
                        row.action,
                        row.life,
                    )
                })
                .collect::<Vec<_>>();
            diagnostics.push((
                turn,
                published,
                nearest,
                skeletons,
                session.canonical_player_life_for_test(),
            ));
        }
        if converted.is_some() || session.canonical_player_life_for_test() < 0 {
            break;
        }
    }
    assert!(
        published,
        "reset switch {switch_handle:?} must actually publish group19: {diagnostics:?}"
    );
    let (producer, prey, child, kind) = converted.expect(&format!(
        "an actual group19 Skeleton lineage must convert the House85 Builder: {diagnostics:?}"
    ));
    eprintln!(
        "actual settlement conversion: kind={kind:?} prey={prey:?} producer={producer:?} child={child:?}"
    );
    assert_eq!(
        session.source_arena().handle(producer.source_slot),
        Some(producer)
    );
    assert_eq!(
        (
            session.entities()[usize::from(producer.source_slot)].class,
            session.entities()[usize::from(producer.source_slot)].model
        ),
        (5, 9)
    );
    assert_eq!(session.source_arena().handle(prey.source_slot), Some(prey));
    // HouseSpawn residents use the authoritative resident carrier; the
    // imported raw entity row is only its shadow after conversion.
    let resident = session
        .world_objects()
        .house_residents()
        .iter()
        .find(|row| row.active && row.source_entity_index == prey.source_slot)
        .expect("the original HouseSpawn resident is retained until reclaim");
    assert!(!resident.drawing_enabled);
    assert_ne!(
        resident.control_flags & crate::campaign::source_record::SOURCE_DISABLED_FLAG,
        0
    );
    let old = session
        .creature_identity_for_source_slot(prey.source_slot)
        .expect("retained converted resident");
    assert_eq!((old.handle, old.kind, old.living), (prey, kind, false));
    assert!(
        !session
            .creature_runtime_census()
            .roots_of_kind(kind)
            .any(|root| root.handle == prey && root.living)
    );
    assert!(
        !session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == prey.source_slot)
    );
    let newborn = session
        .creature_identity_for_source_slot(child.source_slot)
        .expect("actual converted Skeleton child");
    assert_eq!(
        (newborn.handle, newborn.kind, newborn.living),
        (child, CreatureKind::Skeleton, true)
    );
    assert!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == child.source_slot)
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .dispatch_events()
            .iter()
            .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
    );
    assert_ne!(
        session.source_arena().handle(prey.source_slot),
        Some(prey),
        "following source pass reclaims the hidden original generation"
    );
    assert!(
        !session.source_arena().rebuilt_class5_model_slots()[match kind {
            CreatureKind::Builder => 12,
            CreatureKind::Villager => 13,
            _ => unreachable!(),
        }]
        .contains(&prey.source_slot)
    );
    assert_eq!(
        session.source_arena().handle(child.source_slot),
        Some(child)
    );
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(receipt,
        ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == child.source_slot)),
        "the real new Skeleton must receive its following scheduled callback"
    );
}

#[test]
fn level_seven_paid_skeleton_reaction_and_reset_villager_conversion() {
    use crate::PlayerCommand;
    use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt};
    use crate::campaign::source_arena::CreatureRootOrigin;
    use crate::level_definition::CreatureKind;
    use crate::native_world::{Mc2DispatchEvent, area_damage, simulation::Model9ConversionOutcome};
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    let mut session = ordinary_level_seven();
    let player = session.state.entity_index;
    let player_handle = session.source_arena().handle(player).unwrap();
    let victim = session
        .source_arena()
        .handle(336)
        .expect("reset Villager336");
    assert!(
        session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Villager)
            .any(|row| row.handle == victim && row.living)
    );
    let switch = session.entities()[279].clone();
    assert_eq!(
        (switch.class, switch.model, switch.action, switch.source_id),
        (11, 0, 0, 19)
    );
    session.apply_carried_spell_families(&[0], Some(0)).unwrap();
    {
        // Player-only resources; actor state and source schedule remain ordinary.
        let live = &mut session.session.state.live;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, 200_000);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        live.player_life = 200_000;
        live.shared_spells.set_player_entity_life(200_000);
        live.shared_spells.set_local_player_mana_for_test(200_000);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_life(200_000);
        parent.set_mana(200_000);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        let parent = parent.clone();
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = 200_000;
        }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    session
        .set_entity_position(player, switch.position)
        .unwrap();
    let mut skeleton = None;
    let mut group19 = BTreeMap::new();
    let mut initial_conversions = Vec::new();
    let _ = session.take_model9_conversion_receipts();
    for _ in 0..32 {
        session.step_outer_turn(PlayerCommand::default(), 0);
        initial_conversions.extend(session.take_model9_conversion_receipts());
        if session.dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 279, group: 19, authored_indices, .. }
                if authored_indices.contains(&454)))
        {
            let census = session.creature_runtime_census();
            for row in census.roots_of_kind(CreatureKind::Skeleton).filter(|row| {
                row.living && matches!(row.origin, CreatureRootOrigin::AuthoredRecord {
                    authored_record: 430..=445 | 453..=461
                })
            }) {
                group19.insert((row.handle.source_slot, row.handle.generation), row.origin);
            }
            skeleton = census.roots_of_kind(CreatureKind::Skeleton)
                .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 454 }))
                .map(|row| row.handle);
            break;
        }
    }
    let skeleton = skeleton.expect("actual switch279 must publish authored Skeleton454");
    let selected_identity = (
        skeleton,
        session.entities()[usize::from(skeleton.source_slot)].source_id,
    );
    let fire = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 0)
        .unwrap() as i8;
    let mut launched = false;
    let mut paid = BTreeSet::new();
    let mut queued: Option<(Vec<(u16, u32, u16)>, i32)> = None;
    let mut births = BTreeSet::new();
    let mut callbacks = Vec::new();
    let mut reaction = false;
    let mut reaction_position = None;
    let mut reacted_motion = false;
    let mut advanced = false;
    let mut retreated = false;
    let mut conversion = None;
    let mut trace = Vec::new();
    let mut aimed = None;
    let mut launch_observation = None;
    let mut flight = Vec::new();
    let mut impact_nearby = None;
    let mut terminals = Vec::new();
    let mut conversion_evidence = Vec::new();
    let mut entry_evidence = Vec::new();
    let mut victim_recent = VecDeque::new();
    let mut pending_conversions = initial_conversions.clone();
    for turn in 0..600 {
        pending_conversions.extend(session.take_model9_conversion_receipts());
        for receipt in pending_conversions.drain(..) {
            let producer_origin = session
                .creature_identity_for_source_slot(receipt.producer.source_slot)
                .filter(|row| row.handle == receipt.producer)
                .map(|row| row.origin);
            let prey_origin = session
                .creature_identity_for_source_slot(receipt.prey.source_slot)
                .filter(|row| row.handle == receipt.prey)
                .map(|row| row.origin);
            let child_identity = match receipt.outcome {
                Model9ConversionOutcome::Published { child } => session
                    .creature_identity_for_source_slot(child.source_slot)
                    .filter(|row| row.handle == child)
                    .map(|row| (row.handle, row.origin)),
                _ => None,
            };
            let pinned_origin = group19
                .get(&(receipt.producer.source_slot, receipt.producer.generation))
                .copied();
            conversion_evidence.push((
                turn,
                receipt,
                producer_origin,
                prey_origin,
                child_identity,
                pinned_origin,
            ));
            if receipt.prey == victim
                && pinned_origin.is_some()
                && producer_origin == pinned_origin
                && session.source_arena().handle(receipt.producer.source_slot)
                    == Some(receipt.producer)
                && let Model9ConversionOutcome::Published { child } = receipt.outcome
                && session.source_arena().handle(child.source_slot) == Some(child)
            {
                conversion = Some((receipt.producer, child));
            }
        }
        if conversion.is_some() {
            break;
        }
        assert_eq!(
            session.source_arena().handle(skeleton.source_slot),
            Some(skeleton)
        );
        assert_eq!(
            session.source_arena().handle(victim.source_slot),
            Some(victim),
            "original Villager generation changed: group19={group19:?} initial_conversions={initial_conversions:?} conversions={conversion_evidence:?} entry={entry_evidence:?} trace={trace:?}"
        );
        let source = session.entities()[usize::from(skeleton.source_slot)].clone();
        let villager = session
            .ordinary()
            .villagers()
            .iter()
            .find(|row| row.entity_index == victim.source_slot)
            .cloned();
        let Some(villager) = villager.as_ref().filter(|row| row.active) else {
            let raw = &session.entities()[usize::from(victim.source_slot)];
            let present = session
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == victim.source_slot);
            panic!(
                "original Villager inactive before pinned-group conversion: victim={victim:?} typed={villager:?} raw=(active:{},class:{},model:{},action:{},life:{},flags:{:#x},position:{:?}) identity={:?} present={present} recent={victim_recent:?} group19={group19:?} initial_conversions={initial_conversions:?} conversions={conversion_evidence:?} entry={entry_evidence:?} reaction={reaction} advanced={advanced} retreated={retreated} paid={paid:?} flight={flight:?} trace={trace:?}",
                raw.active,
                raw.class,
                raw.model,
                raw.action,
                raw.life,
                raw.control_flags,
                raw.position,
                session.creature_identity_for_source_slot(victim.source_slot)
            );
        };
        let raw = &session.entities()[usize::from(victim.source_slot)];
        victim_recent.push_back((
            turn,
            villager.active,
            villager.action,
            villager.life,
            villager.control_flags,
            villager.target_entity_index,
            villager.position,
            raw.active,
            raw.control_flags,
        ));
        if victim_recent.len() > 8 {
            victim_recent.pop_front();
        }
        let occupancy_before = session
            .ordinary()
            .houses()
            .iter()
            .map(|house| (house.entity_index, house.occupants))
            .collect::<BTreeMap<_, _>>();
        let mut command = PlayerCommand::default();
        if !launched
            && source.action == 73
            && session
                .shared_spells()
                .pickup(fire)
                .is_some_and(|holder| holder.active_value == 0)
        {
            // flags 0x40 selects the left hand during this very command.
            // Account for that post-command 256-unit displacement, even
            // when the parent had no selected hand before the command.
            let yaw = 0_i16;
            let mut launch = source.position;
            // The source checks the moved endpoint, not the swept segment.
            // The observed ordinary Fireball speed is 384 per visit.
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 384);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw
                .wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity)
                & 0x07ff;
            crate::move_entity(&mut position, parent_yaw.wrapping_add(512), 0, 256);
            let centre = source.position.z.wrapping_add(source.array_yaw());
            position.z = centre
                .wrapping_sub(parent.array_fov())
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(position)
                        .wrapping_add(256),
                )
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(launch)
                        .wrapping_add(256),
                );
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                launch,
                Position {
                    z: centre,
                    ..source.position
                },
            );
            aimed = Some((
                turn,
                position,
                launch,
                yaw,
                pitch,
                source.position,
                source.action,
                source.life,
            ));
            session
                .set_entity_position(player, position)
                .unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand {
                opcode: 6,
                argument_1: fire_ui,
                flags: 0x40,
                ..PlayerCommand::default()
            };
        }
        // A bounded player encounter: after the real hit, approach the
        // Villager in two player-only placements, then leave attack range.
        if reaction && !advanced {
            let mut point = villager.position;
            point.x = point.x.wrapping_sub(500);
            point.z = session
                .canonical_terrain()
                .ground_height(point)
                .wrapping_add(256);
            if crate::distance_3d_wrapped(source.position, point) < 1_900 {
                session.set_entity_position(player, point).unwrap();
                advanced = true;
            }
        }
        if reaction
            && advanced
            && !retreated
            && crate::distance_3d_wrapped(source.position, villager.position) < 900
        {
            let mut point = villager.position;
            point.x = point.x.wrapping_add(4_000);
            point.z = session
                .canonical_terrain()
                .ground_height(point)
                .wrapping_add(1_000);
            session.set_entity_position(player, point).unwrap();
            retreated = true;
        }
        let cost = session.shared_spells().pickup(fire).unwrap().max_mana;
        area_damage::start_effect_damage_trace(skeleton.source_slot);
        area_damage::start_fireball_launch_trace();
        crate::native_world::effects::start_fireball_terminal_trace();
        session.step_outer_turn(command, 0);
        terminals.extend(crate::native_world::effects::take_fireball_terminal_trace());
        let launches = area_damage::take_fireball_launch_trace()
            .into_iter()
            .filter(|launch| launch.2 == player)
            .collect::<Vec<_>>();
        if !launches.is_empty() {
            assert_eq!(
                session.shared_spells().player_entity().control_flags & 0x0300,
                0x0100,
                "selected cast must actually install the left-hand launch displacement"
            );
            launch_observation = Some(launches.clone());
        }
        launched |= !launches.is_empty();
        births.extend(area_damage::take_fireball_impact_birth_trace());
        let fresh_callbacks = area_damage::take_effect_damage_trace();
        if impact_nearby.is_none()
            && let Some(hit) = fresh_callbacks.iter().find(|row| {
                row.pulse.owner == player
                    && row.pulse.payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
            })
        {
            let position = hit.pulse.position;
            impact_nearby = Some((
                position,
                session.canonical_terrain().ground_height(position),
            ));
        }
        callbacks.extend(fresh_callbacks);
        if flight.len() < 12
            && let Some(row) = session.world_objects().fireball_projectiles().iter().find(|row| {
                row.owner_entity_index == player && (row.active || !launches.is_empty())
            })
        {
            flight.push((
                turn,
                row.source_entity_index,
                row.position,
                row.yaw,
                row.pitch,
                row.roll,
                row.fov,
                row.actual_speed,
                row.life,
                (
                    row.target_source_entity_index,
                    session
                        .creature_identity_for_source_slot(row.target_source_entity_index)
                        .map(|target| (target.handle, target.origin)),
                ),
                row.active,
                session.canonical_terrain().ground_height(row.position),
            ));
        }
        for receipt in session.cf10_production_schedule_receipts() {
            let ScheduleReceipt::EpilogueCompleted {
                slot,
                original,
                current: CurrentOccupant::Known { selector, .. },
                ..
            } = receipt
            else {
                continue;
            };
            let (Some(before), Some(after)) = (
                original.observed_player_resources(),
                selector.observed_player_resources(),
            ) else {
                continue;
            };
            if slot == fire && !launches.is_empty() {
                assert!(cost > 0 && queued.is_none());
                let regen = if before.2 >= 0 {
                    -cost
                } else {
                    before.2.wrapping_sub(cost)
                };
                assert_eq!(
                    (before.0, after.0, after.1, after.2),
                    (player_handle, player_handle, before.1, regen)
                );
                queued = Some((launches.clone(), regen));
            } else if slot == player
                && let Some((_, regen)) = queued.as_ref()
                && before.0 == player_handle
                && before.2 == *regen
            {
                assert_eq!(
                    (after.0, after.1),
                    (
                        player_handle,
                        before.1.wrapping_add(before.2).clamp(0, before.3)
                    )
                );
                paid.extend(queued.take().unwrap().0);
            }
        }
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let occupancy_changes = session
            .ordinary()
            .houses()
            .iter()
            .filter_map(|house| {
                let before = occupancy_before.get(&house.entity_index).copied()?;
                (before != house.occupants).then_some((house.entity_index, before, house.occupants))
            })
            .collect::<Vec<_>>();
        let resident_events = session
            .dispatch_events()
            .iter()
            .filter_map(|event| match event {
                Mc2DispatchEvent::Villager {
                    source_slot,
                    effects,
                    ..
                } if *source_slot == victim.source_slot && !effects.is_empty() => {
                    Some(format!("{event:?}"))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if (!occupancy_changes.is_empty() || !resident_events.is_empty())
            && entry_evidence.len() < 64
        {
            entry_evidence.push((turn, occupancy_changes, resident_events));
        }
        if session.source_arena().handle(skeleton.source_slot) == Some(skeleton) {
            let current = &session.entities()[usize::from(skeleton.source_slot)];
            if current.action == 74
                && current.source_word_96() == player
                && (0..1000).contains(&current.life)
            {
                reacted_motion |=
                    reaction_position.is_some_and(|position| position != current.position);
                reaction_position.get_or_insert(current.position);
                reaction = true;
            }
        }
        if turn % 25 == 0 {
            trace.push((
                turn,
                source.position,
                source.action,
                source.life,
                villager.position,
                reaction,
                advanced,
                retreated,
                paid.len(),
                callbacks.len(),
            ));
        }
        if turn == 150 && !reaction {
            let samples = callbacks
                .iter()
                .filter(|row| {
                    row.pulse.owner == player
                        && row.pulse.payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                })
                .take(8)
                .map(|row| {
                    let overlap = row.target.is_some_and(|target| {
                        crate::combat::collision::source_entities_overlap(
                            row.pulse.position,
                            row.pulse.half_width,
                            row.pulse.vertical_offset,
                            row.pulse.half_height,
                            target.position,
                            target.shape.half_width,
                            target.shape.vertical_offset,
                            target.shape.half_height,
                        )
                    });
                    let raw = row.source_raw_impact.as_ref().map(|(generation, raw)| {
                        (
                            *generation,
                            raw.index,
                            raw.source_id,
                            raw.class,
                            raw.model,
                            raw.action,
                            raw.position,
                        )
                    });
                    let typed = row.source_impact.map(|(generation, impact)| {
                        (
                            generation,
                            impact.source_entity_index,
                            impact.parent_entity_index,
                            impact.parent_entity_id,
                            impact.position,
                        )
                    });
                    (
                        row.source_slot,
                        raw,
                        typed,
                        row.target_generation,
                        row.pulse,
                        row.target,
                        row.target_in_scanned_cells,
                        row.mailbox_before,
                        row.mailbox_after,
                        overlap,
                    )
                })
                .collect::<Vec<_>>();
            let paid_terminals = terminals
                .iter()
                .filter(|row| {
                    paid.contains(&(
                        row.projectile.source_slot,
                        row.projectile.generation,
                        row.owner,
                    ))
                })
                .take(8)
                .collect::<Vec<_>>();
            panic!(
                "paid public reaction did not occur: selected={selected_identity:?} trace={trace:?} aimed={aimed:?} launch={launch_observation:?} flight={flight:?} impact_nearby={impact_nearby:?} paid={paid:?} births={:?} terminal={paid_terminals:#?} samples={samples:#?}",
                births.iter().take(8).collect::<Vec<_>>()
            );
        }
    }
    let paid_hit = callbacks.iter().any(|callback| {
        let impact = callback
            .source_impact
            .map(|(generation, row)| {
                (
                    row.source_entity_index,
                    generation,
                    row.parent_entity_index,
                    row.parent_entity_id,
                )
            })
            .or_else(|| {
                callback
                    .source_raw_impact
                    .as_ref()
                    .and_then(|(generation, row)| {
                        births
                            .iter()
                            .find(|&&(slot, born, _, _, owner)| {
                                slot == row.index && born == *generation && owner == row.source_id
                            })
                            .map(|&(_, _, parent, _, owner)| {
                                (row.index, *generation, parent, owner)
                            })
                    })
            });
        let Some((slot, generation, parent, owner)) = impact else {
            return false;
        };
        callback.target_slot == skeleton.source_slot
            && callback.target_generation == skeleton.generation
            && callback.source_slot == Some(slot)
            && owner == player
            && births.iter().any(|&(s, g, p, pg, o)| {
                (s, g, p, o) == (slot, generation, parent, owner) && paid.contains(&(p, pg, o))
            })
            && callback.pulse.owner == player
            && callback.pulse.payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
            && callback.pulse.selector == (u8::MAX, u8::MAX)
            && callback.target.is_some_and(|target| {
                crate::combat::collision::source_entities_overlap(
                    callback.pulse.position,
                    callback.pulse.half_width,
                    callback.pulse.vertical_offset,
                    callback.pulse.half_height,
                    target.position,
                    target.shape.half_width,
                    target.shape.vertical_offset,
                    target.shape.half_height,
                )
            })
            && callback
                .mailbox_before
                .zip(callback.mailbox_after)
                .is_some_and(|(before, after)| {
                    let expected = if before.1 == 0 {
                        crate::spells::fireball::FIREBALL_PAYLOAD
                    } else {
                        before
                            .0
                            .wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD)
                    };
                    after == (expected, player)
                })
    });
    assert!(
        paid_hit && reaction && reacted_motion && advanced && retreated,
        "real paid hit and source reaction: {trace:?}"
    );
    let (producer, child) = conversion.expect(&format!(
        "actual pinned group19 Skeleton must convert Villager336: {trace:?}"
    ));
    eprintln!(
        "actual Villager conversion: selected={selected_identity:?} producer={producer:?} origin={:?} flight={flight:?} child={child:?}",
        group19.get(&(producer.source_slot, producer.generation))
    );
    assert_eq!(
        session.source_arena().handle(producer.source_slot),
        Some(producer)
    );
    let actual_producer = session
        .creature_identity_for_source_slot(producer.source_slot)
        .expect("original group19 Skeleton producer remains current");
    assert_eq!(actual_producer.handle, producer);
    assert_eq!(
        Some(&actual_producer.origin),
        group19.get(&(producer.source_slot, producer.generation))
    );
    assert_eq!(
        session.source_arena().handle(victim.source_slot),
        Some(victim)
    );
    assert!(session.entities()[usize::from(victim.source_slot)].drawing_disabled());
    assert!(
        !session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Villager)
            .any(|row| row.handle == victim && row.living)
    );
    assert!(
        !session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == victim.source_slot)
    );
    assert!(
        session
            .creature_runtime_census()
            .roots_of_kind(CreatureKind::Skeleton)
            .any(|row| row.handle == child && row.living)
    );
    assert!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == child.source_slot)
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_ne!(
        session.source_arena().handle(victim.source_slot),
        Some(victim)
    );
    assert!(!session.source_arena().rebuilt_class5_model_slots()[13].contains(&victim.source_slot));
    assert_eq!(
        session.source_arena().handle(child.source_slot),
        Some(child)
    );
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(receipt,
        ScheduleReceipt::CallbackCompleted { slot, .. } if *slot == child.source_slot))
    );
}

#[test]
fn configured_builder_mana_reaches_real_death_sphere_and_reclaim() {
    use crate::native_world::EconomyEvent;

    // The second control starts the actual Builder carrier in its
    // post-build Villager band with the source's generic-death guard open.
    for (post_build, configured_mana) in [
        (false, 0),
        (false, -5),
        (false, 700),
        (true, 0),
        (true, -5),
        (true, 700),
    ] {
        let mut session = ordinary_level_seven();
        let player = session.state.entity_index;
        let slot = 105;
        let handle = session
            .source_arena()
            .handle(slot)
            .expect("reset Builder105");
        // A configured-state control for the nondefault typed mana property;
        // the original package's actual Builder defaults to zero mana.
        let life = {
            let live = &mut session.session.state.live;
            let builder = live
                .arena
                .house_residents
                .iter_mut()
                .find(|row| row.source_entity_index == slot && row.model == BUILDER_MODEL)
                .expect("actual reset Builder source");
            builder.mana = configured_mana;
            builder.owner_entity_index = player;
            if post_build {
                builder.action = BUILDER_POST_BUILD_ACTION;
                builder.reset_counter = 0;
            }
            let source = *builder;
            source.publish_source(&mut live.arena.entities[usize::from(slot)]);
            live.arena.source_owner.insert(slot, player);
            source.life
        };
        assert!(session.session.state.live.arena.submit_settlement_damage(
            slot,
            life + 1,
            player,
            crate::combat::actors::DamageWriter::Ordinary
        ));
        let mut death = None;
        for pass in 0..128 {
            let before = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|row| row.source_entity_index == slot)
                .copied()
                .expect("retained Builder");
            let event_start = session.world_objects().events().len();
            session.step_level2_source_pass((pass % 3) as u8);
            let kill_action = if post_build {
                crate::villager::VILLAGER_REMOVAL_ACTION
            } else {
                BUILDER_KILL_ACTION
            };
            if before.action == kill_action && before.phase & 7 == 0 {
                death = Some((before, event_start));
                break;
            }
        }
        let (before, event_start) = death.expect("actual Builder death callback");
        let after = session
            .world_objects()
            .house_residents()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .expect("same-pass hidden Builder");
        assert_eq!(session.source_arena().handle(slot), Some(handle));
        assert_eq!(
            (
                after.entity_rng,
                after.owner_entity_index,
                after.drawing_enabled
            ),
            (
                if configured_mana > 0 {
                    next_rng16(before.entity_rng)
                } else {
                    before.entity_rng
                },
                if configured_mana > 0 { 0 } else { player },
                false
            ),
            "post_build={post_build} mana={configured_mana}"
        );
        assert!(session.entities()[usize::from(slot)].drawing_disabled());
        let events = &session.world_objects().events()[event_start..];
        let sphere = events
            .iter()
            .enumerate()
            .find_map(|(index, event)| match event {
                EconomyEvent::ManaSphereSpawned {
                    sphere_id,
                    source_entity_index,
                    mana,
                } if *source_entity_index == slot => Some((index, *sphere_id, *mana)),
                _ => None,
            });
        if !before.suppress_death_burst {
            let burst_order = events.iter().position(|event| matches!(event,
            EconomyEvent::DeathBurstSpawned { parent_entity_index, .. } if *parent_entity_index == slot))
            .expect("source death burst follows mana allocation");
            if let Some((sphere_order, _, _)) = sphere {
                assert!(sphere_order < burst_order);
            }
        }
        let mut consumed_sphere = None;
        if configured_mana > 0 {
            let (_, sphere_id, actual_mana) =
                sphere.expect("real source death allocates full configured mana");
            assert_eq!(actual_mana, configured_mana);
            let sphere = session
                .world_objects()
                .spheres()
                .iter()
                .find(|row| row.id == sphere_id)
                .expect("published source mana sphere");
            assert_eq!(
                (
                    sphere.mana,
                    sphere.owner_entity_index,
                    sphere.player_entity_index
                ),
                (configured_mana, player, player)
            );
            assert!(
                sphere.active
                    && !sphere.pending_delete
                    && session
                        .world_objects()
                        .map_chains
                        .is_linked(sphere.source_entity_index)
            );
            let (sphere_slot, sphere_position) = (sphere.source_entity_index, sphere.position);
            let sphere_handle = session
                .source_arena()
                .handle(sphere_slot)
                .expect("published sphere generation");
            // This focused consumer control supplies a same-owner collector at
            // the actual sphere, then invokes its real source absorption tail.
            let carrier = session
                .session
                .state
                .live
                .arena
                .spawn_mana_carrier(sphere_position, player, sphere_id)
                .expect("source collector allocation");
            let before_carried = session
                .world_objects()
                .carriers()
                .iter()
                .find(|row| row.source_entity_index == carrier)
                .unwrap()
                .carried_mana;
            assert!(
                session
                    .session
                    .state
                    .live
                    .arena
                    .absorb_sphere_into_carrier(sphere_slot, carrier)
            );
            let collector = session
                .world_objects()
                .carriers()
                .iter()
                .find(|row| row.source_entity_index == carrier)
                .unwrap();
            assert_eq!(
                (
                    collector.carried_mana,
                    collector.owner_entity_index,
                    collector.target_sphere_id
                ),
                (before_carried.wrapping_add(configured_mana), player, 0)
            );
            let collected = session
                .world_objects()
                .spheres()
                .iter()
                .find(|row| row.id == sphere_id)
                .unwrap();
            assert!(collected.pending_delete && collected.control_flags & 0x400 != 0);
            consumed_sphere = Some(sphere_handle);
            assert!(
                session
                    .world_objects()
                    .events()
                    .iter()
                    .any(|event| matches!(event,
        EconomyEvent::ManaSphereCollected { sphere_id: id, carrier_id, mana }
            if *id == sphere_id && *carrier_id == u32::from(carrier) && *mana == configured_mana))
            );
        } else {
            assert!(
                sphere.is_none(),
                "nonpositive mana cannot allocate a sphere"
            );
        }
        session.step_level2_source_pass(0);
        assert_ne!(session.source_arena().handle(slot), Some(handle));
        if let Some(sphere_handle) = consumed_sphere {
            assert_ne!(
                session.source_arena().handle(sphere_handle.source_slot),
                Some(sphere_handle)
            );
        }
    }
}

#[test]
fn ordinary_demolition_resident_publishes_and_reclaims_its_actual_arena_row() {
    let mut session = ordinary_level_two();
    let victim = *session
        .ordinary()
        .houses()
        .iter()
        .find(|row| row.entity_index == 10)
        .unwrap();
    let attacker = session.state.entity_index;
    session
        .fixture_ordinary_mut()
        .inject_house_damage(victim.entity_index, victim.life + 1, attacker.cast_signed())
        .unwrap();
    session.step_level2_source_pass(0);
    session.step_level2_source_pass(1);
    let builder = *session
        .world_objects()
        .house_residents()
        .iter()
        .find(|row| {
            row.parent_house_entity_index == victim.entity_index && row.model == BUILDER_MODEL
        })
        .unwrap();
    let slot = builder.source_entity_index;
    let builder_handle = session.source_arena().handle(slot).expect("live Builder generation");
    let raw = &session.entities()[usize::from(slot)];
    assert_eq!(
        (
            raw.active, raw.class, raw.model, raw.action, raw.life, raw.phase
        ),
        (
            true,
            5,
            BUILDER_MODEL,
            builder.action,
            builder.life,
            builder.phase
        )
    );
    assert_eq!(raw.position, builder.position);
    assert_eq!(raw.entity_rng, builder.entity_rng);
    assert_eq!(
        raw.particle_parameter_index,
        Some(BUILDER_APPEARANCE.particle)
    );
    assert_eq!(raw.source_player_entity_index(), builder.owner_entity_index);
    assert!(session.world_objects().map_chains.is_linked(slot));

    assert!(session.session.state.live.arena.submit_settlement_damage(
        slot,
        builder.life + 1,
        attacker,
        crate::combat::actors::DamageWriter::Ordinary
    ));
    let mut hidden = false;
    for pass in 0..24 {
        session.step_level2_source_pass(pass % 3);
        if let Some(row) = session
            .world_objects()
            .house_residents()
            .iter()
            .find(|row| row.source_entity_index == slot)
            && !row.drawing_enabled
        {
            assert!(session.entities()[usize::from(slot)].active);
            assert!(session.entities()[usize::from(slot)].drawing_disabled());
            hidden = true;
            break;
        }
    }
    assert!(
        hidden,
        "ordinary Builder death must reach its phase-gated hide"
    );
    // Observe the prepass write before ordinary callbacks can reuse the address.
    let mut at_boundary = session.clone();
    let live = &mut at_boundary.session.state.live;
    live.ordinary
        .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)
        .unwrap();
    assert_eq!(at_boundary.entities()[usize::from(slot)].class, 0);
    assert!(!at_boundary.world_objects().map_chains.is_linked(slot));

    session.step_level2_source_pass(0);
    assert!(
        !session
            .world_objects()
            .house_residents()
            .iter()
            .any(|row| row.source_entity_index == slot)
    );
    assert!(session.source_arena().resolve(builder_handle).is_none());
    let live = &mut session.session.state.live;
    let free = live.arena.free_slot_count();
    live.ordinary
        .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)
        .unwrap();
    assert_eq!(
        live.arena.free_slot_count(),
        free,
        "retired family rows cannot free a reused address again"
    );
}

#[test]
fn public_house_demolition_builder_constructs_and_player_claims_house() {
    use crate::PlayerCommand;
    use crate::house::HouseStepEvent;
    use crate::native_world::Mc2DispatchEvent;

    let mut session = ordinary_level_two();
    let player = session.state.entity_index;
    let victim = *session
        .ordinary()
        .houses()
        .iter()
        .find(|row| row.entity_index == 12)
        .expect("actual resident-producing Level2 House12");
    assert!(victim.active && victim.parameter.produces_villagers());
    assert_eq!(victim.parameter.destruction_successor, 0);
    let victim_handle = session.source_arena().handle(victim.entity_index).unwrap();
    let initial_houses = session
        .ordinary()
        .houses()
        .iter()
        .filter(|house| house.active)
        .filter_map(|house| session.source_arena().handle(house.entity_index))
        .map(|handle| (handle.source_slot, handle.generation))
        .collect::<std::collections::BTreeSet<_>>();
    session
        .apply_carried_spell_families(&[0, 1], Some(0))
        .unwrap();
    // Declared player resources and aim only; House, Builder, terrain,
    // ownership and source timing remain under ordinary game callbacks.
    {
        let live = &mut session.session.state.live;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, 200_000);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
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
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = 200_000;
        }
    }
    for _ in 0..256 {
        if session.session.state.live.player_protection_ticks == 0 {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
    }
    assert_eq!(session.session.state.live.player_protection_ticks, 0);
    let fire = session.shared_spells().local_player().enabled_spell_holders[0];
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 0)
        .unwrap() as i8;
    let _ = BUILDER_HOUSE_BIRTHS.with(|births| std::mem::take(&mut *births.borrow_mut()));
    let mut paid = 0;
    let mut damaged = false;
    let mut demolished = false;
    let mut builder = None;
    // A House may spawn and schedule its Builder in the same source pass.
    // Retain only candidate sound records from before that birth onward.
    let mut builder_sound_records = Vec::new();
    let mut trace = Vec::new();
    for turn in 0..2400 {
        let live_house = session
            .ordinary()
            .houses()
            .iter()
            .find(|row| row.entity_index == victim.entity_index)
            .map(|row| (row.life, row.action, row.occupants, row.active));
        let ready = session.shared_spells().pickup(fire).is_some_and(|holder| {
            holder.active_value == 0
                && session.shared_spells().player_entity().mana >= holder.max_mana
        });
        let mut command = PlayerCommand::default();
        if ready && live_house.is_some_and(|(life, _, _, active)| life >= 0 && active) {
            let yaw = 1024_i16;
            let mut launch = victim.position;
            crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 2304);
            let mut position = launch;
            let parent = session.shared_spells().player_entity();
            let parent_yaw = yaw
                .wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity)
                & 0x07ff;
            let hand = if parent.control_flags & 0x0100 != 0 {
                Some(parent_yaw.wrapping_sub(512))
            } else if parent.control_flags & 0x0200 != 0 {
                Some(parent_yaw.wrapping_add(512))
            } else {
                None
            };
            if let Some(hand) = hand {
                crate::move_entity(&mut position, hand.wrapping_add(1024), 0, 256);
            }
            let centre = victim
                .position
                .z
                .wrapping_add(victim.collision_vertical_offset);
            position.z = centre
                .wrapping_sub(parent.array_fov())
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(position)
                        .wrapping_add(256),
                )
                .max(
                    session
                        .canonical_terrain()
                        .ground_height(launch)
                        .wrapping_add(256),
                );
            launch.z = position.z.wrapping_add(parent.array_fov());
            let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                launch,
                Position {
                    z: centre,
                    ..victim.position
                },
            );
            session
                .set_entity_position(player, position)
                .unwrap();
            session.set_level2_player_aim_for_test(yaw, pitch);
            command = PlayerCommand {
                opcode: 6,
                argument_1: fire_ui,
                flags: 0x40,
                ..PlayerCommand::default()
            };
        }
        let before = session.shared_spells().player_entity().mana;
        let cost = session.shared_spells().pickup(fire).unwrap().max_mana;
        let audio_cursor = session.effect_journal().cursor(0).next_sequence;
        session.step_outer_turn(command, 0);
        builder_sound_records.extend(
            session
                .effect_journal()
                .records()
                .iter()
                .filter(|record| {
                    record.sequence >= audio_cursor
                        && matches!(
                            record.effect,
                            crate::campaign::journal::CampaignEffect::Dispatch(
                                Mc2DispatchEvent::Economy {
                                    event: crate::native_world::EconomyEvent::PreparedSound {
                                        sound_id: BUILDER_BUILD_SOUND,
                                        ..
                                    },
                                    ..
                                }
                            ) | crate::campaign::journal::CampaignEffect::Flight(
                                crate::FlightEvent::PrepareSound {
                                    sound_id: BUILDER_BUILD_SOUND,
                                    ..
                                }
                            )
                        )
                })
                .cloned(),
        );
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "real House demolition turn={turn}: {:?}",
            session.dispatch_events()
        );
        if before.saturating_sub(session.shared_spells().player_entity().mana) >= cost {
            paid += 1;
        }
        for event in session.dispatch_events() {
            if let Mc2DispatchEvent::House { events, .. } = event {
                damaged |= events.iter().any(|event| matches!(event, HouseStepEvent::Damaged {
                    entity_index, attacker_entity_index, life, .. } if *entity_index == victim.entity_index
                        && *attacker_entity_index == player && *life < victim.life));
                demolished |= events.iter().any(|event| matches!(event, HouseStepEvent::RemoveFootprint {
                    entity_index, attacker_entity_index, .. } if *entity_index == victim.entity_index
                        && *attacker_entity_index == player));
            }
        }
        builder = session
            .world_objects()
            .house_residents()
            .iter()
            .find(|row| {
                row.active
                    && row.model == BUILDER_MODEL
                    && row.parent_house_entity_index == victim.entity_index
            })
            .and_then(|row| session.source_arena().handle(row.source_entity_index));
        if trace.len() < 24 && turn % 50 == 0 {
            trace.push((
                turn,
                paid,
                live_house.map(|(life, action, occupants, _)| (life, action, occupants)),
                session.canonical_player_life_for_test(),
            ));
        }
        if turn == 100 {
            assert!(
                paid > 0 && damaged,
                "public Fireball must reach House12: house={victim:?} trace={trace:?}"
            );
        }
        if builder.is_some() || session.canonical_player_life_for_test() < 0 {
            break;
        }
    }
    let builder = builder.expect(&format!("real House12 must produce a Builder: paid={paid} damaged={damaged} demolished={demolished} trace={trace:?}"));
    assert!(paid > 0 && damaged && demolished);
    assert_eq!(
        session.source_arena().handle(victim.entity_index),
        Some(victim_handle)
    );
    let terrain_before_build = session.terrain_hash();
    let mut retreat = victim.position;
    retreat.x = retreat.x.wrapping_add(12_000);
    retreat.z = session
        .canonical_terrain()
        .ground_height(retreat)
        .wrapping_add(2_000);
    session.set_entity_position(player, retreat).unwrap();
    let mut born = None;
    let mut post_build_role = false;
    let mut build_trace = Vec::new();
    for turn in 0..4096 {
        let audio_cursor = session.effect_journal().cursor(0).next_sequence;
        session.step_outer_turn(PlayerCommand::default(), 0);
        builder_sound_records.extend(
            session
                .effect_journal()
                .records()
                .iter()
                .filter(|record| {
                    record.sequence >= audio_cursor
                        && matches!(
                            record.effect,
                            crate::campaign::journal::CampaignEffect::Dispatch(
                                Mc2DispatchEvent::Economy {
                                    event: crate::native_world::EconomyEvent::PreparedSound {
                                        sound_id: BUILDER_BUILD_SOUND,
                                        ..
                                    },
                                    ..
                                }
                            ) | crate::campaign::journal::CampaignEffect::Flight(
                                crate::FlightEvent::PrepareSound {
                                    sound_id: BUILDER_BUILD_SOUND,
                                    ..
                                }
                            )
                        )
                })
                .cloned(),
        );
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "real Builder source turn={turn}: {:?}",
            session.dispatch_events()
        );
        if session.source_arena().handle(builder.source_slot) == Some(builder)
            && let Some(row) = session
                .world_objects()
                .house_residents()
                .iter()
                .find(|row| row.active && row.source_entity_index == builder.source_slot)
        {
            post_build_role |= matches!(row.action, 104 | 105);
        }
        for (producer, house) in
            BUILDER_HOUSE_BIRTHS.with(|births| std::mem::take(&mut *births.borrow_mut()))
        {
            if producer == builder
                && !initial_houses.contains(&(house.source_slot, house.generation))
            {
                born = Some(house);
            }
        }
        if build_trace.len() < 16 && turn % 256 == 0 {
            build_trace.push((
                turn,
                session
                    .world_objects()
                    .house_residents()
                    .iter()
                    .find(|row| row.source_entity_index == builder.source_slot)
                    .copied(),
                born,
            ));
        }
        if let Some(handle) = born
            && session.source_arena().handle(handle.source_slot) == Some(handle)
            && session.ordinary().houses().iter().any(|house| {
                house.entity_index == handle.source_slot
                    && house.active
                    && house.action == crate::house::HOUSE_LIVE_ACTION
            })
        {
            break;
        }
    }
    let house = born.expect(&format!(
        "the actual Builder must construct a House: {build_trace:?}"
    ));
    let emitter = builder_sound_records
        .iter()
        .find_map(|record| match record.effect {
            crate::campaign::journal::CampaignEffect::Dispatch(Mc2DispatchEvent::Economy {
                event:
                    crate::native_world::EconomyEvent::PreparedSound {
                        source_entity_index,
                        entity_index,
                        sound_id: BUILDER_BUILD_SOUND,
                        ..
                    },
                ..
            }) if source_entity_index == builder.source_slot => Some(entity_index),
            _ => None,
        })
        .expect("the real constructing Builder reaches its source sound call");
    crate::campaign::journal::assert_unmuted_economy_sound_bridge_for(
        &builder_sound_records,
        BUILDER_BUILD_SOUND,
        Some(emitter),
    );
    assert!(
        post_build_role,
        "the same Builder must enter its post-build household role: {build_trace:?}"
    );
    assert_eq!(
        session.source_arena().handle(house.source_slot),
        Some(house)
    );
    let built = *session
        .ordinary()
        .houses()
        .iter()
        .find(|row| row.entity_index == house.source_slot)
        .expect("Builder's published House");
    assert!(
        built.active
            && built.action == crate::house::HOUSE_LIVE_ACTION
            && built.capacity > 0
            && built.occupants >= 2
            && built.collision_half_width > 0
            && built.collision_half_depth > 0
    );
    assert!(session.world_objects().map_chains.is_linked(house.source_slot));
    assert_ne!(session.terrain_hash(), terrain_before_build);
    let raw = &session.entities()[usize::from(house.source_slot)];
    assert_eq!(
        (raw.class, raw.model, raw.action, raw.position),
        (10, 45, built.action, built.position)
    );
    assert_eq!(built.owner_entity_index, 0);
    assert!(!built.parameter.possession_blocked());

    let possession = session.shared_spells().local_player().enabled_spell_holders[1];
    let holder = session
        .shared_spells()
        .pickup(possession)
        .expect("declared Possession holder");
    assert!(
        holder.active_value == 0 && session.shared_spells().player_entity().mana >= holder.max_mana
    );
    let mut position = Position {
        y: built.position.y.wrapping_add(1024),
        z: built.position.z.wrapping_add(512),
        ..built.position
    };
    position.z = position.z.max(
        session
            .canonical_terrain()
            .ground_height(position)
            .wrapping_add(256),
    );
    session
        .set_entity_position(player, position)
        .unwrap();
    let mut launch = position;
    launch.z = launch
        .z
        .wrapping_add(session.shared_spells().player_entity().array_fov());
    let target = Position {
        z: built
            .position
            .z
            .wrapping_add(built.collision_vertical_offset),
        ..built.position
    };
    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, target);
    session.set_level2_player_aim_for_test(yaw, pitch);
    let possession_ui = crate::SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|family| *family == 1)
        .unwrap() as i8;
    let cost = session.shared_spells().pickup(possession).unwrap().max_mana;
    assert!(cost > 0);
    session.step_outer_turn(
        PlayerCommand {
            opcode: 6,
            argument_1: possession_ui,
            flags: 0x40,
            ..PlayerCommand::default()
        },
        0,
    );
    let cast_mana = session.shared_spells().player_entity().mana;
    let queued_regen = session.shared_spells().player_entity().mana_regen;
    assert_eq!(
        queued_regen, -cost,
        "the real Possession holder must queue its source mana cost"
    );
    let mut possession_paid = false;
    let mut flyer = false;
    let mut effect = false;
    let mut claimed = false;
    for turn in 0..128 {
        flyer |= session
            .world_objects()
            .possession_projectiles()
            .iter()
            .any(|row| row.source_id_entity_index == player);
        effect |= session
            .world_objects()
            .possession_effects()
            .iter()
            .any(|row| row.source_id_entity_index == player);
        claimed |= session.dispatch_events().iter().any(|event| matches!(event, Mc2DispatchEvent::House { events, .. }
            if events.iter().any(|event| matches!(event, HouseStepEvent::Possessed { entity_index, owner_entity_index, .. }
                if *entity_index == house.source_slot && *owner_entity_index == player))));
        if possession_paid
            && claimed
            && session.ordinary().houses().iter().any(|row| {
                row.entity_index == house.source_slot && row.owner_entity_index == player
            })
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        if turn == 0 {
            let parent = session.shared_spells().player_entity();
            let expected = cast_mana
                .wrapping_add(queued_regen)
                .clamp(0, parent.max_mana);
            assert_eq!(
                parent.mana, expected,
                "the next real player upkeep must consume the queued cost"
            );
            possession_paid = true;
        }
    }
    assert!(
        possession_paid && flyer && effect && claimed,
        "public Possession must claim the actual built House: paid={possession_paid} flyer={flyer} effect={effect} claimed={claimed}"
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session.source_arena().handle(house.source_slot),
        Some(house)
    );
    assert_eq!(session.world_objects().source_owner(house.source_slot), player);
    let mana = session
        .world_objects()
        .owner_mana_rows
        .iter()
        .find(|row| {
            row.source_entity_index == house.source_slot && row.player_entity_index == player
        })
        .expect("the actual built House contributes to its player's source mana census");
    assert_eq!(
        mana.mana,
        (1_000 * i32::from(built.parameter.life_mana_scalar)) >> 7
    );
    assert!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == house.source_slot)
    );
    eprintln!(
        "public House{} -> Builder{builder:?} -> House{house:?} owner{player}",
        victim.entity_index
    );
}

#[test]
fn ordinary_level_two_demolition_builder_constructs_a_live_house() {
    let mut session = ordinary_level_two();
    let initial_slots = session
        .ordinary()
        .houses()
        .iter()
        .filter(|house| house.active)
        .map(|house| {
            (
                house.entity_index,
                session.world_objects().slot_generation(house.entity_index),
            )
        })
        .collect::<BTreeMap<_, _>>();
    // This is a resident-producing House, with buildable land beside
    // surviving neighbour 10. Scenery rows 1..9 do not spawn a Builder;
    // demolishing shoreline House 10 remains the separate reclaim case.
    let victim = *session
        .ordinary()
        .houses()
        .iter()
        .find(|house| house.entity_index == 12)
        .unwrap();
    assert!(victim.parameter.produces_villagers());
    assert_eq!(victim.parameter.destruction_successor, 0);
    let attacker = session.state.entity_index;
    session
        .fixture_ordinary_mut()
        .inject_house_damage(victim.entity_index, victim.life + 1, attacker.cast_signed())
        .unwrap();
    session.step_level2_source_pass(0);
    session.step_level2_source_pass(1);
    let builder = *session
        .world_objects()
        .house_residents()
        .iter()
        .find(|row| {
            row.parent_house_entity_index == victim.entity_index && row.model == BUILDER_MODEL
        })
        .expect("ordinary RemoveCastleStage produced its final Builder");
    assert_eq!(
        builder.pending_damage, 1,
        "demolition constructor retains its source damage residue"
    );
    assert_eq!(
        builder.semantic_kind,
        crate::level_definition::CreatureKind::Builder
    );
    assert!(
        !session
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.entity_index == victim.entity_index)
            .unwrap()
            .active
    );
    let terrain_before_build = session.terrain_hash();
    if std::env::var_os("MC_SETTLEMENT_TRACE").is_some() {
        eprintln!("ordinary Builder birth: {builder:?}");
    }
    let mut born = None;
    for pass in 0..4096_u16 {
        session.step_level2_source_pass((pass % 3) as u8);
        if pass % 256 == 0 && std::env::var_os("MC_SETTLEMENT_TRACE").is_some() {
            eprintln!(
                "ordinary Builder pass {pass}: {:?}",
                session
                    .world_objects()
                    .house_residents()
                    .iter()
                    .find(|row| row.source_entity_index == builder.source_entity_index)
            );
        }
        if let Some(house) = session.ordinary().houses().iter().find(|house| {
            house.active
                && initial_slots
                    .get(&house.entity_index)
                    .is_none_or(|generation| {
                        *generation != session.world_objects().slot_generation(house.entity_index)
                    })
        }) {
            born = Some(*house);
            if house.action == crate::house::HOUSE_LIVE_ACTION {
                break;
            }
        }
    }
    let house = born.unwrap_or_else(|| {
        panic!(
            "no Builder house; current residents: {:?}",
            session.world_objects().house_residents()
        )
    });
    assert_eq!(house.action, crate::house::HOUSE_LIVE_ACTION);
    assert!(house.capacity > 0 && house.occupants >= 2);
    assert!(house.collision_half_width > 0 && house.collision_half_depth > 0);
    let raw = &session.entities()[usize::from(house.entity_index)];
    assert_eq!(
        (raw.class, raw.model, raw.action, raw.life, raw.phase),
        (10, 45, house.action, house.life, house.phase)
    );
    assert_eq!(raw.position, house.position);
    assert!(raw.active && session.world_objects().map_chains.is_linked(house.entity_index));
    assert_ne!(session.terrain_hash(), terrain_before_build);
    // Neutral source houses retain bit 0 and render through their BUILD
    // terrain. Possession clears that bit through the ordinary callback,
    // binds ownership/mana, and admits particle 177 to sprite consumers.
    session
        .fixture_ordinary_mut()
        .submit_house_possession(house.entity_index, attacker, 1)
        .unwrap();
    session.step_level2_source_pass(0);
    assert_eq!(session.world_objects().source_owner(house.entity_index), attacker);
    assert_eq!(
        session
            .world_objects()
            .owner_mana_rows
            .iter()
            .find(|row| row.source_entity_index == house.entity_index)
            .unwrap()
            .player_entity_index,
        0,
        "a same-pass refresh must retain the pre-possession boundary owner"
    );
    session.step_level2_source_pass(1);
    let owned = session
        .ordinary()
        .houses()
        .iter()
        .find(|row| row.entity_index == house.entity_index)
        .copied()
        .unwrap();
    assert_eq!(owned.owner_entity_index, attacker);
    let mana = session
        .world_objects()
        .owner_mana_rows
        .iter()
        .find(|row| row.source_entity_index == house.entity_index)
        .unwrap();
    assert_eq!(mana.player_entity_index, attacker);
    assert_eq!(
        mana.mana,
        (1_000 * i32::from(owned.parameter.life_mana_scalar)) >> 7
    );
    assert!(
        session
            .campaign_entity_presentations(0)
            .unwrap()
            .iter()
            .any(|row| row.entity_index == house.entity_index)
    );
    eprintln!(
        "actual Level2 House {} demolition -> Builder {} action {} -> House {} BUILD {} action {} occupants {}/{} at {:?}",
        victim.entity_index,
        builder.source_entity_index,
        builder.action,
        house.entity_index,
        house.building_index,
        house.action,
        house.occupants,
        house.capacity,
        house.position
    );

    // Exercise the real teardown/rebuild/constructor sequence which can
    // reuse a settlement address during a later authored group callback.
    session
        .fixture_ordinary_mut()
        .inject_house_damage(owned.entity_index, owned.life + 1, attacker.cast_signed())
        .unwrap();
    session.step_level2_source_pass(0);
    session.step_level2_source_pass(1);
    assert!(session.entities()[usize::from(owned.entity_index)].drawing_disabled());
    let live = &mut session.session.state.live;
    let generation = live.arena.slot_generation(owned.entity_index);
    assert!(
        live.arena
            .settlement_mana_source_slots()
            .any(|slot| slot == owned.entity_index)
    );
    live.ordinary
        .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)
        .unwrap();
    live.arena
        .rebuild_source_arena_with_terrain(&mut live.terrain, &[])
        .unwrap();
    // 49F90 sorts all existing free addresses, including older holes.
    // Consume those normally rather than forcing the desired slot first.
    let mut reused = None;
    for _ in 1..1000 {
        let slot = live
            .arena
            .allocate_house_resident(
                owned.entity_index,
                0,
                crate::world::settlement::HouseResidentRequest {
                    position: owned.position,
                    model: 13,
                    action: 105,
                    attacker_entity_index: 0,
                },
                &mut live.terrain,
            )
            .expect("ordinary free arena retains reclaimed House address");
        if slot == owned.entity_index {
            reused = Some(slot);
            break;
        }
    }
    let reused = reused.expect("canonical allocation must revisit the reclaimed House address");
    assert_ne!(live.arena.slot_generation(reused), generation);
    assert!(
        !live
            .arena
            .settlement_mana_source_slots()
            .any(|slot| slot == reused)
    );
    live.arena.refresh_owner_mana_rows();
    assert!(
        !live
            .arena
            .owner_mana_rows
            .iter()
            .any(|row| row.source_entity_index == reused
                && row.source_class == 10
                && row.source_model == 45)
    );
}
