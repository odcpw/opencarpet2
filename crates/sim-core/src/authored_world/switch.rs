//! Authored area-entry switch using the shared source activation kernel.
use crate::native_world::countdown_switch::{
    ActivationBounds, ActivationObservations, ActivationRule, ActivationStep, ActivationTarget,
    matching_target, step_activation,
};
use crate::{FlightWorld, Position};
use sim_definition::{SemanticId, level_definition::LevelEntityId};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct AreaEntry {
    pub id: LevelEntityId,
    pub group: SemanticId,
    pub position: Position,
    pub extent: i16,
    pub phase: u8,
    pub fired: bool,
    timer: i32,
}
impl AreaEntry {
    pub fn new(
        id: LevelEntityId,
        group: SemanticId,
        position: Position,
        extent_tiles: u16,
        slot: u16,
    ) -> Self {
        Self {
            id,
            group,
            position,
            extent: extent_tiles.wrapping_shl(8) as i16,
            phase: slot as u8,
            fired: false,
            timer: 0,
        }
    }
    /// Prepare a source visit. Publish the returned group before calling
    /// `finish`, so the synchronous scan precedes controller hiding.
    pub fn prepare<W: FlightWorld>(
        &mut self,
        world: &W,
        player: Position,
        player_slot: u16,
    ) -> ActivationStep {
        let bounds = ActivationBounds {
            position: self.position,
            half_width: self.extent,
            half_depth: self.extent,
        };
        let player = ActivationTarget {
            source_slot: player_slot,
            bounds: ActivationBounds {
                position: player,
                half_width: 121,
                half_depth: 121,
            },
        };
        let matching_human = matching_target(bounds, true, [player]).is_some();
        let step = step_activation(
            ActivationRule::AreaEntry,
            self.phase,
            &mut self.timer,
            ActivationObservations {
                matching_human,
                ..Default::default()
            },
            0,
        );
        if step.follow_terrain {
            self.position.z = world.ground_height(self.position);
        }
        step
    }
    /// Apply the post-publication hide and the source common phase epilogue.
    pub fn finish(&mut self, step: ActivationStep) {
        if step.hide_after_visit {
            self.fired = true;
        }
        self.phase = self.phase.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tile;
    struct Flat;
    impl FlightWorld for Flat {
        fn ground_height(&self, _: Position) -> i16 {
            512
        }
        fn ceiling_height(&self, _: Position) -> Option<i16> {
            None
        }
        fn material_mask(&self, _: Position) -> u32 {
            2
        }
        fn angle_flags(&self, _: Tile) -> u8 {
            0
        }
    }
    #[test]
    fn area_entry_uses_source_phase_and_strict_xy_boundary() {
        let position = Position {
            x: 10_000,
            y: 10_000,
            z: 0,
        };
        let mut switch = AreaEntry::new(
            LevelEntityId::parse("entity.switch").unwrap(),
            SemanticId::parse("group.reward").unwrap(),
            position,
            1,
            8,
        );
        let boundary = Position {
            x: 10_000 + 256 + 121,
            ..position
        };
        let miss = switch.prepare(&Flat, boundary, 1);
        assert!(miss.publication.is_none() && miss.follow_terrain);
        assert_eq!(switch.position.z, 512);
        switch.finish(miss);
        let inside = Position {
            x: boundary.x - 1,
            z: 4000,
            ..boundary
        };
        for _ in 0..7 {
            let step = switch.prepare(&Flat, inside, 1);
            assert!(step.publication.is_none());
            switch.finish(step);
        }
        let fire = switch.prepare(&Flat, inside, 1);
        assert!(fire.publication.is_some());
        assert!(!switch.fired, "group publication precedes hiding");
        switch.finish(fire);
        assert!(switch.fired);
    }
}
