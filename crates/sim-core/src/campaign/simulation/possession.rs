use super::{award_source_spell_experience, projectile_launch};
use crate::FlightEvent;
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    CampaignSpellState, EntitySnapshot, EntitySpecialRelation, Mc2DispatchEvent, Mc2Simulation,
    POSSESSION_SPELL_FAMILY, SourceAudioCallTag, area_damage, mark_source_audio_call,
    source_target,
};

impl Mc2Simulation {
    /// Source `sub_69640`/`sub_69900` for the canonical Nyphur
    /// class-15/model-1/action-3 holder. Family 1 shares the existing
    /// Possession arena, but the physical tier selects the source's distinct
    /// class-9/model-17 tiered constructor versus the class-9/model-1 basic
    /// constructor. This source-shaped handler owns the launch sound and
    /// countdown writes.
    pub(in crate::native_world) fn step_rival_wizard_possession_holder_source_slot(
        &mut self,
        holder_index: u16,
    ) -> Option<u16> {
        let holder = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(holder_index))
            .filter(|holder| {
                holder.active
                    && holder.index == holder_index
                    && holder.class == 15
                    && holder.model == POSSESSION_SPELL_FAMILY
                    && holder.action == POSSESSION_SPELL_FAMILY.saturating_mul(3)
            })
            .cloned()?;
        let owner = holder.source_spell_parent_entity_index();
        let live = &self.session.state.live;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        let parent = source_target::status_parent(&live.arena, context, owner).ok()?;

