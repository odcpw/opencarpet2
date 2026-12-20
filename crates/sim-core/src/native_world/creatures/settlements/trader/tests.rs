use crate::native_world::tests::level_two_fixture_path;
use super::*;
use crate::native_world::{ArenaObjectKind, NativeWorld};

#[test]
fn level_twenty_two_reset_adoption_and_actual_row_constructor_are_distinct() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    let package = std::env::var_os("MC_LEVEL22_SETTLEMENT_PACKAGE").map_or_else(
        || {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/settlement-20261105-integration/owner-current/level22",
            )
        },
        std::path::PathBuf::from,
    );
    let mut campaign =
        CampaignSession::open(&package, CampaignSelection::ordinary(22).unwrap())
            .expect("qualified current whole Level22 owner package");
    let session = campaign.simulation_mut();
    let feature = *session
        .mission()
        .authored_features()
        .iter()
        .find(|feature| feature.index == 237)
        .unwrap();
    assert_eq!(
        (feature.kind, feature.subtype, feature.activation_group),
        (5, 14, 0)
    );
    let captured = session.entities()[147].clone();
    assert_eq!((captured.class, captured.model), (5, 14));
    assert_eq!(
        (captured.position.x >> 8, captured.position.y >> 8),
        (feature.tile_x, feature.tile_y)
    );
    let captured_handle = session.source_arena().handle(147).unwrap();
    assert_eq!(
        session
            .world_objects()
            .house_residents()
            .iter()
            .filter(|row| row.initial_package && row.model == TRADER_MODEL)
            .count(),
        1
    );
    let baseline = session.campaign_state_hash();
    session
        .session
        .state
        .live
        .arena
        .adopt_reset_settlement_sources();
    session
        .session
        .state
        .live
        .arena
        .adopt_reset_settlement_sources();
    assert_eq!(
        session.campaign_state_hash(),
        baseline,
        "adoption cannot allocate or rerun construction"
    );
    assert_eq!(session.entities()[147], captured);
    assert_eq!(session.source_arena().handle(147), Some(captured_handle));

    // Separate constructor control using the actual qualified authored row.
    // The captured group0 actor above is already present; this is not an
    // ordinary second birth or a claim that reset lost its Trader.
    let max_life = session
        .session
        .definition
        .authored_creature_max_life(feature.index)
        .unwrap() as i32;
    let live = &mut session.session.state.live;
    let before_phase = live.arena.class5_model14_constructor_phase;
    let free = live.arena.free_slot_count();
    for invalid in [0, -1] {
        assert!(
            live.arena
                .allocate_authored_trader(
                    feature.index,
                    feature.world_position(0),
                    invalid,
                    &live.terrain
                )
                .is_none()
        );
        assert_eq!(live.arena.free_slot_count(), free);
        assert_eq!(live.arena.class5_model14_constructor_phase, before_phase);
    }
    let source = live
        .arena
        .allocate_authored_trader(
            feature.index,
            feature.world_position(0),
            max_life,
            &live.terrain,
        )
        .expect("shared typed Trader constructor admits real non-Level2 row237");
    assert_ne!(source.source_entity_index, captured_handle.source_slot);
    assert_eq!(source.authored_index, feature.index);
    assert_eq!(
        (source.model, source.action, source.life, source.max_life),
        (TRADER_MODEL, TRADER_ACTION, max_life, max_life)
    );
    assert_eq!(
        live.arena.class5_model14_constructor_phase,
        before_phase.wrapping_add(1)
    );
    assert_eq!(live.arena.free_slot_count(), free - 1);
    let child = live.arena.handle(source.source_entity_index).unwrap();
    assert!(
        live.arena.resolve(child).is_some(),
        "actual typed arena publication"
    );
    assert!(live.arena.map_chains.is_linked(child.source_slot));
    assert_eq!(live.arena.handle(147), Some(captured_handle));
    assert_eq!(live.arena.entities[147], captured);
}

fn trader_position() -> Position {
    Position {
        x: 0x2800,
        y: 0x3100,
        z: 0,
    }
}

