//! Projectile and field holder callbacks in the MC2 slot walk.
use crate::campaign::dispatch::ExistingHandler;
use crate::level_definition::SpellKind;
#[cfg(test)]
use super::{CREATURE17_TRACE, MeteorLaunchReceipt, SourceSpellLaunchReceipt};
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    ArenaObjectKind, CampaignSpellState, EntitySpecialRelation, Mc2Simulation,
    PLAYER_LEGACY_RECORD_BYTES, ParticleParameter, PhysicalSpellActionRole, PlayerSnapshot,
    SessionTerrain, area_damage, cave_spells, creatures::rival_wizards::RivalWizardRoster,
    disaster_spells, field_spells, late_spells, lightning, meteor, physical_spell_action,
    summon_army, support_spells,
};
use crate::{FlightState, SpellFireContext};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum HolderStorage {
    Imported,
    Dynamic,
}

impl Mc2Simulation {
    /// Both imported and newly allocated holders use the same MC2 active action.
    /// Their surrounding slot visitors retain ownership of pickup and phase handling.
    pub(super) fn visit_active_effect_holder(
        &mut self,
        pass: u8,
        slot: u16,
        storage: HolderStorage,
    ) -> Result<bool, String> {
        let Some(holder) = self.session.state.live.shared_spells.pickup(slot) else {
            return Ok(false);
        };
        let family = holder.model;
        if physical_spell_action(family, PhysicalSpellActionRole::Active) != Some(holder.action) {
            return Ok(false);
        }
        match family {
            // A dynamically allocated Army holder follows its existing arena callback.
            19 if storage == HolderStorage::Dynamic => return Ok(false),
            7 | 9 | 13..=24 => {
                self.step_projectile_spell_holder_source_slot(slot)?;
                if storage == HolderStorage::Dynamic
                    || family == 19
                    || !self.session.replay_policy.legacy_economy_audio
                {
                    self.append_new_economy_events(pass, slot);
                }
            }
            25 => {
                let live = &mut self.session.state.live;
                cave_spells::step_holder(
                    &mut live.shared_spells,
                    &mut live.arena,
                    &mut live.core,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    slot,
                )?;
            }
            5 | 6 | 8 | 10 | 11 | 12 => {
                if matches!(family, 5 | 8 | 10) {
                    self.validate_status_holder_owner(slot)?;
                }
                let live = &mut self.session.state.live;
                let feedback = support_spells::step_source_slot(
                    &mut live.shared_spells,
                    &mut live.arena,
                    &mut live.core,
                    slot,
                    Some(
                        area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                            .with_collision_shapes(self.session.definition.collision_shapes()),
                    ),
                )?;
                live.player_life = live.shared_spells.player_entity.life;
                self.commit_support_parent_feedback(feedback);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

pub(super) struct ProjectileHolders<'a> {
    pub spells: &'a mut CampaignSpellState,
    pub arena: &'a mut SourceArena,
    pub terrain: &'a mut SessionTerrain,
    pub particles: &'a [ParticleParameter],
    pub rivals: &'a RivalWizardRoster,
    pub player: &'a FlightState,
    pub players: &'a mut [PlayerSnapshot],
    pub fire: &'a mut Option<SpellFireContext>,
}

impl ProjectileHolders<'_> {
    pub(super) fn step(&mut self, source_slot: u16) -> Result<(), String> {
        let parent_slot = self
            .spells
            .pickup(source_slot)
            .ok_or("Meteor source holder disappeared")?
            .source_spell_parent_entity_index();
        let current_global_a4 = self
            .spells
            .pickup(source_slot)
            .is_some_and(|holder| matches!(holder.model, 19..=24))
            && self
                .arena
                .entities
                .get(usize::from(parent_slot))
                .is_some_and(|parent| {
                    parent.special_relation == EntitySpecialRelation::GlobalSpecialState
                });
        let owner = self
            .spells
            .players
            .iter()
            .find(|player| player.entity_index == parent_slot);
        let auxiliary = owner.and_then(PlayerSnapshot::type_str_164_auxiliary);
        let (aim_yaw, aim_pitch) = if current_global_a4 {
            let input = self.spells.global_special_state;
            (input.input_yaw, input.input_pitch)
        } else if parent_slot == self.spells.player_entity.index {
            let aim = self.spells.beyond_sight_auxiliary();
            (aim.next_entity, aim.entity_index2)
        } else {
            owner
                .and_then(|player| {
                    player
                        .record
                        .get(PLAYER_LEGACY_RECORD_BYTES + 24..PLAYER_LEGACY_RECORD_BYTES + 28)
                })
                .map_or((0, 0), |bytes| {
                    (
                        i16::from_le_bytes([bytes[0], bytes[1]]),
                        i16::from_le_bytes([bytes[2], bytes[3]]),
                    )
                })
        };
        let castle_mana = if current_global_a4 {
            let slot = self.spells.global_special_state.castle_entity_index;
            (slot != 0)
                .then(|| {
                    self.arena
                        .castle_at(slot)
                        .map(|castle| castle.mana)
                        .or_else(|| {
                            self.arena
                                .entities
                                .get(usize::from(slot))
                                .map(|row| row.mana)
                        })
                })
                .flatten()
        } else {
            self.arena
                .castle_for_owner(parent_slot)
                .map(|castle| castle.mana)
        };
        let input = meteor::CastInput {
            aim_yaw,
            aim_pitch,
            auxiliary_byte: if current_global_a4 {
                self.spells.global_special_state.cast_auxiliary
            } else {
                auxiliary.map_or(0, |aux| aux.byte_0x154_340)
            },
            castle_mana,
        };
        let family = self.spells.pickup(source_slot).map(|holder| holder.model);
        let clear_player_aux = if family == Some(22) {
            // The six spheres are ordinary arena births, not a single
            // projectile. Their callbacks run through the normal slot cursor.
            late_spells::step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                input,
            )?;
            None
        } else if family == Some(23) {
            crate::native_world::magic_mine_spell::step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                input,
            )?
            .clear_player_aux
        } else if family == Some(24) {
            crate::native_world::alliance_spell::step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                input,
            )?
            .clear_player_aux
        } else if family == Some(19) {
            let input = summon_army::CastInput {
                map_type: self.terrain.map_type(),
                aim_yaw,
                aim_pitch,
                auxiliary_byte: input.auxiliary_byte,
                castle_mana,
            };
            let outcome = summon_army::step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                input,
                crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES,
            )?;
            if let Some((event_slot, sound)) = outcome.sound {
                self.arena
                    .prepare_sound(event_slot, event_slot, -1, u16::from(sound));
            }
            outcome.clear_player_aux
        } else if matches!(family, Some(13 | 14)) {
            let duel_target_active = if family == Some(14) {
                if parent_slot == self.player.entity_index {
                    Some(self.player.tether_target_index != 0)
                } else {
                    self.rivals
                        .get_in_arena(self.arena, parent_slot)
                        .map(|dispatcher| dispatcher.has_duel_target())
                }
            } else {
                None
            };
            crate::native_world::directional_spells::step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                crate::native_world::directional_spells::DirectionalCastInput {
                    projectile: input,
                    duel_target_active,
                },
            )?
            .clear_player_aux
        } else {
            let step_holder = match family {
                Some(7) => lightning::step_holder,
                Some(9) => meteor::step_holder,
                Some(15..=18) => disaster_spells::step_holder,
                Some(20 | 21) => field_spells::step_holder,
                Some(13 | 14) => unreachable!("directional holders have their own input"),
                _ => return Err("source holder has an unsupported family".to_owned()),
            };
            #[cfg(test)]
            let trace_parent = matches!(family, Some(9 | 15..=18))
                .then(|| {
                    CREATURE17_TRACE.with(|trace| {
                        trace.borrow().as_ref().and_then(|_| {
                            Some((
                                self.arena.handle(source_slot)?,
                                self.arena.handle(parent_slot)?,
                                self.spells.pickup(source_slot)?.clone(),
                                self.arena.entities.get(usize::from(parent_slot))?.clone(),
                            ))
                        })
                    })
                })
                .flatten();
            let outcome = step_holder(
                self.spells,
                self.arena,
                self.terrain,
                self.particles,
                source_slot,
                input,
            )?;
            #[cfg(test)]
            if let Some((holder, caster, holder_before, caster_before)) = trace_parent
                && let Some(slot) = outcome.projectile
                && let Some(projectile) = self.arena.handle(slot)
            {
                let packet = self.arena.entities[usize::from(slot)].clone();
                let caster_after = self.arena.entities[usize::from(parent_slot)].clone();
                CREATURE17_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut() {
                        if family == Some(9) && trace.meteor_launches.len() < 64 {
                            trace.meteor_launches.push(MeteorLaunchReceipt {
                                holder,
                                caster,
                                projectile,
                                packet: packet.clone(),
                            });
                        }
                        if trace.spell_launches.len() < 64 {
                            trace.spell_launches.push(SourceSpellLaunchReceipt {
                                holder,
                                caster,
                                projectile,
                                holder_before,
                                caster_before,
                                caster_after,
                                input,
                                packet,
                            });
                        }
                    }
                });
            }
            outcome.clear_player_aux
        };
        if let Some(parent_slot) = clear_player_aux {
            for player in self
                .spells
                .players
                .iter_mut()
                .chain(self.players.iter_mut())
                .filter(|player| player.entity_index == parent_slot)
            {
                player.set_source_cast_auxiliary(0);
            }
            if self.spells.local_player.entity_index == parent_slot
                && let Some(player) = self
                    .spells
                    .players
                    .iter()
                    .find(|player| player.entity_index == parent_slot)
            {
                self.spells.local_player = player.clone();
            }
        }
        if let Some(holder) = self.spells.pickup(source_slot)
            && let Some(fire) = self.fire.as_mut()
            && let Some(target) = fire
                .holders
                .iter_mut()
                .find(|holder| holder.entity_index == source_slot)
        {
            target.active_value = holder.active_value;
            target.activation_value = holder.activation_value;
            target.level_gate = holder.level_gate;
            target.mana_cost = holder.mana_cost;
        }
        // Dynamic pickup cursors retain their phase carrier. The scheduler
        // verifies this single common increment; imported rows use its tail.
        let advanced = match self
            .arena
            .live_arena_cursor_row(source_slot)
            .map(|row| row.kind)
        {
            Some(ArenaObjectKind::SpellPickup) => {
                self.arena.step_spell_pickup_slot(source_slot)
            }
            Some(ArenaObjectKind::SpellReplacement) => {
                self.arena.step_spell_replacement_slot(source_slot)
            }
            _ => false,
        };
        if advanced && let Some(holder) = self.spells.pickup_mut(source_slot) {
            holder.set_phase(holder.phase.wrapping_add(1));
            self.arena.entities[usize::from(source_slot)] = holder.clone();
        }
        Ok(())
    }
}

pub(super) fn validate_spell(
    source_slot: u16,
    spell_kind: Option<SpellKind>,
    expected_family: Option<u8>,
    raw_family: u8,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    match (spell_kind, expected_family, handler) {
        (Some(_kind), Some(family), ExistingHandler::SpellHolderAndPickup)
            if family == raw_family =>
        {
            Ok(())
        }
        (Some(kind), expected, actual) => Err(format!(
            "spell source slot {source_slot} is semantic {}, but the MC2 selector resolved family {raw_family} through {actual:?} (expected package family {expected:?})",
            kind.as_str()
        )),
        (None, _, ExistingHandler::SpellHolderAndPickup) => Err(format!(
            "spell source slot {source_slot} has no package-authored semantic identity"
        )),
        _ => Ok(()),
    }
}
