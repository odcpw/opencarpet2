//! Admission policy and family-owned construction for authored Level 2 rows.

use std::collections::BTreeSet;

use crate::{
    campaign::source_arena::SourceArena,
    mission_content::authored_feature::{AUTHORED_FEATURE_COUNT, AuthoredFeature},
    native_world::{RuntimeSnapshot, SessionTerrain},
};

/// Source groups can be visited repeatedly. Successful family activations and
/// consumed authored records have different lifetimes and are retained separately.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct GroupActivation {
    pub(crate) group8: bool,
    /// Authored class-10/model-54 rows already consumed by a rooted class-11
    /// stage-tag producer.  The source can run the same group again with
    /// `a2 == 0`; retaining the authored identity prevents a normal outer
    /// turn from repeatedly constructing the same temporary field.
    pub(crate) mana_attraction: BTreeSet<u16>,
    pub(crate) model13: BTreeSet<u16>,
    pub(crate) bees: BTreeSet<u16>,
    pub(crate) switch_producers: BTreeSet<u16>,
    pub(crate) model32: BTreeSet<u16>,
    pub(crate) model76: BTreeSet<u16>,
    /// Authored class-10/model-22 wind rows consumed by one-shot switches.
    /// The source disables the authored feature after dispatch, so a later
    /// parent expiry must not rematerialize the same row.
    pub(crate) model22: BTreeSet<u16>,
    /// Authored class-10/subtype-39 rows consumed by a live stage-tag
    /// producer. The source group scan can run again, so retain authored
    /// identity even though the typed consumers live in the sphere arena.
    pub(crate) model39: BTreeSet<u16>,
    /// Authored class-10/model-6 rows consumed by the rooted group-24
    /// producer. The group scan is repeatable, so keep authored identity
    /// separate from the live model-6 arena rows.
    pub(crate) model6: BTreeSet<u16>,
    pub(crate) model59: BTreeSet<u16>,
    pub(crate) model53: BTreeSet<u16>,
    pub(crate) model1: BTreeSet<u16>,
    pub(crate) model17: BTreeSet<u16>,
    /// Source authored rows consumed by `sub_4A1E0(..., 1)`. The source
    /// clears each matching row after its constructor attempt, including
    /// failed allocations, so this ledger is distinct from every live
    /// family-specific arena and from the legacy successful-activation sets.
    pub(crate) consumed: BTreeSet<u16>,
    /// Authored class-14 subtype-3/5 rows already consumed by an active
    /// class-11 stage-tag producer.  The source group scan is repeatable, so
    /// retain authored identity to prevent duplicate arena rows on later
    /// source passes.
    pub(crate) class14: BTreeSet<u16>,
    /// Authored class-2/model-0 tree rows already consumed by the group-31
    /// LevelEnd producer.  Keep this separate from class-14 activation so a
    /// malformed partial group cannot be mistaken for a complete transition.
    pub(crate) tree: BTreeSet<u16>,
    /// Authored class-5/model-3/9 rows consumed by the model-45 group-22
    /// callback. Retain authored identity across repeatable source scans.
    pub(crate) class5: BTreeSet<u16>,
    /// Authored class-10/model-45 rows consumed by the bounded groups 3 and
    /// 8 scans. The source group scan is repeatable, but each authored row is
    /// consumed only once when `a2 == 1`.
    pub(crate) model45: BTreeSet<u16>,
}

impl GroupActivation {
    pub(crate) fn remaining_rows(
        &self,
        features: &[AuthoredFeature],
        group: i16,
    ) -> Vec<AuthoredFeature> {
        source_group_rows(features, group, &self.consumed)
    }

    /// Record the source visit before allocation, including disabled and
    /// failed constructors. A non-consuming broadcast still reports the row.
    pub(crate) fn record_visit(&mut self, index: u16, consume: bool, visited: &mut Vec<u16>) {
        if consume {
            self.consumed.insert(index);
        }
        visited.push(index);
    }
}