#[test]
fn configured_authored_trader_mana_reaches_scheduled_death_and_reclaim() {
    use crate::game_session::ActorLifecycle;

    let mut session = crate::native_world::tests::level_two_campaign_session();
    let player = session.state.entity_index;
    let source = {
        let live = &mut session.session.state.live;
        live.arena
            .allocate_authored_trader(125, trader_position(), TRADER_MAX_LIFE, &live.terrain)
            .unwrap()
    };
    assert_eq!(source.mana, 0);
    let slot = source.source_entity_index;
    let handle = session.source_arena().handle(slot).unwrap();
    let observed = |session: &crate::native_world::Mc2Simulation| {
        session
            .creature_page_sources()
            .find(|row| row.identity.handle == handle)
    };
    let alive = observed(&session).unwrap();
    assert_eq!(
        alive.identity.kind,
        crate::level_definition::CreatureKind::Trader
    );
    assert_eq!(alive.health, Some((source.life, source.max_life)));
    assert_eq!(alive.lifecycle, ActorLifecycle::Alive);
    assert_eq!(
        (
            alive.pose.x,
            alive.pose.y,
            alive.pose.z,
            alive.pose.yaw,
            alive.pose.pitch,
            alive.roll
        ),
        (
            source.position.x,
            source.position.y,
            source.position.z,
            source.yaw,
            source.pitch,
            source.roll
        )
    );

    let (rng, owner) = {
        let live = &mut session.session.state.live;
        // Configured positive state on the actual authored constructor;
        // no claim that an ordinary default mission supplies this mana.
        let row = live
            .arena
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        row.mana = 731;
        row.action = 117;
        row.phase = 0;
        row.source_byte_3e = 0;
        let source = *row;
        let behavior = live.arena.house_residents.traders.get_mut(&slot).unwrap();
        behavior.owner = player;
        let state = *behavior;
        publish_source(
            &source,
            state,
            &mut live.arena.entities[usize::from(slot)],
        );
        (source.entity_rng, state.owner)
    };
    assert_eq!(owner, player);
    let event_start = session.world_objects().events().len();
    session.step_level2_source_pass(0);
    assert!(
        session
            .dispatch_events()
            .iter()
            .all(|event| !matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
    );
    let source = session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.source_entity_index == handle.source_slot)
        .unwrap();
    assert!(!source.drawing_enabled);
    let hidden = observed(&session).unwrap();
    assert_eq!(hidden.lifecycle, ActorLifecycle::Hidden);
    assert_eq!(hidden.health, Some((source.life, source.max_life)));
    assert_eq!(source.entity_rng, next_rng16(rng));
    assert_eq!(
        session.source_arena().handle(handle.source_slot),
        Some(handle)
    );
    assert_eq!(
        session.source_arena().house_residents.traders[&handle.source_slot].owner,
        0
    );
    let events = &session.world_objects().events()[event_start..];
    let (sphere_order, sphere_id) = events
        .iter()
        .enumerate()
        .find_map(|(i, event)| match event {
            crate::native_world::EconomyEvent::ManaSphereSpawned {
                sphere_id,
                source_entity_index,
                mana: 731,
            } if *source_entity_index == handle.source_slot => Some((i, *sphere_id)),
            _ => None,
        })
        .expect("actual authored Trader mana birth");
    let burst_order = events
        .iter()
        .position(|event| {
            matches!(event,
        crate::native_world::EconomyEvent::DeathBurstSpawned { parent_entity_index, .. }
            if *parent_entity_index == handle.source_slot)
        })
        .unwrap();
    assert!(sphere_order < burst_order);
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.id == sphere_id)
        .unwrap();
    assert_eq!(
        (
            sphere.mana,
            sphere.owner_entity_index,
            sphere.player_entity_index
        ),
        (731, player, player)
    );
    assert!(sphere.active && !sphere.pending_delete);
    assert!(
        session
            .source_arena()
            .handle(sphere.source_entity_index)
            .is_some()
    );
    session.step_level2_source_pass(1);
    assert_ne!(
        session.source_arena().handle(handle.source_slot),
        Some(handle)
    );
    assert!(session.source_arena().resolve(handle).is_none());
    assert!(observed(&session).is_none());
    if session.source_arena().handle(handle.source_slot).is_none() {
        assert!(!session.entities()[usize::from(handle.source_slot)].active);
        assert!(!session.world_objects().map_chains.is_linked(handle.source_slot));
    }
}

fn empty_context<'a>() -> TraderAction113Context<'a> {
    TraderAction113Context {
        pending_damage: 0,
        linked_head: 0,
        linked: &[],
        target: None,
        buildings: &[],
    }
}

