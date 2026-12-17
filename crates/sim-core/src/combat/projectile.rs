//! Source projectile target scoring and ordered map-chain contact.

use crate::campaign::mc2_rules::archer::{
    ARCHER_ARROW_COLLISION_HALF_HEIGHT, ARCHER_ARROW_COLLISION_HALF_WIDTH,
    ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
};
use crate::combat::collision::{
    CollisionTarget, distance_3d_wrapped, source_entities_overlap, wrapping_xy_distance,
};
use crate::renderable_map_chain::RenderableMapChains;
use crate::renderable_map_chain::search::source_map_search_slots;
use crate::spells::fireball::{
    FIREBALL_COLLISION_HALF_HEIGHT, FIREBALL_COLLISION_HALF_WIDTH,
    FIREBALL_COLLISION_SEARCH_OFFSETS, FIREBALL_COLLISION_VERTICAL_OFFSET,
};
use crate::spells::possession::{
    POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT, POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
    POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET, PossessionProjectile,
};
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

/// Keep source-chain order while excluding allies from co-op acquisition.
pub(crate) fn hostile_guidance_slots<'a>(
    slots: &'a [u16],
    arena: &crate::campaign::source_arena::SourceArena,
    teams: Option<crate::native_world::area_damage::CoopTeams>,
    owner: u16,
) -> std::borrow::Cow<'a, [u16]> {
    if let Some(teams) = teams
        && teams.team_of(owner).is_some()
    {
        return std::borrow::Cow::Owned(slots.iter().copied()
            .filter(|&target| !teams.allied_targets(arena, owner, target))
            .collect());
    }
    std::borrow::Cow::Borrowed(slots)
}

pub(crate) fn best_projectile_guidance_target(
    from: Position,
    yaw: i16,
    pitch: i16,
    targets: impl IntoIterator<Item = ProjectileGuidanceTarget>,
) -> Option<ProjectileGuidanceTarget> {
    let mut best = None;
    let mut best_score = u32::MAX;
    for target in targets {
        let Some(score) = projectile_target_score(from, yaw, pitch, target.top_position) else {
            continue;
        };
        if score < best_score {
            best = Some(target);
            best_score = score;
        }
    }
    best
}

pub(crate) fn first_fireball_source_map_hit(
    map_chains: &RenderableMapChains,
    projectile_position: Position,
    owner_entity_index: u16,
    candidates: &[ProjectileCollisionCandidate],
) -> Option<ProjectileCollisionHit> {
    for entity_index in source_map_search_slots(
        map_chains,
        projectile_position,
        &FIREBALL_COLLISION_SEARCH_OFFSETS,
    ) {
        let Some(candidate) = candidates
            .iter()
            .find(|candidate| candidate.entity_index == entity_index)
        else {
            continue;
        };
        if candidate.source_id != owner_entity_index
            && source_entities_overlap(
                projectile_position,
                FIREBALL_COLLISION_HALF_WIDTH,
                FIREBALL_COLLISION_VERTICAL_OFFSET,
                FIREBALL_COLLISION_HALF_HEIGHT,
                candidate.position,
                candidate.collision_half_width,
                candidate.collision_vertical_offset,
                candidate.collision_half_height,
            )
        {
            return Some(ProjectileCollisionHit {
                entity_index,
                source_id: candidate.source_id,
                position: candidate.position,
                kind: candidate.kind,
                vertical_offset: candidate.collision_vertical_offset,
            });
        }
    }
    None
}

pub(crate) fn first_archer_arrow_source_map_hit(
    map_chains: &RenderableMapChains,
    projectile_position: Position,
    owner_entity_index: u16,
    candidates: &[ProjectileCollisionCandidate],
) -> Option<ProjectileCollisionHit> {
    for entity_index in source_map_search_slots(
        map_chains,
        projectile_position,
        &FIREBALL_COLLISION_SEARCH_OFFSETS,
    ) {
        let Some(candidate) = candidates
            .iter()
            .find(|candidate| candidate.entity_index == entity_index)
        else {
            continue;
        };
        if candidate.source_id != owner_entity_index
            && source_entities_overlap(
                projectile_position,
                ARCHER_ARROW_COLLISION_HALF_WIDTH,
                ARCHER_ARROW_COLLISION_VERTICAL_OFFSET,
                ARCHER_ARROW_COLLISION_HALF_HEIGHT,
                candidate.position,
                candidate.collision_half_width,
                candidate.collision_vertical_offset,
                candidate.collision_half_height,
            )
        {
            return Some(ProjectileCollisionHit {
                entity_index,
                source_id: candidate.source_id,
                position: candidate.position,
                kind: candidate.kind,
                vertical_offset: candidate.collision_vertical_offset,
            });
        }
    }
    None
}

pub(crate) fn first_possession_source_map_hit(
    map_chains: &RenderableMapChains,
    projectile: PossessionProjectile,
    building_targets: &[CollisionTarget],
    building_source_ids: &[(u16, u16)],
    mana_spheres: &[ManaSphere],
) -> Option<ProjectileCollisionHit> {
    for entity_index in
        source_map_search_slots(map_chains, projectile.position, &MANA_SPHERE_SEARCH_OFFSETS)
    {
        if entity_index == projectile.owner_entity_index {
            continue;
        }
        if let Some(target) = building_targets.iter().find(|target| {
            target.entity_index == entity_index
                && target.active
                && source_entities_overlap(
                    projectile.position,
                    POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
                    POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET,
                    POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT,
                    target.position,
                    target.collision_half_width,
                    target.collision_vertical_offset,
                    target.collision_half_height,
                )
        }) {
            return Some(ProjectileCollisionHit {
                entity_index,
                source_id: building_source_ids
                    .iter()
                    .find(|(candidate, _)| *candidate == entity_index)
                    .map_or(entity_index, |(_, source_id)| *source_id),
                position: target.position,
                kind: ProjectileCollisionKind::Building,
                vertical_offset: target.collision_vertical_offset,
            });
        }
        if let Some(sphere) = mana_spheres.iter().find(|sphere| {
            if sphere.source_entity_index != entity_index
                || !sphere.active
                || sphere.owner_entity_index == projectile.owner_entity_index
            {
                return false;
            }
            sphere.overlaps_source_axes(
                projectile.position,
                POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
                POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
                POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET,
                POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT,
            )
        }) {
            return Some(ProjectileCollisionHit {
                entity_index,
                source_id: sphere.owner_entity_index,
                position: sphere.position,
                kind: ProjectileCollisionKind::ManaSphere,
                vertical_offset: sphere.collision_yaw,
            });
        }
    }
    None
}
