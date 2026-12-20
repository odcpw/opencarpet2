use std::{cell::Cell, path::PathBuf};

use super::*;
use crate::goat::LiveWorldState;
use crate::{
    Tile,
    mc2_terrain::Mc2Terrain,
    native_world::NativeWorld,
    regression_state::{RegressionEntity, RegressionStateSequence},
};

struct MaterialBoundaryWorld {
    all_water: bool,
}

impl FlightWorld for MaterialBoundaryWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, position: Position) -> u32 {
        if self.all_water || position.x.to_be_bytes()[0] == 1 {
            1
        } else {
            4
        }
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

pub(super) struct OpenWorld;

impl FlightWorld for OpenWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        4
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

#[test]
fn authored_perception_and_speed_apply_only_to_the_bound_goat() {
    let mut family = GoatFamily::empty(&[], Position::default(), GoatBehaviorConfig::LEVEL_ONE);
    let mut players = Vec::new();
    for (i, (x, speed, radius, cadence)) in [
        (10_000, 21, 900, 3),
        (16_000, 40, 100, 3),
        (22_000, 30, 900, 4),
    ]
    .into_iter()
    .enumerate()
    {
        let slot = 10 + i as u16;
        let position = Position { x, y: 10_000, z: 0 };
        family
            .add_authored_goat(slot, slot, 3, position, 140)
            .unwrap();
        family
            .bind_authored_movement(slot, Some(speed), Some(radius), Some(cadence))
            .unwrap();
        players.push(GoatPlayerTarget {
            entity_index: 1 + i as u16,
            position: Position {
                y: 9_500,
                ..position
            },
            control_flags: 0,
        });
    }
    family.begin_source_turn(&players);
    for slot in 10..=12 {
        family.step_source_slot(slot, &OpenWorld, &players);
    }
    family.finish_source_turn();
    let observations: Vec<_> = family
        .goats()
        .iter()
        .map(|goat| (goat.position.y, goat.max_life, goat.target_entity_index))
        .collect();
    assert_eq!(
        observations,
        [
            (9_979, 140, Some(1)),
            (9_960, 140, None),
            (9_970, 140, None)
        ]
    );
}

struct FirstCrossingBlockedWorld {
    material_calls: Cell<u8>,
}

impl FlightWorld for FirstCrossingBlockedWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        let call = self.material_calls.get();
        self.material_calls.set(call.saturating_add(1));
        if call == 0 { 1 } else { 4 }
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

struct CaveBoundaryWorld;

impl FlightWorld for CaveBoundaryWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        Some(2_048)
    }

    fn material_mask(&self, _position: Position) -> u32 {
        4
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        8
    }
}

struct IntermediateMaterialProbeWorld {
    material_calls: Cell<u8>,
}

impl FlightWorld for IntermediateMaterialProbeWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        let call = self.material_calls.get();
        self.material_calls.set(call.saturating_add(1));
        // The first heading is clear at its final candidate but blocked
        // by the second 256-unit probe. Later retry headings are clear.
        if call == 1 { 1 } else { 4 }
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

struct IntermediateCeilingProbeWorld {
    ceiling_calls: Cell<u8>,
}

impl FlightWorld for IntermediateCeilingProbeWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        let call = self.ceiling_calls.get();
        self.ceiling_calls.set(call.saturating_add(1));
        // Keep the first candidate open, then close the intermediate
        // 256-unit sample; subsequent retry headings stay open.
        Some(if call == 1 { 1 } else { 2_048 })
    }

    fn material_mask(&self, _position: Position) -> u32 {
        4
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

struct SlopeWorld {
    raw_point_2: i16,
}

impl FlightWorld for SlopeWorld {
    fn ground_height(&self, position: Position) -> i16 {
        let tile = source_tile(position);
        if tile == (2, 0) {
            self.raw_point_2 * 32
        } else {
            0
        }
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        4
    }

    fn angle_flags(&self, _tile: Tile) -> u8 {
        0
    }
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../private/remc2/remc2-regression-test/memimages/regressions/level1",
    )
}

fn level_two_fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private")
        .join("generated/l2-debug3.fJ3PaM/level2")
}

pub(super) fn level_two_family() -> GoatFamily {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_root())
        .expect("qualified Level 2 owner package");
    let config = GoatBehaviorConfig::from_level_two_parameter_record(
        inspection
            .presentation()
            .entity_parameters
            .get(98)
            .expect("Level 2 Goat parameter row 98"),
    )
    .expect("exact Level 2 Goat parameter row 98");
    GoatFamily::from_level_two_entities(
        inspection.entities(),
        Position { x: 0, y: 0, z: 0 },
        config,
    )
    .expect("complete Level 2 Goat family")
}

fn assert_goat_matches(actual: &GoatState, expected: RegressionEntity<'_>, frame_index: usize) {
    assert_eq!(actual.entity_index, expected.entity_index(), "entity index");
    assert_eq!(actual.source_id, expected.source_id(), "source id");
    assert_eq!(
        actual.control_flags,
        expected.control_flags(),
        "control flags"
    );
    assert_eq!(actual.max_life, expected.max_life(), "max life");
    assert_eq!(actual.life, expected.life(), "life at frame {frame_index}");
    assert_eq!(
        actual.pending_damage,
        expected.pending_damage(),
        "pending damage"
    );
    assert_eq!(
        actual.pending_attacker,
        expected.pending_attacker(),
        "pending attacker"
    );
    assert_eq!(
        actual.kill_credit_entity,
        expected.kill_credit_entity(),
        "kill credit entity"
    );
    assert_eq!(
        actual.current_attacker,
        expected.current_attacker(),
        "current attacker"
    );
    assert_eq!(actual.rng, expected.rng(), "rng at frame {frame_index}");
    assert_eq!(actual.yaw, expected.yaw(), "yaw at frame {frame_index}");
    assert_eq!(actual.pitch, expected.pitch(), "pitch");
    assert_eq!(actual.roll, expected.roll(), "roll at frame {frame_index}");
    assert_eq!(
        actual.position,
        expected.position(),
        "position at frame {frame_index}"
    );
    assert_eq!(
        actual.collision_half_width,
        expected.collision_half_width(),
        "collision half width"
    );
    assert_eq!(
        actual.render_parameter_index,
        read_u16(expected.record_bytes(), 0x005a),
        "render parameter index"
    );
    assert_eq!(
        actual.animation_frame,
        expected.record_bytes()[0x005c].cast_signed(),
        "frozen selector animation frame"
    );
    assert_eq!(
        actual.action,
        expected.action(),
        "action at frame {frame_index}"
    );
    assert_eq!(
        actual.phase,
        expected.phase(),
        "phase at frame {frame_index}"
    );
    assert_eq!(
        actual.proximity_countdown,
        expected.proximity_countdown(),
        "proximity countdown at frame {frame_index}"
    );
    assert_eq!(
        actual.proximity_subcounter,
        expected.record_bytes()[0x003a].cast_signed(),
        "proximity subcounter at frame {frame_index}"
    );
    assert_eq!(actual.stage_var_1, expected.stage_var_1(), "StageVar1");
    assert_eq!(actual.stage_var_2, expected.stage_var_2(), "StageVar2");
    assert_eq!(
        actual.actual_speed,
        expected.actual_speed(),
        "speed at frame {frame_index}"
    );
    assert_eq!(
        actual.minimum_speed,
        expected.minimum_speed(),
        "minimum speed"
    );
    assert_eq!(
        actual.maximum_speed,
        expected.maximum_speed(),
        "maximum speed"
    );
    assert_eq!(actual.mana, expected.mana(), "mana");
    assert_eq!(
        actual.target_entity_index,
        expected.target_entity_index(),
        "target entity index"
    );
}