/// Preflight all selected constructors before the first authored row is
/// consumed. The caller has already performed the source-boundary rebuild and
/// broadcast; errors here intentionally do not roll those operations back.
pub(crate) fn validate_group(
    rows: &[AuthoredFeature],
    target_group: i16,
    definition: &crate::campaign::state::CampaignDefinition,
    mission: &crate::mission_content::MissionContentSession,
    stage_variable_count: u8,
    legacy_effect_tiers: bool,
    mut has_firefly_route: impl FnMut(AuthoredFeature) -> bool,
) -> Result<(), String> {
    // Admit only constructors whose complete arena/map lifecycle is
    // already shared. Keep this preflight exhaustive so a newly reached
    // authored family is a visible capability error, never a no-op.
    if let Some(feature) = rows.iter().find(|feature| {
            !u16::try_from(feature.subtype).is_ok_and(|model| {
                crate::campaign::authored_spawn::has_family_constructor(feature.kind, model)
            })
            && !matches!(
                (feature.kind, feature.subtype),
                (2, 0..=8)
                    | (3, 4..=11)
                    | (5, 0 | 1 | 2 | 3 | 4 | 9 | 10 | 12 | 13 | 14 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 28)
                    | (
                        10,
                        0..=9 | 11 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 22 | 23 | 25 | 33 | 34 | 35 | 36 | 38 | 39 | 45 | 54 | 57 | 58 | 59 | 60 | 63 | 64 | 67 | 70 | 71 | 76 | 80..=88 | 90 | 91
                    )
                    | (11, 0..=44)
                    | (14, 0 | 1 | 2 | 3 | 4 | 5)
                    | (15, 0 | 1 | 2..=22 | 23 | 24 | 25)
            )
        }) {
            return Err(format!(
                "authored group {target_group} reaches unsupported constructor {}/{} at row {}",
                feature.kind, feature.subtype, feature.index
            ));
        }

    for feature in rows
        .iter()
        .filter(|feature| feature.kind == 11 && matches!(feature.subtype, 13..=30 | 33..=44))
    {
        let target_group = u16::try_from(feature.stage_tag).map_err(|_| {
            format!(
                "authored countdown row {} has invalid target group {}",
                feature.index, feature.stage_tag
            )
        })?;
        let _ = target_group;
        i16::try_from(feature.word_10).map_err(|_| {
            format!(
                "authored countdown row {} has invalid word_10 {}",
                feature.index, feature.word_10
            )
        })?;
    }
    for feature in rows
        .iter()
        .filter(|feature| feature.kind == 10 && feature.subtype == 67)
    {
        if crate::level_definition::GRAVITY_WELL_TIERS
            .get(usize::from(feature.parameter_1))
            .is_none()
        {
            return Err(format!(
                "authored Gravity Well row {} has invalid tier {}",
                feature.index, feature.parameter_1
            ));
        }
    }
    for feature in rows
        .iter()
        .filter(|feature| feature.kind == 10 && feature.subtype == 17)
    {
        if !legacy_effect_tiers
            && crate::level_definition::METEOR_PROPERTIES
                .tiers
                .get(usize::from(feature.parameter_1))
                .is_none()
        {
            return Err(format!(
                "authored Meteor row {} has invalid tier {}",
                feature.index, feature.parameter_1
            ));
        }
    }
    for feature in rows
        .iter()
        .filter(|feature| feature.kind == 10 && feature.subtype == 22)
    {
        if !legacy_effect_tiers
            && crate::level_definition::WHIRLWIND_TIERS
                .get(usize::from(feature.parameter_1))
                .is_none()
        {
            return Err(format!(
                "authored Wind row {} has invalid tier {}",
                feature.index, feature.parameter_1
            ));
        }
    }
    for feature in rows.iter().filter(|feature| {
        feature.kind == 5 && matches!(feature.subtype, 0 | 1 | 2 | 4 | 9 | 14 | 19)
    }) {
        if feature.subtype == 19
            && mission
                .authored_stage_variable_for(*feature, stage_variable_count)
                .is_some()
            && !has_firefly_route(*feature)
        {
            return Err(format!(
                "authored Firefly row {} has no valid StageVar route",
                feature.index
            ));
        }
        if definition
            .authored_creature_max_life(feature.index)
            .is_none()
            && !(feature.subtype == 9 && definition.semantic_level().is_none())
        {
            return Err(format!(
                "authored class-5/model-{} row {} has no semantic maximum-life binding",
                feature.subtype, feature.index
            ));
        }
    }

    Ok(())
}

