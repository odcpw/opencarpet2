//! Edits to an imported campaign use its existing owner bindings.
use crate::{DefinitionError, DefinitionErrorCode, GameDefinition, Result};

pub(crate) fn apply(
    definition: &GameDefinition,
    operations: &[crate::DefinitionOperation],
    revision: u64,
) -> Result<GameDefinition> {
    fn invalid(path: &str, message: impl Into<String>) -> DefinitionError {
        DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, message)
    }
    let level = definition
        .level_definition()
        .ok_or_else(|| invalid("world.level_definition", "level missing"))?;
    use crate::DefinitionOperation;
    let mut class_operations = Vec::new();
    let mut asset_operations = Vec::new();
    let mut terrain_operations = Vec::new();
    let mut spell_operations = Vec::new();
    let mut spell_power_operations = Vec::new();
    let mut wizard_classes = level.wizard_classes();
    let mut candidate = definition.clone();
    let mut visual_seen = false;
    for operation in operations {
        match operation {
            DefinitionOperation::SetMc2GoatVisual { asset, .. } => {
                if visual_seen {
                    return Err(invalid(
                        crate::mc2_presentation::MC2_GOAT_VISUAL_SLOT,
                        "Goat visual is bound twice",
                    ));
                }
                visual_seen = true;
                candidate = candidate.with_mc2_goat_visual(asset.clone(), revision)?;
            }
            DefinitionOperation::ImportAuthoredAsset { .. }
            | DefinitionOperation::BindAuthoredAsset { .. } => {
                asset_operations.push(operation.clone());
            }
            DefinitionOperation::SetPlayerStart { .. }
            | DefinitionOperation::SetTerrainRegion { .. } => terrain_operations.push(operation),
            DefinitionOperation::SetSpellManaCost {
                spell,
                tier,
                mana_cost,
            } => {
                spell_operations.push((*spell, *tier, *mana_cost));
            }
            DefinitionOperation::SetSpellPower { spell, tier, power } => {
                spell_power_operations.push((*spell, *tier, *power));
            }
            DefinitionOperation::SetWizardClass { kind, properties } => {
                wizard_classes
                    .set(*kind, *properties)
                    .map_err(|message| invalid(kind.class_target(), message))?;
            }
            _ => class_operations.push(operation.clone()),
        }
    }
    if !class_operations.is_empty() {
        let level_candidate = level
            .with_owner_creature_operations(&class_operations)
            .map_err(|message| invalid("world.classes", message))?;
        level_candidate
            .verify_session_reset_variant_of(level)
            .map_err(|message| invalid("world.placements", message))?;
        candidate.level_definition = Some(level_candidate);
    }
    candidate
        .level_definition
        .as_mut()
        .expect("campaign level")
        .bind_wizard_classes(wizard_classes)
        .map_err(|message| invalid("world.wizard_class", message))?;
    if !terrain_operations.is_empty() {
        let mut level = candidate.level_definition.take().expect("campaign level");
        for operation in terrain_operations {
            level.apply_hosted_terrain_operation(operation)?;
        }
        candidate.level_definition = Some(level);
    }
    if !spell_operations.is_empty() {
        let level = candidate.level_definition.as_mut().expect("campaign level");
        for (spell, tier, mana_cost) in spell_operations {
            level
                .set_spell_mana_cost(spell, tier, mana_cost)
                .map_err(|message| invalid("world.spell_mana_costs", message))?;
        }
    }
    if !spell_power_operations.is_empty() {
        let level = candidate.level_definition.as_mut().expect("campaign level");
        for (spell, tier, power) in spell_power_operations {
            level
                .spell_powers_mut()
                .set(spell, tier, power)
                .map_err(|message| invalid("world.spell_powers", message))?;
        }
    }
    if !asset_operations.is_empty() {
        candidate.mc2_imported_presentation = Some(
            crate::mc2_presentation::ImportedPresentation::apply(&candidate, &asset_operations)?,
        );
    }
    candidate.verify_mc2_creature_class_sprites()?;
    candidate.revision = revision;
    candidate.definition_hash = candidate.compute_hash();
    Ok(candidate)
}
