//! Source terrain mutation adapter for authored effect visits.
use super::terrain::WorldTerrain;
use crate::{
    FlightWorld, Position, Tile,
    native_world::{MapType, SessionTerrain, TerrainPlanes},
};
use sim_definition::authored_world::{AuthoredTerrain, EnvironmentProfile};
use std::cell::Cell;

/// Copy on first mutation so ordinary impact frames continue borrowing the
/// authored planes directly. Each actual write uses the same MC2 terrain
/// operation and publishes its result before the next source cursor visit.
pub(super) struct AuthoredImpactTerrain<'a> {
    pub base: &'a AuthoredTerrain,
    pub changed: Option<AuthoredTerrain>,
    pub predicted: &'a Cell<Position>,
    pub environment: EnvironmentProfile,
    pub rng: u16,
}
impl AuthoredImpactTerrain<'_> {
    fn planes(&self) -> &AuthoredTerrain {
        self.changed.as_ref().unwrap_or(self.base)
    }
    fn view(&self) -> WorldTerrain<'_> {
        WorldTerrain {
            planes: self.planes(),
            predicted: self.predicted,
        }
    }
    pub(super) fn edit(
        &mut self,
        edit: impl FnOnce(&mut SessionTerrain) -> Result<(), String>,
    ) -> Result<(), String> {
        let old = self.planes();
        let had_shade = old.shade.is_some();
        let had_angles = old.angles.is_some();
        let had_ceiling = old.ceiling.is_some();
        let source = TerrainPlanes {
            terrain_types: old.material.clone(),
            ground_heights: old.ground.clone(),
            shading: old
                .shade
                .clone()
                .unwrap_or_else(|| vec![32; 65536].into_boxed_slice()),
            angles: old
                .angles
                .clone()
                .unwrap_or_else(|| vec![0; 65536].into_boxed_slice()),
            secondary_heights: old
                .ceiling
                .clone()
                .unwrap_or_else(|| vec![0; 65536].into_boxed_slice()),
            entity_indices: vec![0; 65536].into_boxed_slice(),
        };
        let map_type = match self.environment {
            EnvironmentProfile::Day => MapType::Day,
            EnvironmentProfile::Night => MapType::Night,
            EnvironmentProfile::Cave => MapType::Cave,
        };
        let mut source = SessionTerrain::from_planes(map_type, source, self.rng);
        edit(&mut source)?;
        if source.mutation_sequence() == 0 {
            return Ok(());
        }
        let next_rng = *source.disaster_parts().2;
        let p = source.planes();
        let mut world = self.planes().clone();
        world.material = p.terrain_types.clone();
        world.ground = p.ground_heights.clone();
        world.shade = (had_shade || p.shading.iter().any(|&v| v != 32)).then(|| p.shading.clone());
        world.angles = (had_angles || p.angles.iter().any(|&v| v != 0)).then(|| p.angles.clone());
        world.ceiling = had_ceiling.then(|| p.secondary_heights.clone());
        self.rng = next_rng;
        self.changed = Some(world);
        Ok(())
    }
}
impl FlightWorld for AuthoredImpactTerrain<'_> {
    fn source_predicted_position(&self) -> Position {
        self.predicted.get()
    }
    fn set_source_predicted_position(&self, p: Position) {
        self.predicted.set(p);
    }
    fn ground_height(&self, p: Position) -> i16 {
        self.view().ground_height(p)
    }
    fn ceiling_height(&self, p: Position) -> Option<i16> {
        self.view().ceiling_height(p)
    }
    fn material_mask(&self, p: Position) -> u32 {
        self.view().material_mask(p)
    }
    fn terrain_type(&self, p: Position) -> u8 {
        self.view().terrain_type(p)
    }
    fn angle_flags(&self, t: Tile) -> u8 {
        self.view().angle_flags(t)
    }
}
impl crate::world::effects::ImpactTerrain for AuthoredImpactTerrain<'_> {
    fn ambient(&mut self, x: u8, y: u8, from: u8, to: u8) -> Result<(), String> {
        self.edit(|terrain| {
            let (planes, map_type, _, sequence) = terrain.disaster_parts();
            crate::native_world::apply_ambient_material(planes, x, y, from, to, map_type)?;
            *sequence = sequence.wrapping_add(1);
            Ok(())
        })
    }
    fn deform(&mut self, position: Position, half_width: i16, delta: i16) -> Result<(), String> {
        self.edit(|terrain| {
            crate::world::terrain::disasters::deform_band(
                terrain, position, half_width, 0, 0, delta, true,
            );
            Ok(())
        })
    }
}

#[cfg(all(test, feature = "mc2"))]
mod tests {
    use super::*;
    use crate::{level_definition::EffectKind, world::effects::step_impact_row};

    #[test]
    fn impact_mutates_authored_planes_like_source_without_touching_package() {
        let source = AuthoredTerrain {
            ground: vec![20; 65536].into_boxed_slice(),
            material: vec![26; 65536].into_boxed_slice(),
            shade: None,
            angles: None,
            water: None,
            ceiling: None,
        };
        let original = source.clone();
        let predicted = Cell::new(Position { x: 0, y: 0, z: 0 });
        let position = Position {
            x: 2560,
            y: 2560,
            z: 640,
        };
        let row = super::super::effects::construct(7, 91, position, EffectKind::Impact, 2, 0);
        let mut authored_row = row.clone();
        let mut source_row = row;
        let mut authored = AuthoredImpactTerrain {
            base: &source,
            changed: None,
            predicted: &predicted,
            environment: EnvironmentProfile::Day,
            rng: 0,
        };
        let mut canonical = SessionTerrain::from_planes(
            MapType::Day,
            TerrainPlanes {
                terrain_types: source.material.clone(),
                ground_heights: source.ground.clone(),
                shading: vec![32; 65536].into_boxed_slice(),
                angles: vec![0; 65536].into_boxed_slice(),
                secondary_heights: vec![0; 65536].into_boxed_slice(),
                entity_indices: vec![0; 65536].into_boxed_slice(),
            },
            0,
        );
        let mut authored_pulses = Vec::new();
        let mut source_pulses = Vec::new();
        let authored_sound = step_impact_row(&mut authored_row, &mut authored, |pulse| {
            authored_pulses.push(pulse);
            Ok(0)
        })
        .unwrap();
        let source_sound = step_impact_row(&mut source_row, &mut canonical, |pulse| {
            source_pulses.push(pulse);
            Ok(0)
        })
        .unwrap();
        assert!(authored_sound && source_sound);
        assert_eq!(authored_pulses, source_pulses);
        assert_eq!(authored_row, source_row);
        let changed = authored
            .changed
            .expect("source material transition writes terrain");
        assert_ne!(changed.material, original.material);
        assert_eq!(changed.material, canonical.planes().terrain_types);
        assert_eq!(changed.ground, canonical.planes().ground_heights);
        assert_eq!(
            changed.angles.as_deref().unwrap(),
            canonical.planes().angles.as_ref()
        );
        assert_eq!(
            source, original,
            "immutable package planes remain untouched"
        );
    }
}