#[test]
fn trader_rows_are_the_complete_group3_source_order() {
    assert_eq!(TRADER_AUTHORED_ROWS.len(), 27);
    assert_eq!(TRADER_AUTHORED_ROWS[0], 125);
    assert_eq!(TRADER_AUTHORED_ROWS[26], 151);
    assert!(
        TRADER_AUTHORED_ROWS
            .windows(2)
            .all(|rows| rows[1] == rows[0].wrapping_add(1))
    );
    assert!(
        TRADER_AUTHORED_ROWS
            .iter()
            .copied()
            .all(is_authored_trader_row)
    );
    assert!(!is_authored_trader_row(124));
    assert!(!is_authored_trader_row(152));
}

#[test]
fn trader_constructor_payload_is_source_exact_and_rng_discriminating() {
    let slot = 147_u16;
    let initial_rng = 0x1357_u16;
    let entity_rng = initial_rng.wrapping_mul(9_377).wrapping_add(9_439);
    let angle = i16::try_from(entity_rng & 0x07ff).expect("angle fits") - 1;
    let payload = trader_constructor_payload(
        slot,
        initial_rng,
        125,
        3,
        trader_position(),
        TRADER_MAX_LIFE,
    );

    assert_eq!(payload.entity_rng, entity_rng);
    assert_eq!(payload.initial_dword_0x10, 47);
    assert_eq!(payload.dword_0x10, 2);
    assert_eq!(payload.source_class, 5);
    assert_eq!(payload.model, 14);
    assert_eq!(payload.action, 113);
    assert_eq!(payload.minimum_speed, 54);
    assert_eq!(payload.maximum_speed, 18);
    assert_eq!(payload.actual_speed, 18);
    assert_eq!(payload.max_life, 1_000);
    assert_eq!(payload.life, 1_000);
    assert_eq!(payload.mana, 0);
    assert_eq!(payload.max_mana, 0);
    assert_eq!(payload.subspell_index, 500);
    assert_eq!(payload.byte_0x38, 1);
    assert_eq!(payload.descriptor_index, 100);
    assert_eq!(payload.source_byte_39, 64);
    assert_eq!(payload.xtype, 3);
    assert_eq!(payload.source_byte_3e, 3);
    assert_eq!(payload.particle_index, 219);
    assert_eq!(
        (payload.yaw, payload.pitch, payload.roll),
        (angle, angle, angle)
    );
    assert_eq!(payload.fov, 0);
    assert_eq!((payload.shift_rot_x, payload.shift_rot_y), (128, 128));
    assert!(payload.active && payload.drawing_enabled);
}