#[test]
fn exact_level_one_family_matches_all_twenty_preserved_frames() {
    let root = fixture_root();
    let state_bytes =
        std::fs::read(root.join("sequence-002285FF-00356038.bin")).expect("state sequence");
    let terrain_bytes =
        std::fs::read(root.join("sequence-002285FF-002DC4E0.bin")).expect("terrain sequence");
    let sequence = RegressionStateSequence::new(&state_bytes).expect("valid state sequence");
    assert_eq!(sequence.frame_count(), 20);

    let first = sequence.frame(0).expect("frame zero");
    let mut family = GoatFamily::from_records(
        LEVEL_ONE_GOAT_INDICES
            .into_iter()
            .map(|index| (index, first.entity(index).record_bytes())),
    )
    .expect("exact Goat family");

    for (actual, index) in family.goats().iter().zip(LEVEL_ONE_GOAT_INDICES) {
        assert_goat_matches(actual, first.entity(index), 0);
    }

    for frame_index in 1..sequence.frame_count() {
        let terrain =
            Mc2Terrain::from_regression_sequence(&terrain_bytes, frame_index - 1, false)
                .expect("terrain frame");
        family.step_patrol(&terrain);
        let expected = sequence.frame(frame_index).expect("captured state frame");
        for (actual, index) in family.goats().iter().zip(LEVEL_ONE_GOAT_INDICES) {
            assert_goat_matches(actual, expected.entity(index), frame_index);
        }
    }
}

#[test]
fn owner_package_reset_matches_preserved_frame_zero_for_all_goats() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let family = GoatFamily::from_entities(
        world.entities(),
        GOAT_STAGE_POINT,
        GoatBehaviorConfig::LEVEL_ONE,
    )
    .expect("package Goat family");

    let state_bytes = std::fs::read(fixture_root().join("sequence-002285FF-00356038.bin"))
        .expect("state sequence");
    let sequence = RegressionStateSequence::new(&state_bytes).expect("valid state sequence");
    let reset = sequence.frame(0).expect("preserved reset frame");

    for (actual, index) in family.goats().iter().zip(LEVEL_ONE_GOAT_INDICES) {
        assert_goat_matches(actual, reset.entity(index), 0);
    }
}

#[test]
fn native_session_replays_all_nineteen_preserved_goat_transitions() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let state_bytes = std::fs::read(fixture_root().join("sequence-002285FF-00356038.bin"))
        .expect("state sequence");
    let sequence = RegressionStateSequence::new(&state_bytes).expect("valid state sequence");
    let mut session = world.session();

    for frame_index in 0..sequence.frame_count() {
        if frame_index > 0 {
            session.step(crate::PlayerCommand::default());
        }
        let expected = sequence.frame(frame_index).expect("captured state frame");
        for (actual, index) in session
            .live_world
            .goats()
            .iter()
            .zip(LEVEL_ONE_GOAT_INDICES)
        {
            assert_goat_matches(actual, expected.entity(index), frame_index);
        }
    }
    assert_eq!(session.live_world.outer_tick(), 19);
}

#[test]
fn parser_rejects_non_goats_and_short_records() {
    assert!(GoatState::from_record(50, &[0; 167]).is_err());
    let mut record = [0_u8; 168];
    record[0x3f] = 5;
    record[0x40] = 2;
    assert!(GoatState::from_record(50, &record).is_err());
}

#[test]
fn tail_rng_and_sound_cadence_are_wrapping_and_deterministic() {
    assert_eq!(next_rng(4_306), 16_625);
    let seed = (0..=u16::MAX)
        .find(|seed| next_rng(*seed).is_multiple_of(77))
        .expect("a bleat seed exists");
    assert_eq!(next_rng(seed) % 77, 0);
}

#[test]
fn live_world_hash_reset_and_session_isolation_are_deterministic() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut first = LiveWorldState::from_entities(
        world.entities(),
        GOAT_STAGE_POINT,
        GoatBehaviorConfig::LEVEL_ONE,
    )
    .expect("first live world");
    let second = first.clone();
    let reset_rng = 0xad6e_67d9;
    let reset_v1_hash = first.hash_v1();
    let reset_v2_hash = first.hash_v2(reset_rng);
    let reset_v3_hash = first.hash_v3(reset_rng);
    assert_eq!(
        reset_v1_hash, 0xd85c_8aee_41a9_dc64,
        "legacy v1 byte stream remains pinned"
    );
    assert_eq!(
        reset_v2_hash, 0xc5f2_8129_5e04_4de5,
        "v2 composes the pinned v1 hash with reset global RNG"
    );
    let mut changed_depth = second.clone();
    changed_depth.goats.goats[0].collision_half_depth ^= 1;
    assert_eq!(changed_depth.hash_v1(), reset_v1_hash);
    assert_eq!(changed_depth.hash_v2(reset_rng), reset_v2_hash);
    assert_ne!(
        changed_depth.hash_v3(reset_rng),
        reset_v3_hash,
        "v3 distinguishes the Level 2 collision-depth extension without changing v1/v2"
    );
    assert_eq!(first, second, "live rows start byte-for-byte identical");
    assert_eq!(
        first.hash_v1(),
        reset_v1_hash,
        "legacy v1 excludes mission-owned global RNG"
    );
    assert_ne!(
        first.hash_v2(reset_rng.wrapping_add(1)),
        reset_v2_hash,
        "an RNG-only mutation must change v2 live_world_hash while every live row is identical"
    );

    first.step(world.terrain());
    assert_ne!(first.hash_v1(), reset_v1_hash);
    assert_ne!(first.hash_v2(reset_rng), reset_v2_hash);
    assert_ne!(first.hash_v3(reset_rng), reset_v3_hash);
    assert_eq!(second.hash_v1(), reset_v1_hash);
    assert_eq!(second.hash_v2(reset_rng), reset_v2_hash);
    assert_eq!(second.hash_v3(reset_rng), reset_v3_hash);

    first
        .reset(
            world.entities(),
            GOAT_STAGE_POINT,
            GoatBehaviorConfig::LEVEL_ONE,
        )
        .expect("reset live world");
    assert_eq!(first, second);
    assert_eq!(first.hash_v1(), reset_v1_hash);
    assert_eq!(first.hash_v2(reset_rng), reset_v2_hash);
    assert_eq!(first.hash_v3(reset_rng), reset_v3_hash);
}

#[test]
fn damage_prekill_phase_gated_removal_and_reclamation_follow_source_order() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut live = LiveWorldState::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat world");
    let reset = live.clone();

    assert!(live.inject_damage(50, 0, 1).is_err());
    assert!(live.inject_damage(50, 601, 0).is_err());
    live.inject_damage(50, 601, 7)
        .expect("qualified pending-damage injection");

    live.step(world.terrain());
    let goat = live
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 50)
        .unwrap();
    assert_eq!(goat.life, -1);
    assert_eq!(goat.action, 12);
    assert_eq!(goat.phase, 2);
    // sub_1BF90/sub_1C560 clear the owner word, retaining the payload.
    assert_eq!(goat.pending_damage, 601);
    assert_eq!(goat.pending_attacker, 0);
    assert_eq!(goat.current_attacker, 7);
    assert_eq!(goat.kill_credit_entity, 7);

    live.step(world.terrain());
    let goat = live
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 50)
        .unwrap();
    assert_eq!(goat.action, 13);
    assert_eq!(goat.phase, 3);

    while live
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 50)
        .unwrap()
        .phase
        < 8
    {
        let events = live.step(world.terrain());
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, GoatStepEvent::RemovalQueued { entity_index: 50 }))
        );
    }

    let removal = live.step(world.terrain());
    assert!(removal.contains(&GoatStepEvent::ManaConverted {
        entity_index: 50,
        mana: 300,
    }));
    assert!(removal.contains(&GoatStepEvent::ExtraManaSphereRequested { entity_index: 50 }));
    assert!(removal.contains(&GoatStepEvent::RemovalQueued { entity_index: 50 }));
    let goat = live
        .goats()
        .iter()
        .find(|goat| goat.entity_index == 50)
        .unwrap();
    assert!(goat.active);
    assert_eq!(goat.action, 13);
    assert_eq!(goat.phase, 9);
    assert_ne!(goat.control_flags & 0x0000_0400, 0);

    let reclaim = live.step(world.terrain());
    assert!(reclaim.contains(&GoatStepEvent::Reclaimed { entity_index: 50 }));
    assert!(
        !live
            .goats()
            .iter()
            .find(|goat| goat.entity_index == 50)
            .unwrap()
            .active
    );
    assert!(live.inject_damage(50, 1, 7).is_err());

    live.reset(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("reset live world");
    assert_eq!(live, reset);
}

