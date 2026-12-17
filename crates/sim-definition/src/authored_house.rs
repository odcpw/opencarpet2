//! Package-authored BUILD footprint for the terminal standalone House.
use crate::{
    DefinitionError, DefinitionErrorCode, Result,
    level_definition::{
        BuildingKind, HouseConstructionDefinition, LevelDefinition, LevelEntityDefinition,
        LevelEntityId, LevelEntityKind, LevelEntityParameterAccess, LevelEntityPositionAccess,
        TilePosition,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The source House constructor currently consumes a 5×5 array of two-byte
/// BUILD cells. Each cell is `[topology, height]`; `255` retains the source
/// sentinel meaning. The enclosing authored manifest supplies content identity.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredHouseFootprint {
    pub cells: [[u8; 2]; Self::WIDTH as usize * Self::HEIGHT as usize],
}

impl AuthoredHouseFootprint {
    pub const WIDTH: u8 = 5;
    pub const HEIGHT: u8 = 5;

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.cells.iter().all(|cell| *cell == [255, 255]) {
            return Err("House BUILD footprint must contain at least one active cell".into());
        }
        Ok(())
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.cells.iter().flatten().copied().collect()
    }
}

pub(crate) const SPRITE_SLOT: &str = "presentation.building.house.sprite";

pub(crate) fn is_house(row: &LevelEntityDefinition) -> bool {
    row.kind() == LevelEntityKind::Building(BuildingKind::House)
}

pub(crate) fn placement(
    id: LevelEntityId,
    position: TilePosition,
    scalar: u16,
    visits: u16,
) -> LevelEntityDefinition {
    LevelEntityDefinition::new(
        id,
        LevelEntityKind::Building(BuildingKind::House),
        position,
        None,
        LevelEntityPositionAccess::SessionReset,
        None,
        None,
        None,
        Some(HouseConstructionDefinition::new(
            scalar,
            LevelEntityParameterAccess::SessionReset,
            visits,
            LevelEntityParameterAccess::SessionReset,
        )),
        None,
    )
}

pub(crate) fn validate_footprints(
    level: &LevelDefinition,
    footprints: &BTreeMap<LevelEntityId, AuthoredHouseFootprint>,
    has_sprite: bool,
    material_ids: &[u8],
) -> Result<()> {
    let invalid = |path: &str, reason: &str| {
        DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, reason)
    };
    let mut count = 0;
    for entity in level
        .entities()
        .iter()
        .filter(|row| is_house(row))
    {
        let id = entity.id();
        if !material_ids.contains(&1) {
            return Err(invalid(
                id.as_str(),
                "House terrain requires construction material 1",
            ));
        }
        if !has_sprite {
            return Err(invalid(
                id.as_str(),
                "House requires a bound presentation.building.house.sprite",
            ));
        }
        let config = entity
            .house_construction()
            .ok_or_else(|| invalid(id.as_str(), "House lacks construction properties"))?;
        if !(1..=256).contains(&config.construction_visits())
            || !(1..=256).contains(&config.default_construction_visits())
        {
            return Err(invalid(
                id.as_str(),
                "House construction visits must be in 1..=256",
            ));
        }
        let footprint = footprints
            .get(id)
            .ok_or_else(|| invalid(id.as_str(), "House lacks a BUILD footprint"))?;
        footprint
            .validate()
            .map_err(|error| invalid(id.as_str(), &error))?;
        count += 1;
    }
    if count != footprints.len() {
        return Err(invalid(
            "world.house_footprints",
            "footprint must belong to an admitted House",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_rejects_wrong_extent_and_empty_topology() {
        let short = serde_json::json!({ "cells": vec![[1, 8]; 24] });
        assert!(serde_json::from_value::<AuthoredHouseFootprint>(short).is_err());
        assert!(
            AuthoredHouseFootprint {
                cells: [[255, 255]; 25]
            }
            .validate()
            .is_err()
        );
        let mut cells = [[255, 255]; 25];
        cells[12] = [1, 8];
        let footprint = AuthoredHouseFootprint { cells };
        assert!(footprint.validate().is_ok());
        assert_eq!(&footprint.bytes()[24..26], &[1, 8]);
    }
}
