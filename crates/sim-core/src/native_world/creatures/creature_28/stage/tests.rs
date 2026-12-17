use super::*;
use crate::native_world::{RuntimeStageVariable, SessionTerrain};

fn fixture() -> (RuntimeSnapshot, SessionTerrain) {
    let session = crate::native_world::tests::level_two_campaign_session();
    (
        session.runtime().clone(),
        session.canonical_terrain().clone(),
    )
}

fn actor(mode: u8) -> Actor {
    Actor {
        rules: super::super::SOURCE_PROPERTIES,
        slot: 40,
        source_id: 40,
        action: 231,
        phase: 0,
        flags: 0x0800_0000 | 0x800,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 5_000,
        },
        rng: 1,
        yaw: 0,
        pitch: 0,
        half_width: 384,
        roll: 0,
        speed: 92,
        minimum_speed: 120,
        maximum_speed: 64,
        life: 8_000,
        max_life: 8_000,
        timer: 0,
        source_animation: 0,
        descriptor: 93,
        subspell_index: 2_000,
        target: 11,
        child_head: 0,
        parent: 10,
        route_index: 1,
        route_mode: mode,
        route_relation: 3,
        route_remaining: 32,
        route_duration: 32,
        attacker: 0,
        killer: 0,
        pending_damage: 0,
        pending_attacker: 0,
        target_scan_limit: 64,
        source_counter: 8,
        visual: super::super::SOURCE_IDLE_VISUAL,
        animation_frame: 0,
        animation_limit: 4,
    }
}

#[test]
fn movement_uses_the_current_original_descriptor_subtype() {
    let (_, terrain) = fixture();
    for (descriptor, expected_yaw) in [
        (super::super::SOURCE_DESCRIPTOR, 113),
        (super::super::SOURCE_RECOVERY_DESCRIPTOR, 256),
    ] {
        let mut source = actor(0);
        source.flags &= !0x800;
        source.descriptor = descriptor;
        source.yaw = 0;
        source.roll = 400;
        source.speed = 0;
        let _ = super::super::move_actor(&mut source, &terrain);
        assert_eq!(source.yaw, expected_yaw, "descriptor {descriptor}");
    }
}

fn target(slot: u16, model: u8, position: Position) -> super::super::Target {
    super::super::Target {
        slot,
        source_id: slot,
        class: 5,
        model,
        action: 231,
        phase: 0,
        flags: 0,
        life: 8_000,
        position,
        yaw: 0,
        half_width: 384,
        next: 0,
        attacker: 0,
        killer: 0,
        route_index: 0,
        route_relation: 0,
        route_target: 0,
        parent: 0,
        route_mode: 0,
        relations: crate::native_world::source_target::Relations {
            target: Some(0),
            attacker: Some(0),
            parent: Some(0),
            stage_mode: Some(0),
            stage_index: Some(0),
            stage_relation: Some(0),
            next: Some(0),
        },
        source_yaw: Some(0),
        source_roll: Some(0),
        pitch_extent: Some(384),
    }
}

fn frame<'a>(
    terrain: &'a SessionTerrain,
    targets: &'a [Target],
    same_model: &'a [u16],
) -> Frame<'a> {
    Frame {
        terrain,
        targets,
        current_target: None,
        sentinel: None,
        class3: &[],
        families: None,
        attack_animation_count: None,
        same_model,
    }
}

#[test]
fn stagevar231_routes_a_normal_actor_toward_its_authored_point() {
    let (mut runtime, terrain) = fixture();
    let destination = Position {
        x: 30_000,
        y: 28_000,
        z: 0,
    };
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 1,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::AxisScalar(
            u32::from(destination.x) | (u32::from(destination.y) << 16),
        ),
    };
    let targets = [];
    let frame = frame(&terrain, &targets, &[]);
    let mut actor = actor(1);
    let mut effects = CallbackEffects::default();

    step(&mut actor, &frame, &runtime, &mut effects).unwrap();

    assert_eq!(
        i32::from(actor.roll as u16),
        crate::heading_for_positions(actor.position, destination),
        "mode1 must turn toward the authored point on its eight-turn cadence"
    );
    assert!(!effects.stage_hide);
}

#[test]
fn mode14_expiry_rebinds_the_next_route_and_clears_parent_and_target() {
    let (mut runtime, terrain) = fixture();
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 14,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::AxisScalar(0),
    };
    let targets = [target(10, 5, Position::default())];
    let frame = frame(&terrain, &targets, &[]);
    let mut actor = actor(14);
    actor.route_remaining = 1;
    actor.parent = 10;
    actor.target = 11;
    let mut effects = CallbackEffects::default();

    step(&mut actor, &frame, &runtime, &mut effects).unwrap();

    assert_eq!((actor.route_index, actor.route_mode), (3, 10));
    assert_eq!((actor.parent, actor.target), (0, 0));
    assert!(!effects.stage_hide);
}

