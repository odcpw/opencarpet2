//! Gameplay geometry from MC2's original particle records. Artwork and its
//! replacement dimensions belong to presentation and never enter this lookup.
use super::{ParticleParameter, PresentationSelectors};
use crate::combat::area::Shape;

#[derive(Clone, Copy, Default)]
pub(crate) struct ParticleCollisionShapes<'a>(&'a [ParticleParameter]);

impl<'a> ParticleCollisionShapes<'a> {
    pub(crate) fn from_source(rows: &'a [ParticleParameter]) -> Self {
        Self(rows)
    }

    pub(crate) fn get(self, index: u16) -> Option<Shape> {
        self.0
            .get(usize::from(index))
            .map(ParticleParameter::collision_shape)
    }
}

impl ParticleParameter {
    pub(crate) fn collision_shape(&self) -> Shape {
        let half_width = (self.speed / 2) as i16;
        let half_height = (self.rotation_speed / 2) as i16;
        Shape {
            half_width,
            half_depth: half_width,
            vertical_offset: half_height,
            half_height,
        }
    }
}

impl PresentationSelectors {
    pub(crate) fn collision_shapes(&self) -> ParticleCollisionShapes<'_> {
        ParticleCollisionShapes::from_source(&self.particles)
    }
}