#[test]
fn acquisition_boundary_uses_countdown_phase_range_angle_and_nearest_player() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let base = LiveWorldState::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat world");

    let configured = |mut live: LiveWorldState| {
        let goat = &mut live.goats.goats[0];
        goat.position = Position {
            x: 20_000,
            y: 20_000,
            z: world.ground_height(Position {
                x: 20_000,
                y: 20_000,
                z: 0,
            }),
        };
        goat.yaw = 0;
        goat.roll = 0;
        goat.actual_speed = 0;
        goat.phase = 32;
        goat.proximity_countdown = 2;
        goat.action = 15;
        goat.stage_var_2 = 2;
        goat.target_entity_index = None;
        live
    };

    let mut positive = configured(base.clone());
    let events = positive.step_with_players(
        world.terrain(),
        &[
            GoatPlayerTarget {
                entity_index: 7,
                position: Position {
                    x: 20_000,
                    y: 18_900,
                    z: 0,
                },
                control_flags: 0,
            },
            GoatPlayerTarget {
                entity_index: 8,
                position: Position {
                    x: 20_000,
                    y: 19_500,
                    z: 0,
                },
                control_flags: 0,
            },
        ],
    );
    let goat = &positive.goats()[0];
    assert_eq!(goat.target_entity_index, Some(8));
    assert_eq!(goat.stage_var_2, 10);
    assert_eq!(goat.action, 14);
    assert_eq!(goat.actual_speed, 54);
    assert_eq!(goat.phase, 33);
    assert!(events.contains(&GoatStepEvent::EngagementBoundaryReached {
        entity_index: 50,
        target_entity_index: 8,
    }));

    for (name, mutate, player) in [
        (
            "phase",
            0_u8,
            GoatPlayerTarget {
                entity_index: 7,
                position: Position {
                    x: 20_000,
                    y: 19_000,
                    z: 0,
                },
                control_flags: 0,
            },
        ),
        (
            "range",
            1_u8,
            GoatPlayerTarget {
                entity_index: 7,
                position: Position {
                    x: 20_000,
                    y: 18_463,
                    z: 0,
                },
                control_flags: 0,
            },
        ),
        (
            "eligibility",
            1_u8,
            GoatPlayerTarget {
                entity_index: 7,
                position: Position {
                    x: 20_000,
                    y: 19_000,
                    z: 0,
                },
                control_flags: 0x20,
            },
        ),
    ] {
        let mut rejected = configured(base.clone());
        if mutate == 0 {
            rejected.goats.goats[0].phase = 31;
        }
        rejected.step_with_players(world.terrain(), &[player]);
        assert_eq!(
            rejected.goats()[0].target_entity_index,
            None,
            "{name} rejection"
        );
        assert_eq!(rejected.goats()[0].action, 15, "{name} action");
    }
}

#[test]
fn vigilant_policy_runs_only_in_the_ordinary_patrol_phase_and_rejects_stale_targets() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut vigilant_config = GoatBehaviorConfig::LEVEL_ONE;
    vigilant_config.perception_cadence = 1;
    vigilant_config.perception_radius = u16::MAX;
    vigilant_config.perception_half_angle = 1_025;
    vigilant_config.behavior_flags |= 0x10;
    let owner_player = &world.entities()[152];
    let player = GoatPlayerTarget {
        entity_index: owner_player.index,
        position: owner_player.position,
        control_flags: owner_player.control_flags,
    };

    let family =
        GoatFamily::from_entities(world.entities(), world.goat_stage_point(), vigilant_config)
            .expect("real owner Goat family with vigilant compiled policy");
    let mut acquired = family.clone();
    let events = acquired.step_with_players(world.terrain(), &[player]);
    let engaged = events
        .iter()
        .filter_map(|event| match event {
            GoatStepEvent::EngagementBoundaryReached { entity_index, .. } => Some(*entity_index),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!engaged.is_empty());
    for entity_index in &engaged {
        let goat = acquired
            .goats()
            .iter()
            .find(|goat| goat.entity_index == *entity_index)
            .unwrap();
        assert_eq!(goat.action, 14);
        assert_eq!(goat.stage_var_2, 10);
        assert_eq!(goat.target_entity_index, Some(player.entity_index));
    }

    let mut wrong_dispatch_phase = family;
    for goat in &mut wrong_dispatch_phase.goats {
        if goat.action == GOAT_PATROL_ACTION {
            goat.stage_var_2 = GOAT_PATROL_STAGE_MODE.wrapping_add(1);
        }
    }
    let events = wrong_dispatch_phase.step_with_players(world.terrain(), &[player]);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, GoatStepEvent::EngagementBoundaryReached { .. }))
    );

    // sub_1C980 rejects the hide bit, not the perception-only 0x20 bit.
    let mut perception_hidden = acquired.clone();
    perception_hidden.step_with_players(
        world.terrain(),
        &[GoatPlayerTarget {
            control_flags: 0x20,
            ..player
        }],
    );
    for entity_index in &engaged {
        assert_eq!(
            perception_hidden
                .goats
                .iter()
                .find(|goat| goat.entity_index == *entity_index)
                .unwrap()
                .action,
            14,
        );
    }
    for rejected_flags in [0x0000_0400] {
        let mut following_pass = acquired.clone();
        following_pass.step_with_players(
            world.terrain(),
            &[GoatPlayerTarget {
                control_flags: rejected_flags,
                ..player
            }],
        );
        for entity_index in &engaged {
            let goat = following_pass
                .goats()
                .iter()
                .find(|goat| goat.entity_index == *entity_index)
                .unwrap();
            assert_eq!(goat.action, 9, "ineligible target must leave retaliation");
        }
    }

    let mut moved_player = acquired.clone();
    let index = moved_player
        .goats
        .iter()
        .position(|goat| goat.entity_index == engaged[0])
        .unwrap();
    moved_player.config.perception_cadence = 1;
    moved_player.config.perception_radius = 1_024;
    moved_player.goats[index].phase = 0;
    moved_player.goats[index].actual_speed = 0;
    let current_player = GoatPlayerTarget {
        position: moved_player.goats[index].position,
        ..player
    };
    moved_player.step_source_slot(engaged[0], world.terrain(), &[current_player]);
    assert_eq!(
        moved_player.goats[index].action, 14,
        "retaliation reads the current player position"
    );

    let mut missing_target = acquired;
    missing_target.step_with_players(world.terrain(), &[]);
    for entity_index in engaged {
        let goat = missing_target
            .goats()
            .iter()
            .find(|goat| goat.entity_index == entity_index)
            .unwrap();
        assert_eq!(goat.action, 9, "stale target must leave retaliation");
    }
}

#[test]
fn zero_proximity_countdown_rearms_from_local_player_before_perception() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let base = LiveWorldState::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat world");

    let configured = |mut live: LiveWorldState| {
        let goat = &mut live.goats.goats[0];
        goat.position = Position {
            x: 65_000,
            y: 1_000,
            z: 0,
        };
        goat.proximity_countdown = 0;
        goat.proximity_subcounter = 0;
        goat.phase = 1;
        live
    };
    let near = GoatPlayerTarget {
        entity_index: 152,
        position: Position {
            x: 500,
            y: 1_000,
            z: 0,
        },
        control_flags: 0,
    };

    let mut rearmed = configured(base.clone());
    rearmed.step_with_players(world.terrain(), &[near]);
    assert_eq!(rearmed.goats()[0].proximity_countdown, 16);

    let mut delayed = configured(base.clone());
    delayed.goats.goats[0].proximity_subcounter = 2;
    delayed.step_with_players(world.terrain(), &[near]);
    assert_eq!(delayed.goats()[0].proximity_countdown, 0);
    assert_eq!(delayed.goats()[0].proximity_subcounter, 1);

    let mut suppressed = configured(base);
    suppressed.goats.goats[0].control_flags |= 1;
    suppressed.step_with_players(world.terrain(), &[near]);
    assert_eq!(suppressed.goats()[0].proximity_countdown, 0);
}

#[test]
fn row_98_material_mask_and_slope_threshold_are_exact() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    assert_eq!(world.goat_config().allowed_material_mask, 0xfff0_80fe);
    assert_eq!(world.goat_config().terrain_threshold, 20);

    let probe = Position {
        x: 1 << 8,
        y: 0,
        z: 0,
    };
    assert_eq!(
        terrain_slope_measure(probe, &SlopeWorld { raw_point_2: 19 }),
        19
    );
    assert_eq!(
        terrain_slope_measure(probe, &SlopeWorld { raw_point_2: 20 }),
        20
    );
}

