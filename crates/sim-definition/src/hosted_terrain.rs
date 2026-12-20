//! Bounded authored terrain edits over a qualified campaign reset.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    DefinitionError, DefinitionErrorCode, DefinitionOperation, GameDefinition, Result, SemanticId,
    SemanticValue,
    authored_world::{AuthoredTerrain, PlayerStart, TerrainRegion},
};

const SIDE: usize = 256;
const CELLS: usize = SIDE * SIDE;
const MAX_REGIONS: usize = 32;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct HostedTerrainEdits {
    start: Option<PlayerStart>,
    regions: Vec<TerrainRegion>,
}

/// Source reset geometry admitted by the campaign adapter. The workspace
/// retains this context once. It is not part of any default definition hash.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HostedTerrainContext {
    pub package_sha256: String,
    pub terrain: AuthoredTerrain,
    pub protected: Box<[bool]>,
    pub default_start: PlayerStart,
}

pub(crate) fn invalid(path: &str, message: impl Into<String>) -> DefinitionError {
    DefinitionError::new(DefinitionErrorCode::InvalidSchema, path, message)
}

impl HostedTerrainEdits {
    pub fn player_start(&self) -> Option<PlayerStart> {
        self.start
    }

    pub(crate) fn apply(&mut self, operation: &DefinitionOperation) -> Result<()> {
        match operation {
            DefinitionOperation::SetPlayerStart { start } => self.start = Some(*start),
            DefinitionOperation::SetTerrainRegion { region } => self.regions.push(region.clone()),
            _ => return Err(invalid("world.terrain", "unsupported hosted terrain edit")),
        }
        self.verify()
    }

    pub(crate) fn verify(&self) -> Result<()> {
        let mut total = 0;
        if self.regions.len() > MAX_REGIONS {
            return Err(invalid("world.terrain", "too many terrain regions"));
        }
        for region in &self.regions {
            total += region_bounds(region)?.2 * usize::from(region.height);
            if total > 4 * CELLS || region.water.is_some() || region.materials.contains(&0) {
                return Err(invalid(
                    "world.terrain",
                    "Day campaign terrain edits require bounded dry ground and materials",
                ));
            }
        }
        if let Some(start) = self.start {
            crate::authored_world::validate_player_orientation(start)?;
        }
        Ok(())
    }

    pub(crate) fn read_target(edits: Option<&Self>, id: &SemanticId) -> Option<SemanticValue> {
        if id.as_str() == "world.player.start" {
            return Some(SemanticValue::Structured(
                serde_json::to_value(edits.and_then(|edits| edits.start)).ok()?,
            ));
        }
        let name = id.as_str().strip_prefix("world.terrain.x_")?;
        let (x, y) = name.split_once(".y_")?;
        let (x, y) = (x.parse::<u16>().ok()?, y.parse::<u16>().ok()?);
        let region = edits.and_then(|edits| {
            edits
                .regions
                .iter()
                .rev()
                .find(|region| region.origin.x == x && region.origin.y == y)
        });
        Some(SemanticValue::Structured(
            serde_json::to_value(region).ok()?,
        ))
    }
}

