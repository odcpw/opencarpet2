//! Ground-motion adapters for NightSpire actors and settlement residents.

use super::actors::Level1Actor;
use super::next_rng16;
use crate::campaign::mc2_rules::archer::{
    ARCHER_MAX_TILE_SLOPE, ARCHER_TERRAIN_MASK, ARCHER_TURN_LIMIT,
};
use crate::campaign::mc2_rules::multipart::{
    MULTIPART_DESCENT, MULTIPART_GROUND_CLEARANCE, MULTIPART_MAX_TILE_SLOPE,
    MULTIPART_TERRAIN_MASK, MULTIPART_TURN_LIMIT,
};
use crate::level_definition::{ARCHER_CLASS_PROPERTIES, FIREFLY_CLASS_PROPERTIES};
use crate::native_world::creatures::settlements::DynamicResidentState;
use crate::{FlightWorld, Position, heading_for_positions};

pub(super) fn apply_creature_wander(actor: &mut Level1Actor) {
    actor.entity_rng = next_rng16(actor.entity_rng);
    let direction_selector = actor.entity_rng;
    actor.entity_rng = next_rng16(actor.entity_rng);
    let sign = if direction_selector % 157 < 79 { -1 } else { 1 };
    let delta =
        i16::try_from((actor.entity_rng & 0x00ff) + 85).expect("creature wander delta fits i16");
    actor.desired_heading = actor.desired_heading.wrapping_add(sign * delta) & 0x07ff;
}

pub(super) fn apply_same_model_separation(
    actor: &mut Level1Actor,
    actor_views: &[Level1Actor],
    threshold: i32,
) {
    if let Some(nearby) = actor_views.iter().find(|candidate| {
        candidate.kind == actor.kind
            && candidate.active
            && candidate.life >= 0
            && candidate.source_entity_index != actor.source_entity_index
            && i32::from(
                candidate
                    .position
                    .x
                    .wrapping_sub(actor.position.x)
                    .cast_signed(),
            )
            .abs()
                < threshold
            && i32::from(
                candidate
                    .position
                    .y
                    .wrapping_sub(actor.position.y)
                    .cast_signed(),
            )
            .abs()
                < threshold
    }) {
        actor.desired_heading =
            i16::try_from(heading_for_positions(nearby.position, actor.position))
                .expect("creature separation heading is 11-bit");
    }
}

pub(super) fn move_firefly_altitude_toward(actor: &mut Level1Actor, target_z: i32) {
    let delta = (target_z - i32::from(actor.position.z)).clamp(-64, 64);
    actor.position.z = actor.position.z.wrapping_add(delta as i16);
}

pub(super) fn move_firefly<W: FlightWorld>(actor: &mut Level1Actor, world: &W) -> ArcherMoveResult {
    move_ground_actor(
        actor,
        world,
        FIREFLY_CLASS_PROPERTIES.ground_clearance,
        FIREFLY_CLASS_PROPERTIES.descent,
        FIREFLY_CLASS_PROPERTIES.turn_limit,
        FIREFLY_CLASS_PROPERTIES.terrain_mask,
        FIREFLY_CLASS_PROPERTIES.maximum_slope,
    )
}

pub(super) fn move_multipart_head<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
) -> ArcherMoveResult {
    move_ground_actor(
        actor,
        world,
        MULTIPART_GROUND_CLEARANCE,
        MULTIPART_DESCENT,
        MULTIPART_TURN_LIMIT,
        MULTIPART_TERRAIN_MASK,
        MULTIPART_MAX_TILE_SLOPE,
    )
}

pub(super) fn move_archer<W: FlightWorld>(actor: &mut Level1Actor, world: &W) -> ArcherMoveResult {
    move_ground_actor(
        actor,
        world,
        0,
        ARCHER_CLASS_PROPERTIES.descent,
        ARCHER_TURN_LIMIT,
        ARCHER_TERRAIN_MASK,
        ARCHER_MAX_TILE_SLOPE,
    )
}

pub(super) fn move_resident_archer<W: FlightWorld>(
    resident: &mut DynamicResidentState,
    world: &W,
) -> ArcherMoveResult {
    move_ground_actor(
        resident,
        world,
        0,
        ARCHER_CLASS_PROPERTIES.descent,
        ARCHER_TURN_LIMIT,
        ARCHER_TERRAIN_MASK,
        ARCHER_MAX_TILE_SLOPE,
    )
}

pub(super) trait GroundActorMotion {
    fn half_width(&self) -> i16;
    fn half_height(&self) -> i16;
    fn position(&self) -> Position;
    fn set_position(&mut self, position: Position);
    fn yaw(&self) -> i16;
    fn set_yaw(&mut self, yaw: i16);
    fn desired_heading(&self) -> i16;
    fn actual_speed(&self) -> i16;
    fn set_movement_blocked(&mut self, blocked: bool);
    fn set_life(&mut self, life: i32);
}