#[test]
fn generic_goat_mover_rejects_water_and_uses_opposite_fallback() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");
    let goat = &mut family.goats[0];
    goat.position = Position {
        x: 250,
        y: 32_768,
        z: 0,
    };
    goat.yaw = 512;
    goat.roll = 1_536;
    goat.actual_speed = 54;
    goat.control_flags &= !0x0004_0000;

    family.move_patrol(0, &MaterialBoundaryWorld { all_water: false });
    let goat = &family.goats[0];
    assert_eq!(goat.position.x, 196);
    assert_eq!(goat.position.y, 32_768);
    assert_eq!(goat.yaw, 1_536);
    assert_eq!(goat.life, 600);
    assert_ne!(goat.control_flags & 0x0004_0000, 0);
    assert_eq!(
        MaterialBoundaryWorld { all_water: false }.material_mask(goat.position),
        4
    );
}

#[test]
fn generic_goat_mover_kills_when_all_four_headings_are_blocked() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");
    let goat = &mut family.goats[0];
    goat.position = Position {
        x: 250,
        y: 32_768,
        z: 0,
    };
    goat.yaw = 512;
    goat.actual_speed = 54;

    family.move_patrol(0, &MaterialBoundaryWorld { all_water: true });
    let goat = &family.goats[0];
    assert_eq!(
        goat.position,
        Position {
            x: 250,
            y: 32_768,
            z: 0,
        }
    );
    assert_eq!(goat.yaw, 1_536);
    assert_eq!(goat.life, -1);
    assert_ne!(goat.control_flags & 0x0004_0000, 0);
}

#[test]
fn action_15_hit_enters_action_14_and_retaliation_consumes_accumulated_damage() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");
    let player = GoatPlayerTarget {
        entity_index: 152,
        position: Position {
            x: family.goats[0].position.x,
            y: family.goats[0].position.y.wrapping_sub(100),
            z: family.goats[0].position.z,
        },
        control_flags: 0,
    };

    family.inject_damage(50, 100, 152).expect("first area hit");
    family.step_with_players(world.terrain(), &[player]);
    let goat = &family.goats[0];
    assert_eq!(goat.life, 500);
    assert_eq!(goat.action, 14);
    assert_eq!(goat.stage_var_2, 10);
    assert_eq!(goat.target_entity_index, Some(152));
    assert_eq!(goat.phase, 2);
    assert_eq!(goat.actual_speed, goat.minimum_speed);

    family
        .inject_damage(50, 200, 152)
        .expect("first pending retaliation hit");
    family
        .inject_damage(50, 301, 152)
        .expect("second pending retaliation hit");
    assert_eq!(family.goats[0].pending_damage, 501);
    family.step_with_players(world.terrain(), &[player]);
    let goat = &family.goats[0];
    assert_eq!(goat.life, -1);
    assert_eq!(goat.action, 12);
    assert_eq!(goat.phase, 3);
    // sub_1BF90/sub_1C560 clear the owner word, retaining the payload.
    assert_eq!(goat.pending_damage, 501);
    assert_eq!(goat.pending_attacker, 0);
    assert_eq!(goat.kill_credit_entity, 152);
    assert_eq!(goat.actual_speed, goat.maximum_speed);
}

#[test]
fn action14_ordinary_and_direct_hit_share_the_modulo43_tail() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");
    let goat_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 50)
        .expect("Level 1 Goat slot 50");
    let goat_position = family.goats[goat_index].position;
    let player = GoatPlayerTarget {
        entity_index: 152,
        position: goat_position,
        control_flags: 0,
    };

    // Every action-14 visit calls HitGoat_1F530. A modulo-77-only
    // seed must not sound, and retained retaliation preserves speed.
    family.goats[goat_index].action = 14;
    family.goats[goat_index].target_entity_index = Some(152);
    family.goats[goat_index].phase = 1;
    family.goats[goat_index].rng = 129;
    family.goats[goat_index].actual_speed = 0;
    let ordinary_events = family.step_source_slot(50, world.terrain(), &[player]);
    assert_eq!(family.goats[goat_index].action, 14);
    assert_eq!(family.goats[goat_index].rng, next_rng(129));
    assert_eq!(family.goats[goat_index].actual_speed, 0);
    assert!(!ordinary_events.iter().any(|event| matches!(
        event,
        GoatStepEvent::Bleat {
            entity_index: 50,
            sound_id: 46,
            action: 14,
            ..
        }
    )));

    // The ordinary visit also sounds for a modulo-43 seed.
    family.goats[goat_index].phase = 1;
    family.goats[goat_index].rng = 62;
    let ordinary_events = family.step_source_slot(50, world.terrain(), &[player]);
    assert!(ordinary_events.iter().any(|event| matches!(
        event,
        GoatStepEvent::Bleat {
            entity_index: 50,
            sound_id: 46,
            action: 14,
            ..
        }
    )));

    // Direct damage takes the same wrapper, including its RNG draw.
    family.goats[goat_index].action = 14;
    family.goats[goat_index].target_entity_index = Some(152);
    family.goats[goat_index].phase = 1;
    family.goats[goat_index].rng = 62;
    family.goats[goat_index].actual_speed = family.goats[goat_index].minimum_speed;
    family
        .inject_damage(50, 1, 152)
        .expect("direct action-14 hit");
    let hit_events = family.step_source_slot(50, world.terrain(), &[player]);
    assert_eq!(family.goats[goat_index].action, 14);
    assert_eq!(family.goats[goat_index].rng, next_rng(62));
    assert!(hit_events.iter().any(|event| matches!(
        event,
        GoatStepEvent::Bleat {
            entity_index: 50,
            sound_id: 46,
            action: 14,
            ..
        }
    )));

    family.goats[goat_index].action = 14;
    family.goats[goat_index].life = 1;
    family.goats[goat_index].phase = 1;
    family.goats[goat_index].rng = 62;
    family
        .inject_damage(50, 2, 152)
        .expect("lethal direct action-14 hit");
    let lethal_events = family.step_source_slot(50, world.terrain(), &[player]);
    assert_eq!(family.goats[goat_index].action, 12);
    assert_eq!(family.goats[goat_index].rng, next_rng(62));
    assert!(lethal_events.iter().any(|event| matches!(
        event,
        GoatStepEvent::Bleat {
            entity_index: 50,
            sound_id: 46,
            action: 12,
            ..
        }
    )));
}

#[test]
fn action_9_reacquires_on_cadence_and_damage_interrupts_immediately() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");
    let player = GoatPlayerTarget {
        entity_index: 152,
        position: Position {
            x: family.goats[0].position.x,
            y: family.goats[0].position.y.wrapping_sub(100),
            z: family.goats[0].position.z,
        },
        control_flags: 0,
    };

    {
        let goat = &mut family.goats[0];
        goat.action = 9;
        goat.stage_var_2 = 10;
        goat.phase = 32;
        goat.proximity_countdown = 2;
        goat.yaw = 0;
        goat.roll = 0;
        goat.actual_speed = 0;
        goat.target_entity_index = None;
    }
    let events = family.step_with_players(world.terrain(), &[player]);
    let goat = &family.goats[0];
    assert_eq!(goat.action, 14);
    assert_eq!(goat.target_entity_index, Some(152));
    assert_eq!(goat.actual_speed, goat.minimum_speed);
    assert!(events.contains(&GoatStepEvent::EngagementBoundaryReached {
        entity_index: 50,
        target_entity_index: 152,
    }));

    {
        let goat = &mut family.goats[0];
        goat.action = 9;
        goat.phase = 33;
        goat.target_entity_index = None;
    }
    family
        .inject_damage(50, 100, 152)
        .expect("action-9 pending hit");
    family.step_with_players(world.terrain(), &[player]);
    let goat = &family.goats[0];
    assert_eq!(goat.life, 500);
    assert_eq!(goat.action, 14);
    assert_eq!(goat.target_entity_index, Some(152));
    assert_eq!(goat.actual_speed, goat.minimum_speed);
    // sub_1BF90/sub_1C560 clear the owner word, retaining the payload.
    assert_eq!(goat.pending_damage, 100);
    assert_eq!(goat.pending_attacker, 0);
}