#[test]
fn mode13_parent_loss_expires_with_both_source_mana_sphere_producers() {
    let (mut runtime, terrain) = fixture();
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 13,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::AxisScalar(0),
    };
    let targets = [];
    let frame = frame(&terrain, &targets, &[]);
    let mut actor = actor(13);
    actor.parent = 99;
    actor.route_remaining = 24;
    let mut effects = CallbackEffects::default();

    step(&mut actor, &frame, &runtime, &mut effects).unwrap();

    assert_eq!(actor.route_remaining, 0);
    assert!(effects.stage_hide);
    assert!(effects.stage_mana_expiry);
    assert!(effects.stage_mana_mode13);
}

#[test]
fn mode13_live_parent_and_no_hostile_target_continue_without_expiry() {
    let (mut runtime, terrain) = fixture();
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 13,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::AxisScalar(0),
    };
    let parent = target(
        10,
        5,
        Position {
            x: 22_000,
            y: 20_000,
            z: 5_000,
        },
    );
    let targets = [parent];
    let frame = frame(&terrain, &targets, &[]);
    let mut actor = actor(13);
    actor.parent = 10;
    actor.target = 0;
    actor.route_remaining = 24;
    let mut effects = CallbackEffects::default();

    step(&mut actor, &frame, &runtime, &mut effects).unwrap();

    assert_eq!(actor.route_remaining, 19);
    assert!(!effects.stage_hide);
    assert!(!effects.stage_mana_expiry);
}

#[test]
fn configured_stage_reads_descriptors_only_on_source_reached_paths() {
    let (runtime, terrain) = fixture();
    let ctx = frame(&terrain, &[], &[]);
    for mode in [0, 11, 15, 18, 255] {
        let mut row = actor(mode);
        row.route_index = 255;
        let before = row;
        let mut effects = CallbackEffects::default();
        step(&mut row, &ctx, &runtime, &mut effects).unwrap();
        assert_eq!(
            row, before,
            "source default mode{mode} does not read the table"
        );
    }
    let mut attack = actor(10);
    attack.route_index = 255;
    attack.target = 123;
    step(&mut attack, &ctx, &runtime, &mut CallbackEffects::default()).unwrap();
    assert_eq!((attack.action, attack.target), (SOURCE_ATTACK_ACTION, 123));
    for mode in [1, 5, 6, 7, 8, 9] {
        let mut row = actor(mode);
        row.route_index = 255;
        row.source_counter = 1;
        step(&mut row, &ctx, &runtime, &mut CallbackEffects::default()).unwrap();
        assert_eq!(
            row.action, 231,
            "no descriptor access before the helper cadence"
        );
    }
    for mode in [6, 7, 8, 9] {
        let mut row = actor(mode);
        row.route_index = 255;
        row.source_counter = 16;
        step(&mut row, &ctx, &runtime, &mut CallbackEffects::default()).unwrap();
        let rng = 1_u16.wrapping_mul(9377).wrapping_add(9439);
        assert_eq!((row.rng, row.roll), (rng, (rng % 113 + 142) as i16));
    }
}

#[test]
fn configured_follow_fatal_helper_still_runs_the_wrapper_attack_tail() {
    let (mut runtime, terrain) = fixture();
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 3,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::LiveEntity(10),
    };
    let position = actor(3).position;
    let mut leader = target(10, 5, position);
    leader.life = -1;
    leader.flags = 0x400;
    leader.relations.target = Some(11);
    let targets = [leader, target(11, 5, position)];
    let ctx = frame(&terrain, &targets, &[]);
    for mode in [3, 4] {
        let mut row = actor(mode);
        row.pending_damage = 9000;
        row.pending_attacker = 11;
        let mut effects = CallbackEffects::default();
        step(&mut row, &ctx, &runtime, &mut effects).unwrap();
        assert_eq!(row.life, -1000);
        assert_eq!(
            (row.action, row.route_mode, row.target),
            (SOURCE_ATTACK_ACTION, 10, if mode == 3 { 10 } else { 11 }),
            "the wrapper follows its current pointer even after the fatal helper"
        );
        assert!(
            !effects.population_decrement,
            "mailbox death does not run movement"
        );
    }
}

