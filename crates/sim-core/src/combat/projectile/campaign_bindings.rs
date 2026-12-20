//! Campaign bindings for projectile.
use super::*;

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