#[test]
fn owner_map_live_goats_never_commit_to_disallowed_materials() {
    let private_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("qualified Level 1 owner package");
    let mut family = GoatFamily::from_entities(
        world.entities(),
        world.goat_stage_point(),
        world.goat_config(),
    )
    .expect("live Goat family");

    for tick in 0..10_000 {
        family.step_patrol(world.terrain());
        for goat in family.goats().iter().filter(|goat| goat.active) {
            assert_eq!(
                !world.goat_config().allowed_material_mask & world.material_mask(goat.position),
                0,
                "Goat {} entered a disallowed material at tick {tick}",
                goat.entity_index
            );
        }
    }
}

#[test]
fn level_two_reset_has_action11_only_at_source_slots_39_and_71() {
    let row98 = [
        0x27, 0x00, 0x2d, 0x00, 0x05, 0x00, 0x16, 0x00, 0x05, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0xff, 0x14, 0x00, 0x00, 0x02, 0xfe, 0x80, 0xf0, 0xff, 0x00, 0x09, 0x20, 0x00, 0x00, 0x06,
        0x55, 0x03, 0x09, 0x00,
    ];
    assert_eq!(
        GoatBehaviorConfig::from_level_two_parameter_record(&row98)
            .expect("exact Goat parameter row 98"),
        GoatBehaviorConfig::LEVEL_TWO
    );
    let inspection = NativeWorld::inspect_level2(level_two_fixture_root())
        .expect("qualified Level 2 owner package");
    let action11_slots: Vec<_> = inspection
        .entities()
        .iter()
        .filter(|entity| {
            entity.class == GOAT_CLASS && entity.model == GOAT_MODEL && entity.action == 11
        })
        .map(|entity| entity.index)
        .collect();
    assert_eq!(action11_slots, [39, 71]);
    assert_eq!(LEVEL_TWO_GOAT_INDICES.len(), 36);
    assert_eq!(LEVEL_TWO_GOAT_INDICES[0], 39);
    assert_eq!(LEVEL_TWO_GOAT_INDICES[35], 74);

    let config = GoatBehaviorConfig::from_level_two_parameter_record(
        inspection
            .presentation()
            .entity_parameters
            .get(98)
            .expect("Level 2 Goat parameter row 98"),
    )
    .expect("exact Level 2 Goat parameter row 98");
    assert_eq!(config, GoatBehaviorConfig::LEVEL_TWO);
    for slot in action11_slots {
        let goat = inspection
            .entities()
            .get(usize::from(slot))
            .expect("action-11 source slot");
        assert_eq!(goat.parameter_relation, Some(98));
        assert_eq!(
            read_u16(goat.record_bytes(), 0x0036),
            66,
            "reset action-11 partner relation"
        );
        assert_eq!(
            inspection.entities()[66].action,
            9,
            "action-11 partner is the authored action-9 Goat at slot 66"
        );
    }
}

#[test]
fn action11_no_relation_is_no_call_damage_guard_but_rng_and_phase_still_advance() {
    let mut family = level_two_family();
    let goat = family
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 39)
        .expect("reset action-11 Goat");
    let seed = (0..=u16::MAX)
        .find(|seed| next_rng(*seed).is_multiple_of(77))
        .expect("an action-11 bleat seed exists");
    goat.action = 11;
    goat.partner_entity_index = None;
    goat.pending_damage = 100;
    goat.pending_attacker = 7;
    goat.rng = seed;
    goat.phase = 0;
    let life = goat.life;

    let events = family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);
    let goat = family
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("action-11 Goat");
    assert_eq!(goat.life, life, "source returns before pending damage");
    assert_eq!(goat.pending_damage, 100);
    assert_eq!(goat.pending_attacker, 7);
    assert_eq!(goat.action, 9);
    assert_eq!(goat.phase, 1);
    assert_eq!(goat.rng, next_rng(seed));
    assert!(matches!(
        events.as_slice(),
        [GoatStepEvent::Bleat {
            entity_index: 39,
            sound_id: 46,
            action: 9,
            ..
        }]
    ));
}

#[test]
fn action11_partner_actions_preserve_source_transition_and_speed_order() {
    let world = MaterialBoundaryWorld { all_water: false };
    for (partner_action, expected_action, expected_relation, expected_target, min_speed) in [
        (8, 11, Some(40), None, false),
        (9, 11, Some(40), None, false),
        (10, 10, None, Some(152), false),
        (11, 11, Some(41), None, false),
        (14, 14, None, Some(152), true),
        (12, 9, None, None, false),
    ] {
        let mut family = level_two_family();
        let primary_index = family
            .goats
            .iter()
            .position(|goat| goat.entity_index == 39)
            .expect("primary action-11 Goat");
        let partner_index = family
            .goats
            .iter()
            .position(|goat| goat.entity_index == 40)
            .expect("partner Goat");
        let next_index = family
            .goats
            .iter()
            .position(|goat| goat.entity_index == 41)
            .expect("action-11 chain target");
        family.goats[primary_index].action = 11;
        family.goats[primary_index].phase = 0;
        family.goats[primary_index].partner_entity_index = Some(40);
        family.goats[primary_index].position = Position {
            x: 1_000,
            y: 1_000,
            z: 0,
        };
        family.goats[primary_index].actual_speed = 3;
        family.goats[primary_index].target_entity_index = None;
        family.goats[partner_index].action = partner_action;
        family.goats[partner_index].position = Position {
            x: 10_000,
            y: 1_000,
            z: 0,
        };
        family.goats[partner_index].maximum_speed = 17;
        family.goats[partner_index].actual_speed = 23;
        family.goats[partner_index].target_entity_index = Some(152);
        family.goats[partner_index].partner_entity_index = (partner_action == 11).then_some(41);
        family.goats[next_index].position = Position {
            x: 10_000,
            y: 10_000,
            z: 0,
        };

        family.step_source_slot(39, &world, &[]);
        let primary = &family.goats[primary_index];
        assert_eq!(
            primary.action, expected_action,
            "partner action {partner_action}"
        );
        assert_eq!(
            primary.partner_entity_index, expected_relation,
            "partner relation for action {partner_action}"
        );
        assert_eq!(
            primary.target_entity_index, expected_target,
            "partner target for action {partner_action}"
        );
        if partner_action == 8 || partner_action == 9 || partner_action == 11 {
            assert_eq!(
                primary.actual_speed, 40,
                "partner speed for action {partner_action}"
            );
        }
        if min_speed {
            assert_eq!(primary.actual_speed, primary.minimum_speed);
        }
    }
}

#[test]
fn action11_action11_partner_uses_null_sentinel_for_missing_chain() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let partner_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("partner Goat");
    family.goats[primary_index].action = 11;
    family.goats[primary_index].phase = 0;
    family.goats[primary_index].partner_entity_index = Some(40);
    family.goats[primary_index].position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    family.goats[primary_index].actual_speed = 3;
    family.goats[partner_index].action = 11;
    family.goats[partner_index].partner_entity_index = None;
    family.goats[partner_index].maximum_speed = 17;
    family.goats[partner_index].actual_speed = 23;
    family.goats[partner_index].position = Position {
        x: 10_000,
        y: 11_000,
        z: 0,
    };

    family.step_source_slot(39, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 11);
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.actual_speed, 40);
    assert_eq!(
        primary.roll,
        i16::try_from(heading_for_positions(primary.position, Position::default()))
            .expect("11-bit null-sentinel heading fits i16")
    );
}

#[test]
fn action11_invalid_partner_damage_retaliates_against_a_live_non_player_source() {
    let mut family = level_two_family();
    let primary = family
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(999);
    primary.pending_damage = 100;
    primary.pending_attacker = 7;
    let events = family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);
    let primary = family
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    assert_eq!(primary.life, 500);
    assert_eq!(primary.current_attacker, 7);
    // sub_1BF90/sub_1C560 clear the owner word, retaining the payload.
    assert_eq!(primary.pending_damage, 100);
    assert_eq!(primary.pending_attacker, 0);
    // A non-zero but invalid relation still takes the damage branch. The
    // source row-98 behavior flag preserves the player-engagement bit,
    // so `sub_1C560(a2=8)` selects action 14 before the wrapper tail.
    assert_eq!(primary.action, 14);
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.phase, 1);
    assert!(events.is_empty(), "no sound chosen by this seed");

    let rng_after_transition = primary.rng;
    family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);
    let primary = family
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("primary retaliating Goat");
    // Source slot 7 is a live class-10 row: sub_1C980 accepts a live
    // non-player target and does not require the player-target slice.
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(7));
    assert_eq!(primary.phase, 2);
    assert_eq!(primary.rng, next_rng(rng_after_transition));
}

