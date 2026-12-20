use super::publish_spell_progression;
use crate::native_world::{
    EntitySnapshot, EntitySpecialRelation, Mc2DispatchEvent, Mc2Simulation, SourceAudioCallTag,
    area_damage, applied_spell_tier, mark_source_audio_call, source_target,
};
use crate::{FlightEvent, PLAYER_MIN_SPEED, spell_activation::speed_spell_mana_regen};

impl Mc2Simulation {
    /// Publish a source speed write through the current A4 and body owners.
    pub(super) fn write_speed_parent_speed(&mut self, parent: &EntitySnapshot, speed: i16) {
        let live = &mut self.session.state.live;
        match parent.special_relation {
            EntitySpecialRelation::GlobalSpecialState => {
                live.shared_spells.global_special_state.speed = speed
            }
            EntitySpecialRelation::PlayerState(index) => {
                if index == live.shared_spells.local_player.slot {
                    live.core.state.target_speed = speed;
                } else if let Some(player) = live.shared_spells.players.get_mut(usize::from(index))
                {
                    if !live
                        .rival_wizards
                        .set_retained_speed_a4(player.entity_index, speed)
                    {
                        player.record[20..22].copy_from_slice(&speed.to_le_bytes());
                    }
                }
            }
            _ => {}
        }
        source_target::commit_status_speed(
            &mut live.arena,
            Some(area_damage::ActorDomains::new(
                &mut live.goats,
                &mut live.ordinary,
            )),
            parent,
            speed,
        );
        if parent.active
            && parent.class == 3
            && matches!(parent.model, 0 | 1)
            && live.arena.objects.live_arena_kind(parent.index).is_none()
            && live.shared_spells.players.iter().any(|player| {
                player.entity_index == parent.index
                    && parent.special_relation == EntitySpecialRelation::PlayerState(player.slot)
            })
        {
            if parent.index == live.core.state.entity_index {
                live.core.state.actual_speed = speed;
            }
            live.shared_spells.sync_player_entity_from_authority(
                &live.arena.entities[usize::from(parent.index)],
            );
        }
    }