#[test]
fn level_two_trader_group3_constructor_and_action113_are_exact() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path())
        .expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 Trader model-local session");
    let baseline_hash = session.campaign_state_hash();

    let mut rows = Vec::new();
    for authored_index in TRADER_AUTHORED_ROWS {
        rows.push(
            session
                .fixture_world_objects_mut()
                .allocate_authored_trader(authored_index, trader_position(), TRADER_MAX_LIFE)
                .expect("every authored Trader row allocates"),
        );
    }
    assert_eq!(
        rows.iter()
            .map(|source| source.authored_index)
            .collect::<Vec<_>>(),
        TRADER_AUTHORED_ROWS
    );
    assert!(rows.iter().all(|source| {
        source.model == TRADER_MODEL
            && source.action == TRADER_ACTION
            && source.minimum_speed == TRADER_MINIMUM_SPEED
            && source.maximum_speed == TRADER_MAXIMUM_SPEED
            && source.actual_speed == TRADER_MAXIMUM_SPEED
            && source.max_life == TRADER_MAX_LIFE
            && source.life == TRADER_MAX_LIFE
            && source.mana == TRADER_MANA
            && source.max_mana == TRADER_MAX_MANA
            && source.subspell_index == TRADER_SUBSPELL_INDEX
            && source.source_byte_39 == TRADER_SOURCE_BYTE_39
            && source.particle_index == TRADER_PARTICLE_INDEX
            && source.shift_rot_x == TRADER_SHIFT_ROT_X
            && source.shift_rot_y == TRADER_SHIFT_ROT_Y
            && source.active
            && source.drawing_enabled
    }));
    assert_eq!(session.world_objects().authored_class5_runtime().len(), 27);
    assert!(
        session
            .world_objects()
            .authored_class5_runtime()
            .iter()
            .all(|state| {
                state.byte_0x38 == TRADER_BYTE_0X38
                    && state.xtype == TRADER_XTYPE
                    && state.descriptor_index == TRADER_DESCRIPTOR_INDEX
                    && state.pending_damage == 0
                    && state.linked_head == 0
            })
    );

    let no_slot_phase = session.world_objects().class5_model14_constructor_phase;
    let no_slot_rng = session.world_objects().source_rng.clone();
    session.fixture_world_objects_mut().slots.free_slots.clear();
    assert!(
        session
            .fixture_world_objects_mut()
            .allocate_authored_trader(151, trader_position(), TRADER_MAX_LIFE)
            .is_none()
    );
    assert!(session.world_objects().authored_class5().len() >= 27);
    assert!(session.world_objects().slots.free_slots.is_empty());
    assert_eq!(
        session.world_objects().class5_model14_constructor_phase,
        no_slot_phase
    );
    assert_eq!(session.world_objects().source_rng, no_slot_rng);

    let mut source = rows[0];
    let source_before = source;
    let first_rng = source_before
        .entity_rng
        .wrapping_mul(9_377)
        .wrapping_add(9_439);
    let second_rng = first_rng.wrapping_mul(9_377).wrapping_add(9_439);
    let expected_roll = i16::try_from(
        (i32::from(source_before.roll)
            + (i32::from(second_rng & 0xff) + 85)
                * (2 * (i32::from(first_rng % 0x009d) / 79) - 1))
            & 0x07ff,
    )
    .expect("roll fits");
    let mut context = empty_context();
    let effects = step_trader_action113(&mut source, &mut context);
    assert!(effects.moved);
    assert_eq!(source.action, TRADER_ACTION);
    assert_eq!(source.word_0x96_150, 0);
    assert_eq!(source.actual_speed, TRADER_MAXIMUM_SPEED);
    assert_eq!(source.entity_rng, second_rng);
    assert_eq!(source.roll, expected_roll);
    assert!(effects.selected_target.is_none());
    assert!(!effects.released_target);

    let mut replay = source_before;
    let mut replay_context = empty_context();
    let replay_effects = step_trader_action113(&mut replay, &mut replay_context);
    assert_eq!(source, replay);
    assert_eq!(effects, replay_effects);

    let attacker = TraderTarget {
        entity_index: 777,
        class: 3,
        model: 0,
        active: true,
        minimum_speed: 0,
        dword_0x10: 0,
        position: source_before.position,
    };
    let mut hit_source = source_before;
    hit_source.pending_word_0x62 = attacker.entity_index;
    let mut hit_context = TraderAction113Context {
        pending_damage: 100,
        linked_head: 0,
        linked: &[],
        target: Some(attacker),
        buildings: &[],
    };
    let hit_effects = step_trader_action113(&mut hit_source, &mut hit_context);
    assert_eq!(hit_source.life, 900);
    assert_eq!(hit_source.pending_word_0x62, 0);
    assert_eq!(hit_source.word_0x26, attacker.entity_index);
    assert_eq!(hit_source.word_0x96_150, attacker.entity_index);
    assert_eq!(hit_source.action, TRADER_HIT_ACTION);
    assert_eq!(hit_source.actual_speed, TRADER_MINIMUM_SPEED);
    assert_eq!(
        hit_effects.player_feedback_entity,
        Some(attacker.entity_index)
    );

    // Bind the mailbox effect through the real dynamic-arena dispatcher:
    // the Trader consumes its sidecar damage and the existing Nyphur
    // authority receives the source player-feedback word.
    let trader_slot = rows[0].source_entity_index;
    let player_slot = session.rival_wizards.common_upkeep(0).source_slot;
    session
        .fixture_world_objects_mut()
        .authored_class5
        .iter_mut()
        .find(|candidate| candidate.source_entity_index == trader_slot)
        .expect("production Trader row")
        .pending_word_0x62 = player_slot;
    session
        .fixture_world_objects_mut()
        .authored_class5_runtime_mut(trader_slot)
        .expect("production Trader sidecar")
        .pending_damage = 100;
    assert!(session.step_dynamic_arena(
        0,
        trader_slot,
        ArenaObjectKind::AuthoredClass5,
    ));
    let production_after = session
        .world_objects()
        .authored_class5()
        .iter()
        .find(|candidate| candidate.source_entity_index == trader_slot)
        .copied()
        .expect("production Trader remains live after contact");
    assert_eq!(production_after.life, 900);
    assert_eq!(production_after.action, TRADER_HIT_ACTION);
    assert_eq!(production_after.word_0x96_150, player_slot);
    assert_eq!(
        session
            .world_objects()
            .authored_class5_runtime()
            .iter()
            .find(|state| state.source_entity_index == trader_slot)
            .expect("production Trader sidecar remains keyed")
            .pending_damage,
        100
    );
    assert_eq!(session.rival_wizards.common_upkeep(0).word_0x248, 200);

    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_hash);
}