#[test]
fn configured_follow_separates_from_leader_after_peer_and_blocked_heading() {
    let (mut runtime, terrain) = fixture();
    runtime.stage_variables[1] = RuntimeStageVariable {
        kind: 5,
        flags: 0,
        word_2: 0,
        relation: RuntimeRelation::LiveEntity(10),
    };
    let mut row = actor(5);
    row.flags |= 0x40000;
    let leader = target(
        10,
        5,
        Position {
            x: 20_100,
            ..row.position
        },
    );
    let peer = target(
        42,
        super::super::SOURCE_MODEL,
        Position {
            x: 19_900,
            ..row.position
        },
    );
    let targets = [leader, peer];
    let ctx = frame(&terrain, &targets, &[42]);
    step(&mut row, &ctx, &runtime, &mut CallbackEffects::default()).unwrap();
    assert_eq!(
        row.roll,
        heading_for_positions(leader.position, row.position) as i16
    );
    assert_ne!(
        row.roll,
        heading_for_positions(peer.position, row.position) as i16,
        "peer overlap must not return before leader separation"
    );
}

#[test]
fn configured_parent_pose_uses_current_dead_parent_and_actual_sentinel() {
    let (runtime, terrain) = fixture();
    let stale = target(10, 5, Position::default());
    let mut parent = target(
        10,
        5,
        Position {
            x: 31_000,
            y: 32_000,
            z: 900,
        },
    );
    parent.life = -1;
    parent.source_yaw = Some(123);
    parent.source_roll = Some(456);
    let lookup = |slot| (slot == 10).then_some(parent);
    let stale_targets = [stale];
    let ctx = Frame {
        current_target: Some(&lookup),
        ..frame(&terrain, &stale_targets, &[])
    };
    let mut row = actor(12);
    let mut effects = CallbackEffects::default();
    step(&mut row, &ctx, &runtime, &mut effects).unwrap();
    assert!(effects.stage_hide);
    assert_eq!(
        (row.position, row.yaw, row.roll),
        (parent.position, 123, 456)
    );
    assert_eq!(terrain.source_predicted_position(), parent.position);

    let mut sentinel = parent;
    sentinel.slot = 0;
    sentinel.position.z = -4;
    let ctx = Frame {
        sentinel: Some(sentinel),
        ..frame(&terrain, &[], &[])
    };
    let mut row = actor(12);
    row.parent = 0;
    let mut effects = CallbackEffects::default();
    step(&mut row, &ctx, &runtime, &mut effects).unwrap();
    assert!(effects.stage_hide);
    assert_eq!(
        (row.position, row.yaw, row.roll),
        (
            Position {
                z: 0,
                ..sentinel.position
            },
            123,
            456
        )
    );
    assert_eq!(terrain.source_predicted_position(), row.position);
}

#[test]
fn configured_summon_fatal_lifetime_and_no_target_tail_keep_source_order() {
    let (runtime, terrain) = fixture();
    let parent = target(10, 5, actor(16).position);
    let targets = [parent];
    let ctx = frame(&terrain, &targets, &[]);
    let mut row = actor(16);
    row.source_counter = 1;
    row.target = 0;
    row.pending_damage = 9000;
    row.pending_attacker = 11;
    let mut effects = CallbackEffects::default();
    step(&mut row, &ctx, &runtime, &mut effects).unwrap();
    assert_eq!(
        (row.life, row.action, row.target, row.route_remaining),
        (-1000, 231, 0, -3)
    );
    assert!(
        !effects.stage_mana_expiry,
        "expiry was tested before helper timer1 and its minus4 tail"
    );
    step(&mut row, &ctx, &runtime, &mut effects).unwrap();
    assert!(effects.stage_mana_expiry && !effects.stage_mana_mode13);
}

#[test]
fn configured_alliance_duration_word_is_unsigned_before_promotion() {
    let (runtime, terrain) = fixture();
    let parent = target(10, 5, actor(14).position);
    let targets = [parent];
    let ctx = frame(&terrain, &targets, &[]);
    let mut row = actor(14);
    row.target = 0;
    row.source_counter = 0;
    row.route_remaining = 33;
    row.route_duration = u16::MAX;
    step(&mut row, &ctx, &runtime, &mut CallbackEffects::default()).unwrap();
    assert_eq!((row.route_remaining, row.flags & 0x0600_0000), (32, 0));
}

#[test]
fn attack_contact_uses_live_subspell_damage_and_source_identity() {
    let (runtime, terrain) = fixture();
    let mut actor = actor(1);
    actor.source_id = 901;
    actor.subspell_index = 37;
    actor.action = SOURCE_ATTACK_ACTION;
    actor.phase = 4;
    actor.timer = 8;
    actor.source_animation = 16; // Source word2C is the actual header count.
    actor.animation_limit = 2; // Particle mode metadata is not that count.
    actor.route_duration = actor.yaw as u16;
    actor.target = 11;
    let targets = [target(11, 5, actor.position)];
    let frame = frame(&terrain, &targets, &[]);

    let callback = super::super::step(&mut actor, &frame, &runtime, &[]).unwrap();
    let contact = callback
        .notices
        .melee
        .expect("source melee phase emits contact");

    assert_eq!(contact.target_slot, 11);
    assert_eq!(contact.damage, 37);
    assert_eq!(contact.attacker_source_id, 901);
}
