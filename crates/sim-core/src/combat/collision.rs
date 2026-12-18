//! Wrapped fixed-point distances and collision volumes.

use crate::{Position, legacy_sqrt};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CollisionTarget {
    pub entity_index: u16,
    pub position: Position,
    pub collision_half_width: i16,
    pub collision_vertical_offset: i16,
    pub collision_half_height: i16,
    pub active: bool,
}

/// Reset-time collision-enabled row retained from the complete source map.
///
/// This is intentionally broader than the renderable or Possession target
/// projections: remc2's `sub_10780` can stop a Fireball on any map-linked row
/// whose collision bit is set, including hidden buildings and pickups.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceCollisionTarget {
    pub target: CollisionTarget,
    /// Original `id_0x1A`, which projectile collision compares with the
    /// caster identity. It is not always the same as the arena slot.
    pub source_id: u16,
}

pub(crate) fn squared_wrapping_xy_distance(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    dx.wrapping_mul(dx)
        .cast_unsigned()
        .wrapping_add(dy.wrapping_mul(dy).cast_unsigned())
}

pub(crate) fn squared_wrapping_xyz_distance(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    let dz = i32::from(right.z.wrapping_sub(left.z));
    dx.wrapping_mul(dx)
        .wrapping_add(dy.wrapping_mul(dy))
        .wrapping_add(dz.wrapping_mul(dz))
        .cast_unsigned()
}

pub(crate) fn wrapping_xy_distance(left: Position, right: Position) -> u32 {
    legacy_sqrt(squared_wrapping_xy_distance(left, right))
}

pub(crate) fn distance_3d_wrapped(left: Position, right: Position) -> u32 {
    legacy_sqrt(squared_wrapping_xyz_distance(left, right))
}

#[must_use]
pub fn positions_within_xy(left: Position, right: Position, tolerance: u16) -> bool {
    left.x.abs_diff(right.x) <= tolerance && left.y.abs_diff(right.y) <= tolerance
}

#[must_use]
pub fn source_entities_overlap(
    left_position: Position,
    left_half_width: i16,
    left_vertical_offset: i16,
    left_half_height: i16,
    right_position: Position,
    right_half_width: i16,
    right_vertical_offset: i16,
    right_half_height: i16,
) -> bool {
    let dx = i32::from(right_position.x.wrapping_sub(left_position.x).cast_signed()).abs();
    let dy = i32::from(right_position.y.wrapping_sub(left_position.y).cast_signed()).abs();
    let left_z = left_position.z.wrapping_add(left_vertical_offset);
    let right_z = right_position.z.wrapping_add(right_vertical_offset);
    let dz = i32::from(right_z.wrapping_sub(left_z)).abs();
    dx < i32::from(left_half_width) + i32::from(right_half_width)
        && dy < i32::from(left_half_width) + i32::from(right_half_width)
        && dz < i32::from(left_half_height) + i32::from(right_half_height)
}

/// Source `CompareAxisWithShift_106F0`: strict wrapping overlap in the two
/// horizontal axes. Houses use different pitch/roll extents and fireball
/// damage deliberately ignores Z.
#[must_use]
pub fn source_entities_overlap_xy(
    left: Position,
    left_half_width: i16,
    left_half_depth: i16,
    right: Position,
    right_half_width: i16,
    right_half_depth: i16,
) -> bool {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed()).abs();
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed()).abs();
    dx < i32::from(left_half_width) + i32::from(right_half_width)
        && dy < i32::from(left_half_depth) + i32::from(right_half_depth)
}

/// Once the adapter resolves the live target, form 4 compares its parent and
/// signed XY. Subtract in 32 bits, including across the signed map seam.
pub(crate) fn owned_target_reached_destination(
    player_owns_target: bool,
    position: (i16, i16),
    destination: (i16, i16),
) -> bool {
    player_owns_target
        && (i32::from(destination.0) - i32::from(position.0)).abs() <= 768
        && (i32::from(destination.1) - i32::from(position.1)).abs() <= 768
}