#[test]
fn action11_global_partner_row_is_valid_and_mutated_on_hit() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let primary = &mut family.goats[primary_index];
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(80);
    primary.pending_damage = 1;
    primary.pending_attacker = 7;
    primary.current_attacker = 0;
    family.set_child_link_for(39, None);

    let partner = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    partner.class = GOAT_CLASS;
    partner.model = GOAT_MODEL;
    partner.active = true;
    partner.control_flags = 0;
    partner.life = 10_000;
    partner.action = 9;
    partner.behavior_flags = GoatBehaviorConfig::LEVEL_TWO.behavior_flags;
    partner.partner_entity_index = Some(66);
    partner.target_entity_index = None;

    family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);

    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(7));
    let partner = family
        .source_entities
        .iter()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    assert_eq!(partner.action, 14);
    assert_eq!(partner.target_entity_index, Some(7));
    assert_eq!(partner.partner_entity_index, None);
}

#[test]
fn action11_global_partner_row_uses_its_own_retaliation_flag_on_hit() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let primary = &mut family.goats[primary_index];
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(80);
    primary.pending_damage = 1;
    primary.pending_attacker = 7;
    primary.current_attacker = 0;
    family.set_child_link_for(39, None);

    let partner = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    partner.class = GOAT_CLASS;
    partner.model = GOAT_MODEL;
    partner.active = true;
    partner.control_flags = 0;
    partner.life = 10_000;
    partner.action = 9;
    partner.behavior_flags = 0;
    partner.partner_entity_index = Some(66);
    partner.target_entity_index = None;

    family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);

    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(7));
    assert_eq!(primary.partner_entity_index, None);
    let partner = family
        .source_entities
        .iter()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    assert_eq!(partner.action, 10);
    assert_eq!(partner.target_entity_index, Some(7));
    assert_eq!(partner.partner_entity_index, None);
}

#[test]
fn action11_global_partner_row_uses_source_action_and_target() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let primary = &mut family.goats[primary_index];
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(80);
    primary.pending_damage = 0;
    primary.pending_attacker = 0;
    primary.target_entity_index = None;
    family.set_child_link_for(39, None);

    let partner = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    partner.class = GOAT_CLASS;
    partner.model = GOAT_MODEL;
    partner.active = true;
    partner.control_flags = 0;
    partner.life = 10_000;
    partner.action = 10;
    partner.target_entity_index = Some(152);

    family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);

    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 10);
    assert_eq!(primary.target_entity_index, Some(152));
    assert_eq!(primary.partner_entity_index, None);
}

#[test]
fn action11_global_partner_row_rejects_wrong_class_without_typed_fallback() {
    let mut family = level_two_family();
    let primary = family
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    primary.action = 11;
    primary.phase = 0;
    primary.partner_entity_index = Some(80);
    primary.pending_damage = 0;
    primary.pending_attacker = 0;
    family.set_child_link_for(39, None);

    let partner = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global partner source row");
    partner.class = GOAT_CLASS.wrapping_add(1);
    partner.model = GOAT_MODEL;
    partner.active = true;
    partner.life = 10_000;
    partner.action = 10;
    partner.target_entity_index = Some(152);

    family.step_source_slot(39, &MaterialBoundaryWorld { all_water: false }, &[]);

    let primary = family
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    assert_eq!(primary.action, 9);
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.target_entity_index, None);
}

#[test]
fn action11_damage_transitions_update_partner_before_wrapper_tail() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut hit = level_two_family();
    {
        let primary = hit
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == 39)
            .expect("primary action-11 Goat");
        primary.action = 11;
        primary.partner_entity_index = Some(40);
        primary.phase = 0;
    }
    hit.inject_damage(39, 100, 152)
        .expect("nonlethal action-11 hit");
    hit.step_source_slot(39, &world, &[]);
    let primary = hit
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .unwrap();
    let partner = hit
        .goats
        .iter()
        .find(|goat| goat.entity_index == 40)
        .unwrap();
    assert_eq!(primary.life, 500);
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(152));
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(partner.action, 14);
    assert_eq!(partner.target_entity_index, Some(152));
    assert_eq!(partner.partner_entity_index, None);

    let mut dead = level_two_family();
    {
        let primary = dead
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == 39)
            .expect("primary action-11 Goat");
        primary.action = 11;
        primary.partner_entity_index = Some(40);
        primary.phase = 0;
    }
    // The source kill check is strict (`life < 0`), so 601 damage is the
    // first lethal value for the reset life 600 row.
    dead.inject_damage(39, 601, 152)
        .expect("lethal action-11 hit");
    dead.step_source_slot(39, &world, &[]);
    let primary = dead
        .goats
        .iter()
        .find(|goat| goat.entity_index == 39)
        .unwrap();
    let partner = dead
        .goats
        .iter()
        .find(|goat| goat.entity_index == 40)
        .unwrap();
    assert_eq!(primary.life, -1);
    assert_eq!(primary.action, 12);
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(partner.action, 14);
    assert_eq!(partner.target_entity_index, Some(152));
    assert_eq!(partner.partner_entity_index, None);
}

#[test]
fn action11_nonlethal_hit_uses_partner_66_and_exact_terrain_settle() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let partner_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 66)
        .expect("authored action-9 partner Goat");
    let primary_position = family.goats[primary_index].position;
    let partner_life = family.goats[partner_index].life;
    family.goats[primary_index].action = 11;
    family.goats[primary_index].phase = 0;
    family.goats[primary_index].partner_entity_index = Some(66);
    family.goats[primary_index].position.z = 300;
    family
        .inject_damage(39, 100, 152)
        .expect("nonlethal action-11 hit");

    family.step_source_slot(39, &world, &[]);

    let primary = &family.goats[primary_index];
    assert_eq!(primary.life, 500);
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(152));
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.position.x, primary_position.x);
    assert_eq!(primary.position.y, primary_position.y);
    assert_eq!(primary.position.z, 44);
    // sub_1BF90/sub_1C560 clear the owner word, retaining the payload.
    assert_eq!(primary.pending_damage, 100);
    assert_eq!(primary.pending_attacker, 0);

    let partner = &family.goats[partner_index];
    assert_eq!(partner.life, partner_life);
    assert_eq!(partner.action, 14);
    assert_eq!(partner.target_entity_index, Some(152));
    assert_eq!(partner.partner_entity_index, None);
}

#[test]
fn action10_missing_target_moves_and_falls_back_to_action9() {
    let world = OpenWorld;
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary Goat");
    family.goats[primary_index].action = 10;
    family.goats[primary_index].phase = 1;
    family.goats[primary_index].position = Position {
        x: 255,
        y: 1_000,
        z: 0,
    };
    family.goats[primary_index].yaw = 512;
    family.goats[primary_index].actual_speed = 1;
    family.goats[primary_index].target_entity_index = None;
    family.goats[primary_index].partner_entity_index = None;
    let rng = family.goats[primary_index].rng;

    let events = family.step_source_slot(39, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 9);
    assert_eq!(primary.target_entity_index, None);
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.actual_speed, primary.maximum_speed);
    assert_eq!(source_tile(primary.position).0, 1);
    assert_eq!(primary.rng, next_rng(rng));
    assert_eq!(primary.phase, 2);
    assert!(events.is_empty(), "the modulo-43 seed emits no bleat");
}

