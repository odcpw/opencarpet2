//! Semantic placement constructors used by both package families.
use super::*;

#[must_use]
pub const fn creature_entity_definition(
    id: LevelEntityId,
    kind: CreatureKind,
    position: TilePosition,
    activation_group: Option<ActivationGroupId>,
    position_access: LevelEntityPositionAccess,
    max_life: u32,
    max_life_access: LevelEntityParameterAccess,
) -> LevelEntityDefinition {
    LevelEntityDefinition::new(
        id,
        LevelEntityKind::Creature(kind),
        position,
        activation_group,
        position_access,
        None,
        Some(CreatureHealthDefinition::new(max_life, max_life_access)),
        None,
        None,
        None,
    )
}

#[must_use]
pub const fn entity_definition_with_position_access(
    id: LevelEntityId,
    kind: LevelEntityKind,
    position: TilePosition,
    activation_group: Option<ActivationGroupId>,
    position_access: LevelEntityPositionAccess,
) -> LevelEntityDefinition {
    LevelEntityDefinition::new(
        id,
        kind,
        position,
        activation_group,
        position_access,
        None,
        None,
        None,
        None,
        None,
    )
}

#[must_use]
pub const fn area_entry_trigger_entity_definition(
    id: LevelEntityId,
    position: TilePosition,
    activation_group: Option<ActivationGroupId>,
    position_access: LevelEntityPositionAccess,
    overlap_extent_tiles: u16,
    overlap_extent_tiles_access: LevelEntityParameterAccess,
) -> LevelEntityDefinition {
    LevelEntityDefinition::new(
        id,
        LevelEntityKind::Switch(crate::level_definition::SwitchKind::AreaEntryTrigger),
        position,
        activation_group,
        position_access,
        None,
        None,
        None,
        None,
        Some(SwitchOverlapDefinition::new(
            overlap_extent_tiles,
            overlap_extent_tiles_access,
        )),
    )
}