/// `sub_4A1E0` visits the authored table in index order, beginning at one.
/// Row zero is a sentinel even when it contains a matching nonzero type.
/// Consumed rows correspond to source records whose type has been cleared.
pub(crate) fn source_group_rows(
    features: &[AuthoredFeature],
    group: i16,
    consumed: &BTreeSet<u16>,
) -> Vec<AuthoredFeature> {
    let mut rows = features
        .iter()
        .copied()
        .filter(|feature| {
            feature.index != 0
                && usize::from(feature.index) < AUTHORED_FEATURE_COUNT
                && feature.kind != 0
                && feature.activation_group == group
                && !consumed.contains(&feature.index)
        })
        .collect::<Vec<_>>();
    rows.sort_unstable_by_key(|feature| feature.index);
    rows
}

/// Resolve a dispatch artifact in the artifact's order, retaining its raw
/// authored indices. Missing rows are ignored as in the source adapter.
pub(crate) fn resolve_dispatch_rows(
    features: &[AuthoredFeature],
    indices: &[u16],
) -> Vec<AuthoredFeature> {
    indices
        .iter()
        .filter_map(|index| {
            features
                .iter()
                .copied()
                .find(|feature| feature.index == *index)
        })
        .collect()
}

/// Select rows reached from a live class-11 producer. The fallback preserves
/// authored-table iteration order and the source's signed group conversion.
pub(crate) fn producer_group_rows(
    mission: &crate::mission_content::MissionContentSession,
    group: u16,
) -> Vec<AuthoredFeature> {
    let features = mission.authored_features();
    match mission.dispatch_group_rows(group) {
        Some(indices) => resolve_dispatch_rows(features, indices),
        None => features
            .iter()
            .copied()
            .filter(|feature| feature.activation_group == group.cast_signed())
            .collect(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AuthoredSpawnFamily {
    Builder,
    Villager,
    CastleDefender,
}

/// Admit class-5 families whose ordinary publisher is wired to a real
/// constructor, typed state binding, and scheduled source callback.
pub(crate) const fn has_family_constructor(class: u16, model: u16) -> bool {
    matches!((class, model), (5, 12) | (5, 13) | (5, 15))
}

pub(crate) const fn family(feature: AuthoredFeature) -> Option<AuthoredSpawnFamily> {
    if feature.kind != 5 {
        return None;
    }
    match feature.subtype {
        12 => Some(AuthoredSpawnFamily::Builder),
        13 => Some(AuthoredSpawnFamily::Villager),
        15 => Some(AuthoredSpawnFamily::CastleDefender),
        _ => None,
    }
}

/// Construct the family-owned source carrier after the publisher has consumed
/// this authored row. The resulting slot is left in the ordinary arena so the
/// remaining numeric source cursor can schedule its existing callback.
pub(crate) fn construct(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    runtime: &mut RuntimeSnapshot,
    feature: AuthoredFeature,
    max_life: u32,
    stage_index: Option<u8>,
) -> Result<Option<u16>, String> {
    let family = family(feature).ok_or_else(|| {
        format!(
            "authored row {} has no class-5 family constructor for {}/{}",
            feature.index, feature.kind, feature.subtype
        )
    })?;
    let source_slot = match family {
        AuthoredSpawnFamily::Builder | AuthoredSpawnFamily::Villager => {
            arena.allocate_authored_resident(feature, max_life, terrain)
        }
        AuthoredSpawnFamily::CastleDefender => {
            crate::native_world::creatures::creature_15::mc2::allocate_authored_route(
                arena,
                runtime,
                feature,
                max_life.cast_signed(),
                terrain,
                stage_index,
            )
        }
    };
    Ok(source_slot)
}

#[cfg(test)]
#[path = "authored_spawn_tests.rs"]
mod tests;