#[test]
fn action9_peer_fallback_requires_proximity_and_uses_unpaired_peer() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("primary action-9 Goat");
    for goat in &mut family.goats {
        if !matches!(goat.entity_index, 40 | 41 | 42) {
            goat.position = Position {
                x: 30_000,
                y: 30_000,
                z: 0,
            };
            goat.partner_entity_index = Some(66);
        }
    }
    family.goats[primary_index].action = 9;
    family.goats[primary_index].phase = 0;
    family.goats[primary_index].position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    family.goats[primary_index].yaw = 0;
    family.goats[primary_index].actual_speed = 0;
    family.goats[primary_index].proximity_countdown = 1;
    family.goats[primary_index].target_entity_index = None;
    family.goats[primary_index].partner_entity_index = None;
    family
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 41)
        .expect("nearest unpaired peer")
        .position = Position {
        x: 10_000,
        y: 9_400,
        z: 0,
    };
    let paired = family
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 42)
        .expect("paired peer");
    paired.position = Position {
        x: 10_000,
        y: 9_300,
        z: 0,
    };
    paired.partner_entity_index = Some(66);

    family.step_source_slot(40, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.action, 11);
    assert_eq!(primary.partner_entity_index, Some(41));
    assert_eq!(primary.target_entity_index, None);

    let mut gated = level_two_family();
    let gated_index = gated
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("gated action-9 Goat");
    for goat in &mut gated.goats {
        if !matches!(goat.entity_index, 40 | 41) {
            goat.position = Position {
                x: 30_000,
                y: 30_000,
                z: 0,
            };
            goat.partner_entity_index = Some(66);
        }
    }
    gated.goats[gated_index].action = 9;
    gated.goats[gated_index].phase = 0;
    gated.goats[gated_index].position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    gated.goats[gated_index].yaw = 0;
    gated.goats[gated_index].actual_speed = 0;
    gated.goats[gated_index].proximity_countdown = 0;
    gated.goats[gated_index].partner_entity_index = None;
    gated
        .goats
        .iter_mut()
        .find(|goat| goat.entity_index == 41)
        .expect("gated peer")
        .position = Position {
        x: 10_000,
        y: 9_400,
        z: 0,
    };
    gated.step_source_slot(40, &world, &[]);
    let gated_primary = &gated.goats[gated_index];
    assert_eq!(gated_primary.action, 9);
    assert_eq!(gated_primary.partner_entity_index, None);
}

#[test]
fn action10_child_chain_uses_sub_1c980_tracking_and_modulo43_tail() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary Goat");
    family.goats[primary_index].action = 10;
    family.goats[primary_index].phase = 0;
    family.goats[primary_index].life = 500;
    family.goats[primary_index].position.z = 300;
    family.goats[primary_index].target_entity_index = None;
    family.goats[primary_index].partner_entity_index = None;
    assert!(family.set_child_link_for(39, Some(80)));
    let child = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global child source row");
    child.class = GOAT_CLASS.wrapping_add(1);
    child.model = 0;
    child.active = true;
    child.life = 499;
    child.current_attacker = 321;
    let rng = family.goats[primary_index].rng;

    family.step_source_slot(39, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.life, 499);
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(321));
    assert_eq!(primary.partner_entity_index, None);
    assert_eq!(primary.position.z, 44);
    assert_eq!(primary.actual_speed, primary.minimum_speed);
    assert_eq!(primary.pending_damage, 0);
    assert_eq!(primary.pending_attacker, 0);
    assert_eq!(primary.rng, next_rng(rng));
}

#[test]
fn action10_lethal_child_hit_enters_action12_with_max_speed_and_kill_credit() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary Goat");
    family.goats[primary_index].action = 10;
    family.goats[primary_index].life = 1;
    family.goats[primary_index].target_entity_index = None;
    assert!(family.set_child_link_for(39, Some(80)));
    let child = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("global child source row");
    child.class = GOAT_CLASS.wrapping_add(1);
    child.model = 0;
    child.active = true;
    child.life = -1;
    child.current_attacker = 321;

    family.step_source_slot(39, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.life, -1);
    assert_eq!(primary.action, 12);
    assert_eq!(primary.kill_credit_entity, 321);
    assert_eq!(primary.actual_speed, primary.maximum_speed);
    assert_eq!(primary.target_entity_index, None);
}

#[test]
fn action11_partner_action10_dispatches_hit_goat_next_turn() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    // Damage identities resolve in this Level 2 arena, not Level 1's
    // fixed player slot 152. A supplied target cannot revive a free row.
    let player_slot = family
        .source_entities
        .iter()
        .find(|actor| actor.active && actor.class == 3 && actor.model == 0)
        .expect("live Level 2 player")
        .entity_index;
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let partner_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 66)
        .expect("authored partner Goat");
    family.goats[primary_index].action = 11;
    family.goats[primary_index].partner_entity_index = Some(66);
    family.goats[partner_index].behavior_flags = 0;
    family
        .inject_damage(39, 100, player_slot.cast_signed())
        .expect("nonlethal action-11 partner hit");

    family.step_source_slot(39, &world, &[]);
    assert_eq!(family.goats[partner_index].action, 10);
    assert_eq!(
        family.goats[partner_index].target_entity_index,
        Some(player_slot)
    );

    let target_position = Position {
        x: family.goats[partner_index].position.x.wrapping_add(120),
        y: family.goats[partner_index].position.y.wrapping_add(80),
        z: family.goats[partner_index].position.z,
    };
    let players = [GoatPlayerTarget {
        entity_index: player_slot,
        position: target_position,
        control_flags: 0,
    }];
    family.step_source_slot(66, &world, &players);
    assert_eq!(family.goats[partner_index].action, 14);
    assert_eq!(
        family.goats[partner_index].roll,
        i16::try_from(
            heading_for_positions(family.goats[partner_index].position, target_position)
                .wrapping_add(1_024)
                & 0x07ff
        )
        .expect("11-bit action-10 retreat heading fits i16")
    );
    assert_eq!(
        family.goats[partner_index].actual_speed,
        family.goats[partner_index].minimum_speed
    );
}

#[test]
fn level_two_action11_source_order_replays_and_reset_restores_both_rows() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_root())
        .expect("qualified Level 2 owner package");
    let config = GoatBehaviorConfig::from_level_two_parameter_record(
        inspection
            .presentation()
            .entity_parameters
            .get(98)
            .expect("Level 2 Goat parameter row 98"),
    )
    .expect("exact Level 2 Goat parameter row 98");
    let baseline = GoatFamily::from_level_two_entities(
        inspection.entities(),
        Position { x: 0, y: 0, z: 0 },
        config,
    )
    .expect("complete Level 2 Goat family");
    let mut first = baseline.clone();
    let mut replay = baseline.clone();
    first.step_level_two_with_players(inspection.terrain(), &[]);
    replay.step_level_two_with_players(inspection.terrain(), &[]);
    assert_eq!(first, replay);
    assert_eq!(first.outer_tick(), 1);
    for slot in [39_u16, 71] {
        let goat = first
            .goats
            .iter()
            .find(|goat| goat.entity_index == slot)
            .unwrap();
        assert_eq!(
            goat.action, 11,
            "reset action-11 slot {slot} follows action-9 partner"
        );
        assert_eq!(goat.partner_entity_index, Some(66));
        let reset_phase = baseline
            .goats
            .iter()
            .find(|candidate| candidate.entity_index == slot)
            .unwrap()
            .phase;
        assert_eq!(
            goat.phase,
            reset_phase.wrapping_add(1),
            "source pass advances reset phase"
        );
    }
    let reset = GoatFamily::from_level_two_entities(
        inspection.entities(),
        Position { x: 0, y: 0, z: 0 },
        config,
    )
    .expect("reset Level 2 Goat family");
    assert_eq!(reset, baseline);
}

#[test]
fn action11_child_chain_reads_global_non_goat_row() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    family.goats[primary_index].life = 400;
    family.goats[primary_index].pending_damage = 0;
    family.goats[primary_index].pending_attacker = 0;
    family.goats[primary_index].current_attacker = 0;
    assert!(family.set_child_link_for(39, Some(80)));

    let child = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("non-Goat source child row");
    child.class = GOAT_CLASS.wrapping_add(1);
    child.model = 0;
    child.life = 399;
    child.current_attacker = 321;
    child.active = true;

    assert_eq!(
        family.apply_action11_damage(primary_index),
        DamageResult::Hit(321),
        "action 11 adopts the first lower-life child from the global source chain"
    );
    assert_eq!(family.goats[primary_index].life, 399);
    assert_eq!(family.goats[primary_index].current_attacker, 321);
}