    /// Dispatch the acquired family-3 holder through `GetScroll_69DB0` at
    /// its real numeric source slot.
    pub(super) fn step_speed_holder_source_slot(&mut self, source_slot: u16) -> bool {
        let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .filter(|holder| {
                holder.active && holder.class == 15 && holder.model == 3 && holder.action == 9
            })
            .cloned()
        else {
            return false;
        };
        let parent_entity_index = u16::from_le_bytes([holder.record[44], holder.record[45]]);
        let live = &self.session.state.live;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        let Ok(parent) = source_target::status_parent(&live.arena, context, parent_entity_index)
        else {
            return false;
        };
        let current_player = parent.as_ref().is_some_and(|parent| {
            parent.active
                && parent.class == 3
                && matches!(parent.model, 0 | 1)
                && live
                    .arena
                    .objects
                    .live_arena_kind(parent_entity_index)
                    .is_none()
                && live.shared_spells.players.iter().any(|player| {
                    player.entity_index == parent_entity_index
                        && parent.special_relation
                            == EntitySpecialRelation::PlayerState(player.slot)
                })
        });
        let owner_is_local = current_player && parent_entity_index == live.core.state.entity_index;
        let local_a4 = parent.as_ref().is_some_and(|parent| {
            parent.special_relation
                == EntitySpecialRelation::PlayerState(live.shared_spells.local_player.slot)
        });
        let player_a4 = parent
            .as_ref()
            .and_then(|parent| match parent.special_relation {
                EntitySpecialRelation::PlayerState(index) => {
                    live.shared_spells.players.get(usize::from(index))
                }
                _ => None,
            });
        let a4_owner = player_a4.map(|player| player.entity_index);
        let global_a4 = parent.as_ref().is_some_and(|parent| {
            parent.special_relation == EntitySpecialRelation::GlobalSpecialState
        });
        let (target_speed, speed_changed) = if global_a4 {
            let global = live.shared_spells.global_special_state;
            (global.speed, global.speed_changed != 0)
        } else if local_a4 {
            let state = &self.session.state.live.core.state;
            (state.target_speed, state.speed_changed_flag != 0)
        } else if let Some(dispatcher) =
            a4_owner.and_then(|owner| live.rival_wizards.retained_speed_a4(owner))
        {
            let (speed, changed) = dispatcher;
            (speed, changed != 0)
        } else {
            // A reclaimed player retains its original A4 until NewEvent.
            // Read that compact player carrier even without a live body.
            player_a4.map_or((0, false), |player| {
                (
                    i16::from_le_bytes([player.record[20], player.record[21]]),
                    false,
                )
            })
        };
        let first_active_tick = holder.active_value == holder.activation_value.cast_signed();
        let castle_mana = match parent
            .as_ref()
            .map(|parent| {
                source_target::status_castle_mana(&live.arena, &live.shared_spells, parent)
            })
            .transpose()
        {
            Ok(mana) => mana.flatten(),
            Err(_) => return false,
        };
        let source_gate_passed = parent.as_ref().is_some_and(|parent| {
            parent.life >= 0
                && parent.mana >= 0
                && (holder.mana_regen == 0
                    || castle_mana.is_some_and(|mana| mana >= holder.mana_regen))
                && (!first_active_tick || parent.mana >= holder.max_mana)
        });
        let presentation_timer = u16::from_le_bytes([holder.record[58], holder.record[59]]);
        let parent_mana_regen = parent.as_ref().map_or(0, |parent| parent.mana_regen);
        let minimum_speed = parent
            .as_ref()
            .map_or(PLAYER_MIN_SPEED, EntitySnapshot::minimum_speed);
        let Some(tier) = applied_spell_tier(holder.level_gate).filter(|tier| *tier < 3) else {
            return false;
        };
        let multiplier = self.session.definition.speed_multipliers[usize::from(tier)];
        let direction = if target_speed < 0 { -1_i16 } else { 1_i16 };
        let transition = crate::spell_activation::step_speed_spell(
            crate::spell_activation::SpeedSpellStepInput {
                active_value: holder.active_value,
                activation_value: holder.activation_value.cast_signed(),
                holder_phase: holder.phase,
                holder_control_flags: holder.control_flags,
                presentation_timer,
                parent_valid: parent.is_some(),
                source_gate_passed,
                speed_changed,
                direction,
                minimum_speed,
                multiplier: multiplier as i16,
                parent_mana_regen,
                mana_cost: holder.max_mana,
                latch_clear_offset: if parent.as_ref().is_some_and(|parent| parent.model == 1) {
                    64
                } else {
                    2
                },
            },
        );

        if transition.prepare_sound_19 {
            mark_source_audio_call(SourceAudioCallTag::SpeedSpellActivation);
            self.session
                .state
                .live
                .shared_spells
                .emit_spell_audio(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::SpeedSpellActivation,
                    entity_index: parent_entity_index,
                    player_index: -1,
                    sound_id: 19,
                }, sim_definition::CampaignSpellAudioRole::SpeedCast);
        }
        if transition.award_experience
            && parent
                .as_ref()
                .is_some_and(|parent| (parent.class, parent.model) == (3, 0))
        {
            let live = &mut self.session.state.live;
            live.shared_spells
                .award_speed_experience(parent_entity_index, 1);
            publish_spell_progression(live, parent_entity_index, 3);
        }
        if let (Some(speed), Some(parent)) = (transition.pulse_speed, parent.as_ref()) {
            self.write_speed_parent_speed(parent, speed);
        }
        if transition.request_trail
            && let Some(parent) = parent.as_ref()
        {
            let live = &mut self.session.state.live;
            if let Some(slot) = live
                .arena
                .allocate_source_slot_with_terrain(&mut live.terrain)
            {
                // NewAdd0A02 reads its position pointer after NewEvent. The
                // source argument aliases cleared storage if it reuses parent.
                let (position, source_id) = if slot == parent_entity_index {
                    let current = &live.arena.entities[usize::from(slot)];
                    (current.position, current.source_id)
                } else {
                    (parent.position, parent.source_id)
                };
                live.arena
                    .objects
                    .initialize_speed_trail_at(slot, position, source_id);
            }
        }
        let live = &self.session.state.live;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        let Ok(current_parent) =
            source_target::status_parent(&live.arena, context, parent_entity_index)
        else {
            return false;
        };
        if transition.pulse_speed.is_some() && let Some(current) = current_parent.as_ref() {
            // Trail allocation can replace the original fixed parent slot.
            let regen = speed_spell_mana_regen(first_active_tick, current.mana_regen, holder.max_mana);
            if let Some(regen) = regen {
                let live = &mut self.session.state.live;
                let is_player = current.active
                    && current.class == 3
                    && matches!(current.model, 0 | 1)
                    && live
                        .arena
                        .objects
                        .live_arena_kind(current.index)
                        .is_none()
                    && live.shared_spells.players.iter().any(|player| {
                        player.entity_index == current.index
                            && current.special_relation
                                == EntitySpecialRelation::PlayerState(player.slot)
                    });
                if is_player {
                    self.commit_spell_parent_mana_regen(current.index, regen);
                } else {
                    let mut after = current.clone();
                    after.set_mana_regen(regen);
                    if source_target::commit_status_parent(
                        &mut live.arena,
                        &mut live.shared_spells,
                        None,
                        current,
                        &after,
                    )
                    .is_err()
                    {
                        return false;
                    }
                }
            }
        }
        if transition.expired
            && let Some(current) = current_parent.as_ref()
        {
            self.write_speed_parent_speed(current, direction.wrapping_mul(current.minimum_speed()));
        }
        let queued_profile = transition
            .expired
            .then(|| {
                let queued = i16::from_le_bytes([holder.record[48], holder.record[49]]);
                let tier = (queued > 0).then(|| queued.saturating_sub(1).min(2) as u8)?;
                let profile =
                    self.session
                        .state
                        .live
                        .source_spell_profile(3, tier, parent_entity_index)?;
                Some((tier, profile))
            })
            .flatten();
        if let Some(authoritative) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(source_slot)
        {
            authoritative.active_value = transition.active_value;
            authoritative.record[50..52].copy_from_slice(&transition.active_value.to_le_bytes());
            authoritative.set_control_flags(transition.holder_control_flags);
            authoritative.record[58..60]
                .copy_from_slice(&transition.presentation_timer.to_le_bytes());
            if let Some((tier, profile)) = queued_profile {
                authoritative.record[48..50].fill(0);
                authoritative.apply_nyphur_spell_profile(profile, tier);
            }
        }
        if owner_is_local
            && let Some(speed_holder) = self
                .session
                .state
                .live
                .core
                .context
                .speed_spell_holder
                .as_mut()
                .filter(|holder| holder.entity_index == source_slot)
        {
            speed_holder.active_value = transition.active_value;
        }
        if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut()
            && fire.caster.entity_index == parent_entity_index
            && let Some(holder) = fire
                .holders
                .iter_mut()
                .find(|holder| holder.entity_index == source_slot)
        {
            holder.active_value = transition.active_value;
        }
        true
    }

    pub(super) fn step_dynamic_speed_holder(&mut self, pass: u8, source_slot: u16) -> bool {
        if !self.step_speed_holder_source_slot(source_slot) {
            return false;
        }
        if let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(source_slot)
        {
            holder.phase = holder.phase.wrapping_add(1);
            holder.record[66] = holder.phase;
        }
        let Some((action, position)) = self
            .session
            .state
            .live
            .shared_spells
            .pickup(source_slot)
            .map(|holder| (holder.action, holder.position))
        else {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: "dynamic Speed holder lost its shared entity projection".to_owned(),
            });
            return false;
        };
        if !self
            .session
            .state
            .live
            .arena
            .sync_spell_pickup_projection(source_slot, action, position)
        {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: "dynamic Speed holder lost its source-arena projection".to_owned(),
            });
            return false;
        }
        let remains_live = self
            .session
            .state
            .live
            .arena
            .step_spell_pickup_slot(source_slot);
        if let Err(error) = self.commit_imported_spell_source_projection(source_slot) {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            });
            return false;
        }
        remains_live
    }
}
