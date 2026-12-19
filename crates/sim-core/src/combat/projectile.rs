//! Source projectile target scoring and ordered map-chain contact.

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
use crate::campaign::mc2_rules::archer::{
    ARCHER_ARROW_COLLISION_HALF_HEIGHT, ARCHER_ARROW_COLLISION_HALF_WIDTH,
    ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
};
#[cfg(feature = "mc2")]
use crate::combat::collision::{CollisionTarget, source_entities_overlap};
use crate::combat::collision::{distance_3d_wrapped, wrapping_xy_distance};
#[cfg(feature = "mc2")]
use crate::renderable_map_chain::RenderableMapChains;
#[cfg(feature = "mc2")]
use crate::renderable_map_chain::search::source_map_search_slots;
#[cfg(feature = "mc2")]
use crate::spells::fireball::{
    FIREBALL_COLLISION_HALF_HEIGHT, FIREBALL_COLLISION_HALF_WIDTH,
    FIREBALL_COLLISION_SEARCH_OFFSETS, FIREBALL_COLLISION_VERTICAL_OFFSET,
};
#[cfg(feature = "mc2")]
use crate::spells::possession::{
    POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT, POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
    POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET, PossessionProjectile,
};
#[cfg(feature = "mc2")]
use crate::world::mana::{MANA_SPHERE_SEARCH_OFFSETS, ManaSphere};
use crate::{Position, SIN_16_16, angle_distance, heading_for_positions, pitch_for_delta};

/// `sub_67CB0` / `sub_68490`: ordinary Fireball acquisition is bounded to
/// 0x71 source-angle units on both axes and 5,120 source world units.
pub const PROJECTILE_ACQUISITION_ANGLE: i16 = 0x71;

pub const PROJECTILE_ACQUISITION_RANGE: u32 = 5_120;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProjectileGuidanceTarget {
    pub(crate) entity_index: u16,
    pub(crate) source_id: u16,
    pub(crate) top_position: Position,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectileCollisionKind {
    Player,
    Actor,
    MultipartSegment,
    External,
    Reset,
    Building,
    ManaSphere,
    Castle,
    ManaCarrier,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProjectileCollisionHit {
    pub(crate) entity_index: u16,
    pub(crate) source_id: u16,
    pub(crate) position: Position,
    pub(crate) kind: ProjectileCollisionKind,
    pub(crate) vertical_offset: i16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProjectileCollisionCandidate {
    pub(crate) entity_index: u16,
    pub(crate) source_id: u16,
    pub(crate) position: Position,
    pub(crate) collision_half_width: i16,
    pub(crate) collision_vertical_offset: i16,
    pub(crate) collision_half_height: i16,
    pub(crate) kind: ProjectileCollisionKind,
}

pub(crate) fn collision_target_top(position: Position, vertical_offset: i16) -> Position {
    Position {
        z: position.z.wrapping_add(vertical_offset),
        ..position
    }
}

pub(crate) fn projectile_guidance_angles(from: Position, target_top: Position) -> (i16, i16) {
    let yaw =
        i16::try_from(heading_for_positions(from, target_top)).expect("projectile yaw is 11-bit");
    let horizontal = wrapping_xy_distance(from, target_top);
    let pitch = pitch_for_delta(
        i32::try_from(horizontal).expect("projectile target distance fits i32"),
        i32::from(target_top.z.wrapping_sub(from.z)),
    );
    (yaw, pitch)
}

/// Source-shaped `sub_68490` score used by `sub_67CB0`.
///
/// The score deliberately uses unsigned yaw/pitch separations rather than
/// signed steering deltas. Candidates outside the 0x71×0x71 cone or 5,120
/// source-unit radius are rejected before the weighted squared score.
pub(crate) fn projectile_target_score(
    from: Position,
    yaw: i16,
    pitch: i16,
    target_top: Position,
) -> Option<u32> {
    let (target_yaw, target_pitch) = projectile_guidance_angles(from, target_top);
    let yaw_distance = angle_distance(i32::from(yaw), i32::from(target_yaw));
    if yaw_distance > PROJECTILE_ACQUISITION_ANGLE {
        return None;
    }
    let pitch_distance = angle_distance(i32::from(pitch), i32::from(target_pitch));
    if pitch_distance > PROJECTILE_ACQUISITION_ANGLE {
        return None;
    }
    let distance = distance_3d_wrapped(from, target_top);
    if distance > PROJECTILE_ACQUISITION_RANGE {
        return None;
    }

    let distance = i64::from(distance);
    let yaw_distance = usize::from(yaw_distance.cast_unsigned());
    let pitch_distance = usize::from(pitch_distance.cast_unsigned());
    let yaw_forward = (distance * i64::from(SIN_16_16[yaw_distance + 512])) >> 16;
    let yaw_side = (4 * distance * i64::from(SIN_16_16[yaw_distance])) >> 16;
    let pitch_forward = (distance * i64::from(SIN_16_16[pitch_distance + 512])) >> 16;
    let pitch_side = (4 * distance * i64::from(SIN_16_16[pitch_distance])) >> 16;
    let score = pitch_forward
        .wrapping_mul(pitch_forward)
        .wrapping_add(yaw_forward.wrapping_mul(yaw_forward))
        .wrapping_add(yaw_side.wrapping_mul(yaw_side))
        .wrapping_add(pitch_side.wrapping_mul(pitch_side));
    Some(score.cast_unsigned() as u32)
}