#[test]
fn action9_child_chain_uses_source_damage_and_retaliation_transition() {
    let world = MaterialBoundaryWorld { all_water: false };
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("authored action-9 Goat");
    let primary_position = family.goats[primary_index].position;
    let primary_rng = family.goats[primary_index].rng;
    family.goats[primary_index].action = 9;
    family.goats[primary_index].phase = 1;
    family.goats[primary_index].position.z = 300;
    family.goats[primary_index].life = 400;
    family.goats[primary_index].pending_damage = 0;
    family.goats[primary_index].pending_attacker = 0;
    family.goats[primary_index].current_attacker = 0;
    assert!(family.set_child_link_for(40, Some(80)));

    let child = family
        .source_entities
        .iter_mut()
        .find(|entity| entity.entity_index == 80)
        .expect("non-Goat source child row");
    child.class = GOAT_CLASS.wrapping_add(1);
    child.model = 0;
    child.life = 399;
    child.current_attacker = 321;
    child.active = true;

    let events = family.step_source_slot(40, &world, &[]);
    let primary = &family.goats[primary_index];
    assert_eq!(primary.life, 399);
    assert_eq!(primary.action, 14);
    assert_eq!(primary.target_entity_index, Some(321));
    assert_eq!(primary.pending_damage, 0);
    assert_eq!(primary.pending_attacker, 0);
    assert_eq!(primary.position.x, primary_position.x);
    assert_eq!(primary.position.y, primary_position.y);
    assert_eq!(primary.position.z, 44);
    assert_eq!(primary.actual_speed, primary.minimum_speed);
    assert_eq!(primary.rng, next_rng(primary_rng));
    assert_eq!(primary.phase, 2);
    assert!(events.is_empty(), "the source tail seed emits no bleat");
}

#[test]
fn action9_uses_source_intermediate_ceiling_probe_for_retry() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("authored action-9 Goat");
    let goat = &mut family.goats[primary_index];
    goat.action = 9;
    goat.phase = 1;
    goat.position = Position { x: 0, y: 0, z: 0 };
    goat.yaw = 0;
    goat.actual_speed = 300;
    goat.collision_half_width = 512;
    goat.collision_half_depth = 512;
    goat.collision_half_height = 10;
    goat.pending_damage = 0;
    goat.pending_attacker = 0;
    let world = IntermediateCeilingProbeWorld {
        ceiling_calls: Cell::new(0),
    };

    family.step_source_slot(40, &world, &[]);

    assert!(
        world.ceiling_calls.get() >= 4,
        "action 9 must use sub_1B8C0's intermediate ceiling probes"
    );
    assert_ne!(
        family.goats[primary_index].yaw,
        source_retry_headings(0)[0],
        "the first heading must be rejected before the retry path accepts"
    );
    assert_ne!(
        family.goats[primary_index].control_flags & 0x0004_0000,
        0,
        "a retry after the blocked first probe retains the obstruction marker"
    );
}

#[test]
fn action11_partner_scan_uses_source_model_order_after_typed_slice_reorder() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let first_source_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 40)
        .expect("first model-list candidate");
    let second_source_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 41)
        .expect("second model-list candidate");
    family.goats[primary_index].position = Position {
        x: 1_000,
        y: 1_000,
        z: 0,
    };
    family.goats[first_source_index].position = Position {
        x: 1_100,
        y: 1_000,
        z: 0,
    };
    family.goats[second_source_index].position = Position {
        x: 1_010,
        y: 1_000,
        z: 0,
    };
    family.goats.swap(first_source_index, second_source_index);

    family.apply_partner_linked_scan(primary_index);
    assert_eq!(
        family.goats[primary_index].roll,
        i16::try_from(heading_for_positions(
            Position {
                x: 1_100,
                y: 1_000,
                z: 0,
            },
            Position {
                x: 1_000,
                y: 1_000,
                z: 0,
            },
        ))
        .expect("source model-list heading fits i16"),
        "source-pool order wins over typed-family storage order"
    );
}

#[test]
fn action11_blocked_retries_retain_source_final_heading() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    family.goats[primary_index].position = Position {
        x: 512,
        y: 512,
        z: 0,
    };
    family.goats[primary_index].yaw = 512;
    family.goats[primary_index].actual_speed = 1_000;
    family.move_action11_source(primary_index, &MaterialBoundaryWorld { all_water: true });
    assert_eq!(
        family.goats[primary_index].yaw,
        source_retry_headings(512)[3],
        "sub_1B8C0 leaves the fourth failed retry heading in yaw"
    );
    assert_eq!(family.goats[primary_index].life, -1);
    assert_ne!(family.goats[primary_index].control_flags & 0x0004_0000, 0);
}

#[test]
fn action11_first_tile_crossing_success_clears_obstruction_marker() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let goat = &mut family.goats[primary_index];
    goat.position = Position {
        x: 255,
        y: 1_000,
        z: 0,
    };
    goat.yaw = 512;
    goat.actual_speed = 1;
    goat.control_flags |= 0x0004_0000;

    family.move_action11_source(primary_index, &OpenWorld);

    let goat = &family.goats[primary_index];
    assert_eq!(source_tile(goat.position).0, 1);
    assert_eq!(goat.control_flags & 0x0004_0000, 0);
}

#[test]
fn action11_same_tile_retry_after_blocked_first_probe_retains_marker() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let goat = &mut family.goats[primary_index];
    goat.position = Position {
        x: 255,
        y: 1_000,
        z: 0,
    };
    goat.yaw = 512;
    goat.actual_speed = 1;
    goat.control_flags |= 0x0004_0000;
    let world = FirstCrossingBlockedWorld {
        material_calls: Cell::new(0),
    };

    family.move_action11_source(primary_index, &world);

    let goat = &family.goats[primary_index];
    // Retry probes run unconditionally, even without another tile cross.
    assert_eq!(world.material_calls.get(), 2);
    assert_eq!(source_tile(goat.position).0, 0);
    assert_ne!(goat.control_flags & 0x0004_0000, 0);
}

#[test]
fn action11_rejects_cave_angle_bit_eight_candidates() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    family.goats[primary_index].position = Position {
        x: 512,
        y: 512,
        z: 0,
    };
    family.goats[primary_index].yaw = 512;
    family.goats[primary_index].actual_speed = 1_000;
    family.move_action11_source(primary_index, &CaveBoundaryWorld);
    assert_eq!(family.goats[primary_index].life, -1);
    assert_eq!(
        family.goats[primary_index].yaw,
        source_retry_headings(512)[3]
    );
}

#[test]
fn action11_sub102d0_rejects_intermediate_material_probe() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let goat = &mut family.goats[primary_index];
    goat.position = Position { x: 0, y: 0, z: 0 };
    goat.yaw = 0;
    goat.actual_speed = 300;
    goat.collision_half_width = 512;
    goat.collision_half_depth = 512;
    let world = IntermediateMaterialProbeWorld {
        material_calls: Cell::new(0),
    };

    family.move_action11_source(primary_index, &world);

    assert!(
        world.material_calls.get() >= 4,
        "source path probe must inspect an intermediate 256-unit sample"
    );
    assert_ne!(
        family.goats[primary_index].yaw,
        source_retry_headings(0)[0],
        "the first heading must be rejected before the retry path accepts"
    );
    assert_ne!(
        family.goats[primary_index].control_flags & 0x0004_0000,
        0,
        "a retry after the blocked first probe retains the obstruction marker"
    );
}

#[test]
fn action11_sub102d0_rejects_intermediate_ceiling_probe() {
    let mut family = level_two_family();
    let primary_index = family
        .goats
        .iter()
        .position(|goat| goat.entity_index == 39)
        .expect("primary action-11 Goat");
    let goat = &mut family.goats[primary_index];
    goat.position = Position { x: 0, y: 0, z: 0 };
    goat.yaw = 0;
    goat.actual_speed = 300;
    goat.collision_half_width = 512;
    goat.collision_half_depth = 512;
    goat.collision_half_height = 10;
    let world = IntermediateCeilingProbeWorld {
        ceiling_calls: Cell::new(0),
    };

    family.move_action11_source(primary_index, &world);

    assert!(
        world.ceiling_calls.get() >= 4,
        "source path probe must inspect an intermediate cave sample"
    );
    assert_ne!(
        family.goats[primary_index].yaw,
        source_retry_headings(0)[0],
        "the first heading must be rejected by the cave ceiling probe"
    );
}
