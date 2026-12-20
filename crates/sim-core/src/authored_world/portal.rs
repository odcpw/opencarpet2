//! Authored portal: shared secret-entry activation and exit sequence.
use crate::native_world::countdown_switch::{
    ActivationBounds, ActivationObservations, ActivationRule, ActivationTarget, matching_target,
    step_activation,
};
use crate::world::portals::LevelExitSequence;
use crate::{FlightContext, FlightProfile, FlightState, FlightWorld, Position};
use sim_definition::{level_definition::LevelEntityId, runtime_flow::SemanticLevelId};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct SecretPortal {
    pub id: LevelEntityId,
    pub destination: SemanticLevelId,
    pub position: Position,
    pub phase: u8,
    pub sequence: LevelExitSequence,
}

impl SecretPortal {
    pub fn new(
        id: LevelEntityId,
        destination: SemanticLevelId,
        position: Position,
        slot: u16,
    ) -> Self {
        Self {
            id,
            destination,
            position,
            phase: slot as u8,
            sequence: LevelExitSequence::default(),
        }
    }

    pub fn visit<W: FlightWorld>(&mut self, world: &W, player: Position, alive: bool, slot: u16) {
        if self.sequence.active || self.sequence.complete {
            return;
        }
        let bounds = ActivationBounds {
            position: self.position,
            half_width: 256,
            half_depth: 256,
        };
        let target = ActivationTarget {
            source_slot: super::PLAYER,
            bounds: ActivationBounds {
                position: player,
                half_width: 121,
                half_depth: 121,
            },
        };
        let step = step_activation(
            ActivationRule::SecretEntry,
            self.phase,
            &mut 0,
            ActivationObservations {
                matching_human: alive && matching_target(bounds, true, [target]).is_some(),
                ..Default::default()
            },
            0,
        );
        if step.follow_terrain {
            self.position.z = world.ground_height(self.position);
        }
        if step.transition.is_some() {
            self.sequence.start(slot, slot);
        }
        self.phase = self.phase.wrapping_add(1);
    }

    pub fn advance<W: FlightWorld>(
        &mut self,
        world: &W,
        profile: FlightProfile,
        player: &mut FlightState,
        context: &mut FlightContext,
    ) -> Vec<crate::world::portals::LevelExitEffect> {
        self.sequence
            .advance_secret(world, profile, player, context, Some(self.position))
    }
}
