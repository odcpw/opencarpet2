//! Package-owned terrain sampled by the same fixed-point flight and contact code as MC2.
use sim_definition::terrain_geometry::{interpolate_cave, interpolate_ground, material_mask};
use crate::{FlightWorld, Position, Tile};
use sim_definition::authored_world::AuthoredTerrain;
use std::cell::Cell;

#[derive(Debug)]
pub(super) struct WorldTerrain<'a> {
    pub planes: &'a AuthoredTerrain,
    pub predicted: &'a Cell<Position>,
}

impl WorldTerrain<'_> {
    fn index(position: Position) -> usize {
        usize::from(position.x >> 8) + 256 * usize::from(position.y >> 8)
    }
}

impl FlightWorld for WorldTerrain<'_> {
    fn source_predicted_position(&self) -> Position {
        self.predicted.get()
    }

    fn set_source_predicted_position(&self, position: Position) {
        self.predicted.set(position);
    }

    fn ground_height(&self, position: Position) -> i16 {
        interpolate_ground(&self.planes.ground, position.x, position.y) as i16
    }

    fn ceiling_height(&self, position: Position) -> Option<i16> {
        self.planes
            .ceiling
            .as_ref()
            .map(|plane| interpolate_cave(plane, position.x, position.y) as i16)
    }

    fn material_mask(&self, position: Position) -> u32 {
        if self
            .planes
            .water
            .as_ref()
            .is_some_and(|plane| plane[Self::index(position)] != 0)
        {
            1
        } else {
            material_mask(self.terrain_type(position))
        }
    }

    fn terrain_type(&self, position: Position) -> u8 {
        self.planes.material[Self::index(position)]
    }

    fn angle_flags(&self, tile: Tile) -> u8 {
        self.planes.angles.as_ref().map_or(0, |plane| {
            plane[usize::from(tile.y) * 256 + usize::from(tile.x)]
        })
    }
}

impl crate::native_world::creatures::bee::BeeTerrain for WorldTerrain<'_> {
    fn has_cave_geometry(&self) -> bool {
        self.planes.ceiling.is_some()
    }
}
