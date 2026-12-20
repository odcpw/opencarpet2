//! Resolve switch predicates against the frozen source list and the current participants.
use super::controller::{Controller, record_bounds};
use crate::FlightState;
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    PlayerSnapshot, RuntimeSnapshot,
    countdown_switch::{ActivationBounds, ActivationRule, ActivationTarget, matching_target},
    source_target,
};

pub(super) struct SwitchPlayers<'a> {
    pub arena: &'a SourceArena,
    pub local: &'a FlightState,
    pub participants: &'a [PlayerSnapshot],
    pub runtime: &'a RuntimeSnapshot,
    pub current: source_target::Context<'a>,
}

pub(super) struct PlayerObservations {
    pub matching_human: Option<u16>,
    pub matching_participant: bool,
    pub completed_objective_owner: Option<u8>,
    pub completion: bool,
}

impl SwitchPlayers<'_> {
    pub fn observe(
        &self,
        controller: &Controller,
        frozen_slots: &[u16],
        player_order: &[usize],
        legacy_occupancy: bool,
        coop: bool,
    ) -> Result<PlayerObservations, String> {
        let bounds = controller.bounds;
        let expected = controller.rule.expected_overlap().unwrap_or(true);
        let matching_human = if legacy_occupancy {
            // Recorded prefixes may have selected a raw player shadow at a reused Castle slot.
            matching_target(
                bounds,
                expected,
                frozen_slots
                    .iter()
                    .copied()
                    .filter(|slot| {
                        self.arena
                            .entities
                            .get(usize::from(*slot))
                            .is_some_and(|entity| entity.model == 0)
                    })
                    .filter_map(|slot| self.raw_target(slot)),
            )
        } else {
            self.matching_current_human(bounds, expected, frozen_slots)?
        };
        let matching_participant = matching_target(
            bounds,
            expected,
            self.participants
                .iter()
                .enumerate()
                .filter(|&(index, player)| {
                    (index < usize::from(self.runtime.player_count)
                        && player.slot < self.runtime.player_count)
                        || (coop
                            && !player.is_ai
                            && player.entity_index != 0
                            && usize::from(player.slot) == index)
                })
                .filter_map(|(_, player)| self.raw_target(player.entity_index)),
        )
        .is_some();
        let completed_objective_owner = controller
            .objective_stage
            .filter(|_| controller.model == 32)
            .and_then(|stage| {
                crate::campaign::objectives::completed_switch_owner(
                    &self.runtime.objectives,
                    self.runtime.stage_index,
                    stage,
                )
            });
        let completion = if controller.rule == ActivationRule::LevelComplete && coop {
            !frozen_slots.is_empty()
                && self.runtime.objectives.first().is_some_and(|objective| objective.is_level_end != 0)
        } else if controller.rule == ActivationRule::LevelComplete {
            frozen_slots.iter().copied().any(|slot| {
                self.arena
                    .entities
                    .get(usize::from(slot))
                    .is_some_and(|row| row.model == 0)
                    && player_order
                        .iter()
                        .filter_map(|index| self.participants.get(*index))
                        .any(|player| {
                            player.entity_index == slot
                                && self
                                    .runtime
                                    .objectives
                                    .get(usize::from(player.player_color_index()))
                                    .is_some_and(|objective| objective.is_level_end != 0)
                        })
            })
        } else {
            completed_objective_owner.is_some()
        };
        Ok(PlayerObservations {
            matching_human,
            matching_participant,
            completed_objective_owner,
            completion,
        })
    }

    fn raw_target(&self, slot: u16) -> Option<ActivationTarget> {
        let row = self.arena.entities.get(usize::from(slot))?;
        let mut bounds = record_bounds(row);
        if slot == self.local.entity_index {
            bounds.position = self.local.position;
        }
        Some(ActivationTarget {
            source_slot: slot,
            bounds,
        })
    }

    fn matching_current_human(
        &self,
        bounds: ActivationBounds,
        expected: bool,
        frozen_slots: &[u16],
    ) -> Result<Option<u16>, String> {
        // Slot membership and order are frozen. Each occupant is read live, including
        // a player who died during this pass. Validate all eligible shapes before selection.
        let mut humans = Vec::new();
        for &slot in frozen_slots {
            let Some(view) = source_target::read(self.arena, self.current, slot)? else {
                continue;
            };
            if view.class != 3 || view.model != 0 {
                continue;
            }
            let shape = view.collision.ok_or_else(|| {
                format!("switch target human {slot} has no current source collision axes")
            })?;
            humans.push(ActivationTarget {
                source_slot: slot,
                bounds: ActivationBounds {
                    position: if slot == self.local.entity_index {
                        self.local.position
                    } else {
                        view.position
                    },
                    half_width: shape.half_width,
                    half_depth: shape.half_depth,
                },
            });
        }
        Ok(matching_target(bounds, expected, humans))
    }
}