        let tier = crate::spell_activation::applied_spell_tier(holder.level_gate)
            .filter(|tier| *tier < 3)?;
        let properties = self.session.definition.possession_properties;
        let live = &self.session.state.live;
        let castle_mana = parent.as_ref().and_then(|parent| {
            source_target::status_castle_mana(&live.arena, &live.shared_spells, parent)
                .ok()
                .flatten()
        });
        let fresh = holder.active_value == holder.activation_value.cast_signed();
        let admitted = parent.as_ref().is_some_and(|parent| {
            parent.life >= 0
                && parent.mana >= 0
                && (holder.mana_regen == 0
                    || castle_mana.is_some_and(|mana| mana >= holder.mana_regen))
                && (!fresh || parent.mana >= holder.max_mana)
        });
        let transition =
            crate::spell_activation::possession::step(crate::spell_activation::possession::Input {
                active: holder.active_value,
                duration: holder.activation_value.cast_signed(),
                marker: holder.action_marker,
                tier: holder.level_gate,
                life: properties.tiers[usize::from(tier)].source_life,
                timer: u16::from_le_bytes([holder.record[58], holder.record[59]]),
                parent_present: parent.is_some(),
                gate: admitted,
                parent_regen: parent.as_ref().map_or(0, |parent| parent.mana_regen),
                cost: holder.max_mana,
            });
        let spawned = if let (Some(life), Some(parent)) = (transition.launch, parent.as_ref()) {
            self.spawn_possession_from_holder(&holder, parent, life, properties)
        } else {
            None
        };
        let parent = if spawned.is_some() {
            let live = &self.session.state.live;
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            source_target::status_parent(&live.arena, context, owner)
                .ok()
                .flatten()
        } else {
            parent
        };
        if let (Some(spawned_slot), Some(parent)) = (spawned, parent.as_ref()) {
            let live = &mut self.session.state.live;
            if parent.special_relation == EntitySpecialRelation::GlobalSpecialState {
                live.shared_spells.global_special_state.cast_auxiliary = 0;
            } else if let EntitySpecialRelation::PlayerState(index) = parent.special_relation {
                for player in live
                    .shared_spells
                    .players
                    .iter_mut()
                    .chain(live.core.players.iter_mut())
                    .filter(|player| player.slot == index)
                {
                    player.set_source_cast_auxiliary(0);
                }
                if let Some(handle) = live.arena.handle(owner)
                    && let Some(dispatcher) = live.rival_wizards.get_mut(handle)
                {
                    dispatcher.clear_source_byte_0x154();
                }
            }
            mark_source_audio_call(if transition.launch == Some(0) {
                SourceAudioCallTag::PossessionLaunchBasic
            } else {
                SourceAudioCallTag::PossessionLaunchTiered
            });
            self.push_flight_effect_with_cue(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::PossessionLaunch,
                entity_index: spawned_slot,
                player_index: -1,
                sound_id: crate::spells::possession::POSSESSION_LAUNCH_SOUND,
            }, Some(crate::campaign::journal::CampaignAudioCue::Spell(sim_definition::CampaignSpellAudioRole::PossessionLaunch)));
        }
        if holder.active_value > 0
            && admitted
            && let Some(parent) = parent.as_ref()
            && (fresh || parent.mana_regen > 0)
        {
            let mana_regen = if fresh {
                if parent.mana_regen >= 0 {
                    holder.max_mana.wrapping_neg()
                } else {
                    parent.mana_regen.wrapping_sub(holder.max_mana)
                }
            } else {
                0
            };
            // Pinned `sub_69640` attempts the allocation and emits its
            // launch sound before `sub_68DE0` charges the parent. Keep
            // the common carrier and the fixed entity projection in
            // lockstep so the next Nyphur visit consumes that charge.
            let mut after = parent.clone();
            after.set_mana_regen(mana_regen);
            let live = &mut self.session.state.live;
            let _ = source_target::commit_status_parent(
                &mut live.arena,
                &mut live.shared_spells,
                None,
                parent,
                &after,
            );
            if parent.class == 3
                && matches!(parent.model, 0 | 1)
                && live.arena.objects.live_arena_kind(owner).is_none()
                && matches!(parent.special_relation, EntitySpecialRelation::PlayerState(index)
                        if live.shared_spells.players.get(usize::from(index)).is_some_and(|player| player.entity_index == owner))
            {
                self.commit_spell_parent_mana_regen(owner, mana_regen);
            }
        }

        if let Some(holder) = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(holder_index))
        {
            holder.active_value = transition.active;
            holder.record[50..52].copy_from_slice(&transition.active.to_le_bytes());
            holder.action_marker = transition.marker;
            holder.record[64] = transition.marker.cast_unsigned();
            holder.record[58..60].copy_from_slice(&transition.timer.to_le_bytes());
        }
        if transition.expired {
            self.apply_rival_wizard_holder_cleanup(
                holder_index,
                POSSESSION_SPELL_FAMILY,
                POSSESSION_SPELL_FAMILY.saturating_mul(3),
            );
        }
        spawned
    }
    pub(super) fn visit_possession_holder(&mut self, slot: u16) {
        if self.is_rival_holder(slot) {
            self.step_rival_wizard_possession_holder_source_slot(slot);
        } else {
            self.step_possession_holder_source_slot(slot);
        }
    }

    pub(super) fn step_dynamic_possession_projectile(
        &mut self,
        pass: u8,
        source_slot: u16,
        effect_lists: Option<&area_damage::EffectLists>,
    ) -> bool {
        let live = &mut self.session.state.live;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: self.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let house_slots = effect_lists.map_or(&[][..], |lists| lists.model45_slots(&live.arena));
        let frame = match source_target::possession_collision_frame(
            &live.arena,
            context,
            source_slot,
            &live.terrain,
            effect_lists,
        ) {
            Ok(frame) => frame,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        };
        let step = live.arena.step_possession_projectile_source_with_frame(
            &mut live.terrain,
            live.ordinary.houses(),
            house_slots,
            source_slot,
            &frame,
        );
        if let Some(owner) = step.direct_hit_owner {
            award_source_spell_experience(live, owner, 1, 1);
        }
        for (owner, hit) in [step.accuracy, step.secondary_accuracy]
            .into_iter()
            .flatten()
        {
            if !live
                .arena
                .entities
                .get(usize::from(owner))
                .is_some_and(|row| row.active && row.class == 3 && row.model == 0)
            {
                continue;
            }
            for player in live
                .core
                .players
                .iter_mut()
                .chain(live.shared_spells.players.iter_mut())
                .filter(|player| player.entity_index == owner)
            {
                player.projectile_attempts = player.projectile_attempts.wrapping_add(1);
                if hit {
                    player.projectile_hits = player.projectile_hits.wrapping_add(1);
                }
            }
            if live.shared_spells.local_player.entity_index == owner
                && let Some(player) = live
                    .shared_spells
                    .players
                    .iter()
                    .find(|row| row.entity_index == owner)
            {
                live.shared_spells.local_player = player.clone();
            }
        }
        step.live
    }

    /// Construct a Possession flyer through NewEvent's shared source arena.
    /// A replaced parent aliases the constructor's newly cleared row.
    pub(super) fn spawn_possession_from_holder(
        &mut self,
        holder: &EntitySnapshot,
        parent: &EntitySnapshot,
        life: u8,
        properties: crate::level_definition::PossessionProperties,
    ) -> Option<u16> {
        let live = &mut self.session.state.live;
        projectile_launch::PossessionLaunch {
            arena: &mut live.arena,
            terrain: &mut live.terrain,
            spells: &live.shared_spells,
            players: &live.core.players,
        }
        .spawn(holder, parent, life, properties)
    }

    /// Source `sub_69640` for the local Possession holder: parent admission,
    /// tiered opening shot, repeated basic pulses, charge, expiry and word36.
    pub(in crate::native_world) fn step_possession_holder_source_slot(
        &mut self,
        holder_index: u16,
    ) -> Option<u16> {
        let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .filter(|holder| {
                holder.index == holder_index
                    && holder.active
                    && holder.class == 15
                    && holder.model == POSSESSION_SPELL_FAMILY
                    && holder.action == POSSESSION_SPELL_FAMILY.saturating_mul(3)
            })
            .cloned()
        else {
            return None;
        };

        let owner = holder.source_spell_parent_entity_index();
        let live = &self.session.state.live;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        let parent = source_target::status_parent(&live.arena, context, owner).ok()?;
        let castle_mana = parent.as_ref().and_then(|parent| {
            source_target::status_castle_mana(&live.arena, &live.shared_spells, parent)
                .ok()
                .flatten()
        });
        let fresh = holder.active_value == holder.activation_value.cast_signed();
        let admitted = parent.as_ref().is_some_and(|parent| {
            parent.life >= 0
                && parent.mana >= 0
                && (holder.mana_regen == 0
                    || castle_mana.is_some_and(|mana| mana >= holder.mana_regen))
                && (!fresh || parent.mana >= holder.max_mana)
        });
        let tier = crate::spell_activation::applied_spell_tier(holder.level_gate)
            .filter(|tier| *tier < 3)?;
        let properties = self.session.definition.possession_properties;
        let transition =
            crate::spell_activation::possession::step(crate::spell_activation::possession::Input {
                active: holder.active_value,
                duration: holder.activation_value.cast_signed(),
                marker: holder.action_marker,
                tier: holder.level_gate,
                life: properties.tiers[usize::from(tier)].source_life,
                timer: u16::from_le_bytes([holder.record[58], holder.record[59]]),
                parent_present: parent.is_some(),
                gate: admitted,
                parent_regen: parent.as_ref().map_or(0, |parent| parent.mana_regen),
                cost: holder.max_mana,
            });
        let launch_tier = transition.launch;
        let spawned = if let (Some(launch_tier), Some(parent)) = (launch_tier, parent.as_ref()) {
            self.spawn_possession_from_holder(&holder, parent, launch_tier, properties)
        } else {
            None
        };
        let parent = if spawned.is_some() {
            let live = &self.session.state.live;
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            source_target::status_parent(&live.arena, context, owner)
                .ok()
                .flatten()
        } else {
            parent
        };
        if let Some(slot) = spawned {
            let live = &mut self.session.state.live;
            if let Some(parent) = parent.as_ref() {
                if parent.special_relation == EntitySpecialRelation::GlobalSpecialState {
                    live.shared_spells.global_special_state.cast_auxiliary = 0;
                } else if let EntitySpecialRelation::PlayerState(index) = parent.special_relation {
                    for player in live
                        .shared_spells
                        .players
                        .iter_mut()
                        .chain(live.core.players.iter_mut())
                        .filter(|player| player.slot == index)
                    {
                        player.set_source_cast_auxiliary(0);
                    }
                }
            }
            if let Some(player) =
                live.shared_spells.players.iter().find(|player| {
                    player.entity_index == live.shared_spells.local_player.entity_index
                })
            {
                live.shared_spells.local_player = player.clone();
            }
            mark_source_audio_call(if launch_tier == Some(0) {
                SourceAudioCallTag::PossessionLaunchBasic
            } else {
                SourceAudioCallTag::PossessionLaunchTiered
            });
            self.push_flight_effect_with_cue(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::PossessionLaunch,
                entity_index: slot,
                player_index: -1,
                sound_id: crate::spells::possession::POSSESSION_LAUNCH_SOUND,
            }, Some(crate::campaign::journal::CampaignAudioCue::Spell(sim_definition::CampaignSpellAudioRole::PossessionLaunch)));
        }
        // Allocation and launch sound precede sub_68DE0, including failures.
        if holder.active_value > 0
            && admitted
            && let Some(parent) = parent.as_ref()
            && (fresh || parent.mana_regen > 0)
        {
            let mana_regen = if fresh {
                if parent.mana_regen >= 0 {
                    holder.max_mana.wrapping_neg()
                } else {
                    parent.mana_regen.wrapping_sub(holder.max_mana)
                }
            } else {
                0
            };
            let mut after = parent.clone();
            after.set_mana_regen(mana_regen);
            let live = &mut self.session.state.live;
            let _ = source_target::commit_status_parent(
                &mut live.arena,
                &mut live.shared_spells,
                None,
                parent,
                &after,
            );
            if parent.class == 3
                && matches!(parent.model, 0 | 1)
                && live.arena.objects.live_arena_kind(owner).is_none()
                && matches!(parent.special_relation, EntitySpecialRelation::PlayerState(index)
                    if live.shared_spells.players.get(usize::from(index)).is_some_and(|player| player.entity_index == owner))
            {
                self.commit_spell_parent_mana_regen(owner, mana_regen);
            }
        }
        let next_active_value = transition.active;
        if let Some(authoritative) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
        {
            authoritative.active_value = next_active_value;
            authoritative.record[50..52].copy_from_slice(&next_active_value.to_le_bytes());
            authoritative.action_marker = transition.marker;
            authoritative.record[64] = transition.marker.cast_unsigned();
            authoritative.record[58..60].copy_from_slice(&transition.timer.to_le_bytes());
        }
        if holder.active_value > 0 && next_active_value == 0 {
            self.apply_possession_spell_holder_cleanup(holder_index);
        }
        let current = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .cloned();
        if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut()
            && let Some(in_flight) = fire
                .holders
                .iter_mut()
                .find(|candidate| candidate.entity_index == holder_index)
        {
            in_flight.active_value = next_active_value;
            if let Some(current) = current {
                in_flight.activation_value = current.activation_value;
                in_flight.level_gate = current.level_gate;
                in_flight.action_marker = current.action_marker;
                in_flight.mana_cost = current.max_mana;
            }
        }
        spawned
    }

    pub(super) fn apply_possession_spell_holder_cleanup(&mut self, holder_index: u16) {
        let Some(holder) = self.session.state.live.shared_spells.pickup(holder_index) else {
            return;
        };
        let queued = u16::from_le_bytes([holder.record[48], holder.record[49]]);
        if queued == 0 {
            return;
        }
        let tier = queued.saturating_sub(1).min(2) as u8;
        let owner = holder.source_spell_parent_entity_index();
        let Some(profile) =
            self.session
                .state
                .live
                .source_spell_profile(POSSESSION_SPELL_FAMILY, tier, owner)
        else {
            return;
        };
        let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
        else {
            return;
        };
        holder.apply_nyphur_spell_profile(profile, tier);
        holder.record[48..50].fill(0);
    }
}

/// Select a Possession holder without letting a dynamic row be shadowed by
/// the imported or cached representation at the same source address.
pub(super) fn source_holder<'a>(
    arena: &'a SourceArena,
    spells: &'a CampaignSpellState,
    slot: u16,
    dynamic_row: bool,
) -> Option<&'a EntitySnapshot> {
    let current = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| is_source_holder(row))?;
    spells
        .dynamic_pickups()
        .iter()
        .chain(spells.holders.iter())
        .find(|holder| is_source_holder(holder) && holder.index == slot)
        .or_else(|| (current.index == slot).then_some(current))
}

fn is_source_holder(row: &EntitySnapshot) -> bool {
    row.active
        && row.class == 15
        && row.model == POSSESSION_SPELL_FAMILY
        && row.action == POSSESSION_SPELL_FAMILY.saturating_mul(3)
}