impl GroundActorMotion for Level1Actor {
    fn half_width(&self) -> i16 {
        self.collision_half_width
    }

    fn half_height(&self) -> i16 {
        self.collision_half_height
    }

    fn position(&self) -> Position {
        self.position
    }

    fn set_position(&mut self, position: Position) {
        self.position = position;
    }

    fn yaw(&self) -> i16 {
        self.yaw
    }

    fn set_yaw(&mut self, yaw: i16) {
        self.yaw = yaw;
    }

    fn desired_heading(&self) -> i16 {
        self.desired_heading
    }

    fn actual_speed(&self) -> i16 {
        self.actual_speed
    }

    fn set_movement_blocked(&mut self, blocked: bool) {
        self.movement_blocked = blocked;
    }

    fn set_life(&mut self, life: i32) {
        self.life = life;
    }
}

impl GroundActorMotion for DynamicResidentState {
    fn half_width(&self) -> i16 {
        self.collision_half_width
    }

    fn half_height(&self) -> i16 {
        self.collision_half_height
    }

    fn position(&self) -> Position {
        self.position
    }

    fn set_position(&mut self, position: Position) {
        self.position = position;
    }

    fn yaw(&self) -> i16 {
        self.yaw
    }

    fn set_yaw(&mut self, yaw: i16) {
        self.yaw = yaw;
    }

    fn desired_heading(&self) -> i16 {
        self.desired_heading
    }

    fn actual_speed(&self) -> i16 {
        self.actual_speed
    }

    fn set_movement_blocked(&mut self, blocked: bool) {
        self.movement_blocked = blocked;
    }

    fn set_life(&mut self, life: i32) {
        self.life = life;
    }
}

pub(super) fn move_ground_actor<W: FlightWorld, A: GroundActorMotion>(
    actor: &mut A,
    world: &W,
    ground_clearance: i16,
    descent: i16,
    turn_limit: i16,
    terrain_mask: u32,
    maximum_tile_slope: i32,
) -> ArcherMoveResult {
    let transition = crate::ground_creature_motion::step_ground_creature_motion(
        actor.position(),
        actor.yaw(),
        actor.desired_heading(),
        actor.actual_speed(),
        world,
        crate::ground_creature_motion::GroundCreatureMotionConfig {
            half_width: actor.half_width(),
            half_height: actor.half_height(),
            ground_clearance,
            descent,
            turn_limit,
            terrain_mask,
            maximum_tile_slope,
        },
    );
    actor.set_position(transition.position);
    actor.set_yaw(transition.yaw);
    actor.set_movement_blocked(transition.movement_blocked);
    if transition.killed {
        actor.set_life(-1);
    }
    match transition.result {
        crate::ground_creature_motion::GroundCreatureMoveResult::DirectSameTile => {
            ArcherMoveResult::DirectSameTile
        }
        crate::ground_creature_motion::GroundCreatureMoveResult::DirectCrossTile => {
            ArcherMoveResult::DirectCrossTile
        }
        crate::ground_creature_motion::GroundCreatureMoveResult::Alternate => {
            ArcherMoveResult::Alternate
        }
        crate::ground_creature_motion::GroundCreatureMoveResult::Blocked => {
            ArcherMoveResult::Blocked
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ArcherMoveResult {
    DirectSameTile,
    DirectCrossTile,
    Alternate,
    Blocked,
}

#[cfg(test)]
pub(super) fn ground_actor_candidate_is_valid<W: FlightWorld>(
    world: &W,
    position: Position,
    terrain_mask: u32,
    maximum_tile_slope: i32,
) -> bool {
    crate::ground_creature_motion::candidate_is_valid(
        world,
        position,
        terrain_mask,
        maximum_tile_slope,
    )
}

#[cfg(test)]
pub(super) fn archer_candidate_is_valid<W: FlightWorld>(world: &W, position: Position) -> bool {
    ground_actor_candidate_is_valid(world, position, ARCHER_TERRAIN_MASK, ARCHER_MAX_TILE_SLOPE)
}

#[cfg(test)]
pub(super) fn archer_second_avoidance_heading(original: i16) -> i16 {
    crate::ground_creature_motion::second_avoidance_heading(original)
}

#[cfg(test)]
pub(super) fn archer_opposite_heading(original: i16) -> i16 {
    crate::ground_creature_motion::opposite_heading(original)
}

#[cfg(test)]
pub(super) fn tile_slope_metric<W: FlightWorld>(world: &W, position: Position) -> i32 {
    crate::ground_creature_motion::tile_slope_metric(world, position)
}
