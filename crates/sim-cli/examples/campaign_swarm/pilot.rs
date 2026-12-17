//! Scripted pilots consume the same guarded observations as a controller.
//! Only the pilot route is seeded. Campaign randomness belongs to the engine.

pub mod mission;
pub mod navigation;

use crate::Mode;
use sim_core::game_session::{
    ActorLifecycle, ActorObservation, GameCommand, GameRenderObservation, LateralControl,
    LongitudinalControl, ObjectiveObservation, PlayerPose, SpellAvailability, SpellHand,
};
use sim_core::level_definition::ObjectiveCondition;
use std::f64::consts::PI;

type Point = (u16, u16);

fn delta(from: u16, to: u16) -> i16 {
    to.wrapping_sub(from).cast_signed()
}

fn distance_squared(from: PlayerPose, (x, y): Point) -> u32 {
    let square = |d: i16| u32::from(d.unsigned_abs()).pow(2);
    square(delta(from.x, x)) + square(delta(from.y, y))
}

fn angle(value: i32) -> i32 {
    (value + 1024).rem_euclid(2048) - 1024
}

fn steer(pose: PlayerPose, speed: i16, target: Point, cap: f64) -> GameCommand {
    let dx = f64::from(delta(pose.x, target.0));
    let dy = f64::from(delta(pose.y, target.1));
    // The rounded result is bounded by half a revolution on either side.
    #[allow(clippy::cast_possible_truncation)]
    let heading = (dx.atan2(-dy) * (1024.0 / PI)).round() as i32;
    let error = angle(heading - i32::from(pose.yaw));
    let bank = (8 * error).clamp(-180, 180);
    let roll = angle(i32::from(pose.roll));
    let remaining = (dx.hypot(dy) - 128.0).max(0.0);
    let desired = if error.abs() > 80 || remaining == 0.0 {
        0.0
    } else {
        (remaining * 26.0).sqrt().clamp(32.0, cap)
    };
    GameCommand {
        roll_axis: i8::try_from((2 * bank - 3 * roll / 2).clamp(-100, 100)).unwrap(),
        longitudinal: if f64::from(speed) + 8.0 < desired {
            LongitudinalControl::Accelerate
        } else if f64::from(speed) > desired + 8.0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        },
        ..GameCommand::default()
    }
}

fn objective_target(
    objectives: &ObjectiveObservation,
    actors: &[ActorObservation],
) -> Option<Point> {
    let current = objectives.progress.current_objective.as_ref()?;
    let stage = objectives
        .stages
        .iter()
        .find(|s| s.id.as_str() == current.as_str())?;
    match &stage.condition {
        ObjectiveCondition::ReachLocation(tile)
        | ObjectiveCondition::OwnedTargetAtLocation { location: tile, .. } => {
            Some((tile.x << 8, tile.y << 8))
        }
        ObjectiveCondition::TargetDeath(id)
        | ObjectiveCondition::TargetDeathWithoutFont(id)
        | ObjectiveCondition::CollectedTarget(id) => actors
            .iter()
            .find(|a| a.entity_id.as_ref() == Some(id))
            .map(|a| (a.pose.x, a.pose.y)),
        _ => None,
    }
}

// SplitMix64, indexed by route segment so worker order never affects inputs.
fn mix(key: u64) -> u64 {
    let mut x = key.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub fn fly(
    mode: Mode,
    seed: u32,
    index: usize,
    views: &[GameRenderObservation],
    objectives: &ObjectiveObservation,
    actors: &[ActorObservation],
    stalled: u32,
) -> GameCommand {
    let view = &views[index];
    let tick = view.tick;
    if view.return_to_title_requested || view.exit_sequence_active {
        return GameCommand::default();
    }
    if view.player_vitals.life <= 0 {
        return GameCommand {
            recover_player: tick.is_multiple_of(12),
            ..Default::default()
        };
    }
    let pose = view.player_pose;
    let key = (u64::from(seed) << 32) | index as u64;
    let random = mix(key ^ (tick / 120).rotate_left(12));
    let chasing = mode.competitive();
    let target = if chasing {
        views
            .iter()
            .enumerate()
            .filter(|(i, other)| *i != index && other.player_vitals.life > 0)
            .map(|(_, other)| (other.player_pose.x, other.player_pose.y))
            .min_by_key(|&point| distance_squared(pose, point).isqrt())
    } else if index == 0 && seed % 3 != 2 {
        objective_target(objectives, actors)
    } else {
        None
    };
    let target = target.or_else(|| {
        actors
            .iter()
            .filter(|a| a.lifecycle == ActorLifecycle::Alive && a.parent.is_none())
            .map(|a| (a.pose.x, a.pose.y))
            .filter(|&point| distance_squared(pose, point) > 384 * 384)
            .min_by_key(|&point| distance_squared(pose, point).isqrt())
    });
    let [x0, x1, y0, y1, ..] = random.to_le_bytes();
    let mut command = steer(
        pose,
        view.player_motion.target_speed,
        target.unwrap_or((u16::from_le_bytes([x0, x1]), u16::from_le_bytes([y0, y1]))),
        if seed % 3 == 1 { 140.0 } else { 240.0 },
    );
    if (stalled >= 24 && stalled % 48 >= 24) || (seed % 3 == 2 && tick % 80 < 12) {
        let left = random & 1 == 0;
        command.roll_axis = if left { -100 } else { 100 };
        command.lateral = if left {
            LateralControl::Negative
        } else {
            LateralControl::Positive
        };
        command.pitch_axis = -45;
        command.longitudinal = LongitudinalControl::Accelerate;
    }
    // Stagger bursts, and only begin a press on an available hand.
    let phase = (tick + mix(key) % 23) % 23;
    for spell in &view.player_spells {
        if spell.availability != SpellAvailability::Ready {
            continue;
        }
        if phase == 0 && matches!(spell.hand, SpellHand::Both | SpellHand::Left) {
            command.cast_left = true;
            command.cast_left_held = true;
        }
        if phase == 11 && matches!(spell.hand, SpellHand::Both | SpellHand::Right) {
            command.cast_right = true;
            command.cast_right_held = true;
        }
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steers_around_world_and_heading_seams() {
        assert_eq!(delta(65535, 0), 1);
        assert_eq!(delta(0, 65535), -1);
        assert_eq!(angle(2047), -1);
        let pose = PlayerPose {
            x: 65535,
            yaw: 512,
            ..Default::default()
        };
        let command = steer(pose, 0, (4096, 0), 240.0);
        assert_eq!(command.roll_axis, 0);
        assert_eq!(command.longitudinal, LongitudinalControl::Accelerate);
        assert_eq!(
            steer(pose, 100, (0, 0), 240.0).longitudinal,
            LongitudinalControl::Decelerate
        );
    }
}