impl HostedTerrainContext {
    pub fn materialize(&self, definition: &GameDefinition) -> Result<AuthoredTerrain> {
        self.validate_extents()?;
        if !definition.artifacts().iter().any(|artifact| {
            artifact.id == "campaign.package" && artifact.sha256 == self.package_sha256
        }) {
            return Err(invalid(
                "world.terrain",
                "host terrain context does not match the campaign package",
            ));
        }

        let mut terrain = self.terrain.clone();
        let used: BTreeSet<_> = self.terrain.material.iter().copied().collect();
        let mut allowed = used.clone();
        for tile in definition.mc2_hosted_terrain_textures()?.keys() {
            if used.contains(tile) {
                return Err(invalid(
                    "world.terrain",
                    format!("authored material {tile} would replace an imported campaign material"),
                ));
            }
            allowed.insert(*tile);
        }
        let Some(edits) = definition
            .level_definition()
            .and_then(|level| level.hosted_terrain_edits())
        else {
            return Ok(terrain);
        };
        edits.verify()?;
        for region in &edits.regions {
            let (x, y, width, height) = region_bounds(region)?;
            for row in y..y + height {
                let first = row * SIDE + x;
                if (first..first + width)
                    .any(|cell| self.protected[cell] || self.terrain.material[cell] == 0)
                {
                    return Err(invalid(
                        "world.terrain",
                        "region overlaps protected owner terrain or water",
                    ));
                }
            }
        }
        apply_regions(&mut terrain, &edits.regions, &allowed)?;
        if !edits.regions.is_empty() {
            crate::terrain_shading::refresh_edited_shading(
                &mut terrain,
                &self.terrain.ground,
                true,
            );
        }
        let start = edits.start.unwrap_or(self.default_start);
        if edits.start.is_some() {
            let cell = usize::from(start.x >> 8) + SIDE * usize::from(start.y >> 8);
            if self.protected[cell] || terrain.material[cell] == 0 {
                return Err(invalid(
                    "world.player.start",
                    "start overlaps protected owner terrain or water",
                ));
            }
        }
        crate::authored_world::validate_player_start(&terrain, start)?;
        Ok(terrain)
    }

    fn validate_extents(&self) -> Result<()> {
        let terrain = &self.terrain;
        if self.protected.len() != CELLS
            || terrain.ground.len() != CELLS
            || terrain.material.len() != CELLS
            || terrain.shade.as_ref().is_none_or(|p| p.len() != CELLS)
            || terrain.angles.as_ref().is_none_or(|p| p.len() != CELLS)
            || terrain.water.is_some()
            || terrain.ceiling.is_some()
        {
            return Err(invalid(
                "world.terrain",
                "host terrain has invalid Day reset planes",
            ));
        }
        Ok(())
    }
}

fn region_bounds(region: &TerrainRegion) -> Result<(usize, usize, usize, usize)> {
    let width = usize::from(region.width);
    let height = usize::from(region.height);
    let x = usize::from(region.origin.x);
    let y = usize::from(region.origin.y);
    if width == 0 || height == 0 || x + width > SIDE || y + height > SIDE {
        return Err(invalid(
            "world.terrain",
            "invalid region bounds, planes or material binding",
        ));
    }
    Ok((x, y, width, height))
}

/// Apply the same admitted rectangle representation for hosted and standalone worlds.
pub(crate) fn apply_regions(
    terrain: &mut AuthoredTerrain,
    regions: &[TerrainRegion],
    allowed: &BTreeSet<u8>,
) -> Result<()> {
    let mut total = 0;
    for region in regions {
        let (x, y, width, height) = region_bounds(region)?;
        let cells = width * height;
        total += cells;
        if total > 4 * CELLS
            || region.heights.len() != cells
            || region.materials.len() != cells
            || region
                .materials
                .iter()
                .any(|material| !allowed.contains(material))
            || region
                .water
                .as_ref()
                .is_some_and(|water| water.len() != cells || water.iter().any(|v| *v > 1))
        {
            return Err(invalid(
                "world.terrain",
                "invalid region bounds, planes or material binding",
            ));
        }
        if region.water.is_some() && terrain.water.is_none() {
            terrain.water = Some(vec![0; CELLS].into_boxed_slice());
        }
        for row in 0..height {
            let dst = (y + row) * SIDE + x;
            let src = row * width;
            terrain.ground[dst..dst + width].copy_from_slice(&region.heights[src..src + width]);
            terrain.material[dst..dst + width].copy_from_slice(&region.materials[src..src + width]);
            if let Some((water, target)) = region.water.as_ref().zip(terrain.water.as_mut()) {
                target[dst..dst + width].copy_from_slice(&water[src..src + width]);
            }
        }
    }
    Ok(())
}
