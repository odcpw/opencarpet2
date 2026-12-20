//! Place semantic spell pickups in an owner campaign's source arena.

use super::mc2_spell_catalog::mc2_spell_family;
use crate::{
    level_definition::{LevelDefinition, LevelEntityDefinition, LevelEntityKind, SpellKind},
    mission_content::authored_feature::{AUTHORED_FEATURE_COUNT, AuthoredFeature},
    native_world::{Mc2LiveState, ParticleParameter},
};

pub(super) fn hosted_records(
    level: &LevelDefinition,
) -> impl Iterator<Item = Result<(u16, &LevelEntityDefinition, SpellKind), String>> {
    level.hosted_placements().enumerate().filter_map(|(ordinal, placement)| {
        let LevelEntityKind::SpellPickup(kind) = placement.kind() else {
            return None;
        };
        // Hosted rows occupy an index range outside the retail feature table.
        Some(u16::try_from(AUTHORED_FEATURE_COUNT + ordinal)
            .map(|index| (index, placement, kind))
            .map_err(|_| "hosted spell placement index exceeds source width".to_owned()))
    })
}

pub(super) fn materialize_hosted(
    live: &mut Mc2LiveState,
    level: &LevelDefinition,
    particles: &[ParticleParameter],
) -> Result<(), String> {
    for placement in hosted_records(level) {
        let (index, placement, kind) = placement?;
        let family =
            mc2_spell_family(kind).ok_or("hosted spell has no original class-15 family")?;
        let position = placement.position();
        let feature = AuthoredFeature {
            index,
            kind: 15,
            subtype: i16::from(family),
            tile_x: position.x,
            tile_y: position.y,
            activation_group: 0,
            word_10: 0,
            stage_tag: 1,
            parameter_1: 0,
            parameter_2: 0,
            parameter_3: 0,
        };
        live.shared_spells
            .materialize_authored_spell_pickup(&mut live.arena, feature, &live.terrain, particles)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                format!(
                    "could not allocate hosted spell pickup {}",
                    placement.id().as_str()
                )
            })?;
    }
    Ok(())
}
