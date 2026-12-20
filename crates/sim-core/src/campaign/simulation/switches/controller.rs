//! Read and update the two MC2 storage forms of a class-11 controller.
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    EntitySnapshot, AuthoredSwitchProducer, SourceAudioCallTag,
    countdown_switch::{
        self, ActivationBounds, ActivationObservations, ActivationRule, ActivationSound,
        ActivationStep, PlayerTransition,
    },
    mark_source_audio_call,
};
use crate::{FlightEvent, FlightWorld};

enum Carrier {
    Imported,
    Authored,
}

pub(super) struct Controller {
    slot: u16,
    carrier: Carrier,
    pub model: u8,
    pub rule: ActivationRule,
    pub group: u16,
    pub bounds: ActivationBounds,
    pub objective_stage: Option<u8>,
}

pub(super) fn record_bounds(row: &EntitySnapshot) -> ActivationBounds {
    let record = row.record_bytes();
    ActivationBounds {
        position: row.position,
        half_width: i16::from_le_bytes([record[88], record[89]]),
        half_depth: i16::from_le_bytes([record[90], record[91]]),
    }
}

impl Controller {
    pub fn resolve(arena: &SourceArena, slot: u16) -> Result<Self, String> {
        let (carrier, model, action, group, bounds, objective_stage) = if let Some(row) = arena
            .authored_switch_producers()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            let shape = countdown_switch::mc2::authored_shape(row.model, row.word_10);
            (
                Carrier::Authored,
                row.model,
                row.action,
                row.stage_tag,
                ActivationBounds {
                    position: row.position,
                    half_width: shape.half_width,
                    half_depth: shape.half_depth,
                },
                None,
            )
        } else {
            let row = arena
                .entities
                .get(usize::from(slot))
                .filter(|row| row.active && row.class == 11)
                .ok_or_else(|| format!("activation callback lost source slot {slot}"))?;
            (
                Carrier::Imported,
                row.model,
                row.action,
                row.source_id,
                record_bounds(row),
                u8::try_from(row.level_gate).ok(),
            )
        };
        if model != action {
            return Err(format!("activation slot {slot} has mismatched selector"));
        }
        let rule = countdown_switch::mc2::rule_for_selector(model)
            .ok_or_else(|| format!("activation slot {slot} has unsupported model {model}"))?;
        Ok(Self {
            slot,
            carrier,
            model,
            rule,
            group,
            bounds,
            objective_stage,
        })
    }

    fn authored_mut<'a>(
        &self,
        arena: &'a mut SourceArena,
    ) -> &'a mut AuthoredSwitchProducer {
        arena
            .objects
            .authored_switch_producers
            .iter_mut()
            .find(|row| row.source_entity_index == self.slot)
            .expect("resolved activation carrier")
    }

    /// Apply the rule's timer and pre-publication effects on the original carrier.
    pub fn visit(
        &self,
        arena: &mut SourceArena,
        terrain: &impl FlightWorld,
        observations: ActivationObservations,
        arming_ticks: i32,
    ) -> ActivationStep {
        let step = match self.carrier {
            Carrier::Authored => {
                self.authored_mut(arena)
                    .visit(self.rule, observations, arming_ticks)
            }
            Carrier::Imported => {
                let row = &mut arena.entities[usize::from(self.slot)];
                let mut timer = row.source_dword_10();
                let step = countdown_switch::step_activation(
                    self.rule,
                    row.phase,
                    &mut timer,
                    observations,
                    arming_ticks,
                );
                row.set_source_dword_10(timer);
                step
            }
        };
        if step.hide_before_visit {
            match self.carrier {
                Carrier::Authored => {
                    arena.complete_authored_switch_producer_slot(self.slot);
                }
                Carrier::Imported => arena.entities[usize::from(self.slot)].disable_drawing(),
            }
        }
        if step.follow_terrain {
            let mut position = self.bounds.position;
            position.z = terrain.ground_height(position);
            match self.carrier {
                Carrier::Authored => self.authored_mut(arena).position = position,
                Carrier::Imported => arena.entities[usize::from(self.slot)].set_position(position),
            }
        }
        step
    }

    /// Must run after synchronous group publication and before the scheduler's epilogue.
    pub fn finish_publication(&self, arena: &mut SourceArena, step: ActivationStep) {
        match self.carrier {
            Carrier::Authored => self.authored_mut(arena).finish_publication(step),
            Carrier::Imported => {
                let row = &mut arena.entities[usize::from(self.slot)];
                if let Some(timer) = step.timer_after_publication {
                    row.set_source_dword_10(timer);
                }
                if step.hide_after_visit {
                    row.disable_drawing();
                }
            }
        }
    }

    pub fn sound(
        &self,
        sound: ActivationSound,
        matching_human: Option<u16>,
    ) -> Option<FlightEvent> {
        match sound {
            ActivationSound::None => None,
            ActivationSound::Controller => {
                if self.model == 16 {
                    mark_source_audio_call(SourceAudioCallTag::CountdownSwitchModel16);
                } else if self.model == 17 {
                    mark_source_audio_call(SourceAudioCallTag::CountdownSwitchModel17);
                }
                Some(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::CountdownSwitch,
                    entity_index: self.slot,
                    player_index: -1,
                    sound_id: 41,
                })
            }
            ActivationSound::MatchingPlayer => Some(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ExitOverlap,
                entity_index: matching_human.expect("transition requires matching human"),
                player_index: -1,
                sound_id: 41,
            }),
        }
    }
}

pub(super) fn transfer_player(
    arena: &mut SourceArena,
    transition: PlayerTransition,
    player_slot: u16,
    portal_slot: u16,
) {
    let player = &mut arena.entities[usize::from(player_slot)];
    player.set_source_action(if transition == PlayerTransition::OrdinaryExit {
        12
    } else {
        11
    });
    player.set_source_byte_46(0);
    if portal_slot != 0
        && !arena.reveal_authored_class14_slot(portal_slot)
        && let Some(portal) = arena.entities.get_mut(usize::from(portal_slot))
    {
        portal.set_control_flags(portal.control_flags & !1);
    }
}
