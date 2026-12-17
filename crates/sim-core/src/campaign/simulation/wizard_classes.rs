//! Bind published class fields to the captured participant before the reset is sealed.
use super::Mc2Simulation;
use crate::level_definition::{PlayerKind, PlayerLifecycleProperties, WizardClasses};

impl Mc2Simulation {
    pub(super) fn wizard_lifecycle(&self, kind: PlayerKind) -> PlayerLifecycleProperties {
        self.session
            .definition
            .wizard_classes()
            .get(kind)
            .lifecycle()
    }

    pub(crate) fn bind_captured_wizard_classes(&mut self, classes: WizardClasses) {
        if classes.is_empty() {
            return;
        }
        let live = &mut self.session.state.live;
        let affected = live
            .core
            .players
            .iter()
            .filter_map(|participant| {
                let slot = participant.entity_index;
                let kind = if participant.is_ai {
                    PlayerKind::Rival
                } else {
                    PlayerKind::Human
                };
                let binding = classes.get(kind);
                live.arena
                    .entities
                    .get(usize::from(slot))
                    .filter(|actor| {
                        actor.active
                            && actor.index == slot
                            && actor.class == 3
                            && matches!(actor.model, 0 | 1)
                    })
                    .filter(|_| !binding.is_empty())
                    .map(|_| (slot, kind, binding))
            })
            .collect::<Vec<_>>();
        for &(slot, _, binding) in &affected {
            if let Some(base) = binding.base_mana_capacity {
                live.arena.objects.bind_wizard_mana_base(slot, base);
            }
        }
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
        for (slot, kind, binding) in affected {
            let actor = &mut live.arena.entities[usize::from(slot)];
            if let Some(maximum) = binding.max_life {
                let life = if actor.life == actor.max_life {
                    maximum
                } else {
                    actor.life.min(maximum)
                };
                actor.set_max_life(maximum);
                actor.set_life(life);
            }
            let filled = actor.mana == actor.max_mana;
            if binding.base_mana_capacity.is_some() {
                actor.set_max_mana(live.arena.objects.owner_max_mana_capacity(slot));
            }
            let default_mana = if filled && binding.base_mana_capacity.is_some() {
                actor.max_mana
            } else {
                actor.mana
            };
            if binding.initial_mana.is_some() || binding.base_mana_capacity.is_some() {
                actor.set_mana(
                    binding
                        .initial_mana
                        .unwrap_or(default_mana)
                        .min(actor.max_mana),
                );
            }
            let actor = &live.arena.entities[usize::from(slot)];
            live.shared_spells.sync_player_entity_from_authority(actor);
            if slot == live.core.state.entity_index {
                live.player_life = actor.life;
                live.shared_spells.bind_local_wizard_mana(actor.mana);
                live.shared_spells
                    .sync_typed_spell_parent_caches_from_player_entity();
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = actor.mana;
                }
            }
            if kind == PlayerKind::Rival
                && let Some(rival) = live.rival_wizards.get_mut_in_arena(&live.arena, slot)
            {
                rival.bind_wizard_resources(actor);
            }
        }
    }
}
