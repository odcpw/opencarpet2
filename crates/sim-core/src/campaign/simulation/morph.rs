use super::award_source_spell_experience;
#[cfg(test)]
use super::test_trace::{CREATURE17_TRACE, MorphFollowerReceipt, MorphPaymentReceipt};
use crate::FlightEvent;
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    EntitySnapshot, EntitySpecialRelation, CampaignSpellState, Mc2DispatchEvent,
    Mc2Simulation, NativeWorldError, PlayerSnapshot, Result, SourceAudioCallTag, creatures,
    mark_source_audio_call, source_target,
};

impl Mc2Simulation {
    /// Visit a raw Morph follower before the ordinary creature dispatch.
    pub(super) fn visit_morph_body_source_slot(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<bool, String> {
        let Some(parent_slot) = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|row| creatures::morph::is_body(row))
            .map(EntitySnapshot::source_spell_parent_entity_index)
        else {
            return Ok(false);
        };
        let parent = self
            .current_morph_parent(parent_slot)
            .map_err(|error| error.to_string())?;
        let live = &mut self.session.state.live;
        creatures::morph::step(
            &mut live.arena,
            &mut live.terrain,
            source_slot,
            parent.as_ref(),
        )?;
        #[cfg(test)]
        if CREATURE17_TRACE.with(|trace| trace.borrow().is_some()) {
            if let Some(body) = live.arena.handle(source_slot) {
                let parent_handle = live.arena.handle(parent_slot);
                let body_after = live.arena.entities[usize::from(source_slot)].clone();
                CREATURE17_TRACE.with(|trace| {
                    if let Some(trace) = trace.borrow_mut().as_mut() {
                        trace.morph_followers.push(MorphFollowerReceipt {
                            body,
                            parent: parent_handle,
                            parent_packet: parent,
                            body_after,
                        });
                    }
                });
            }
        }
        Ok(true)
    }

    /// Visit an active Morph holder and advance the current occupant's phase.
    pub(super) fn visit_morph_holder_source_slot(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<bool, String> {
        if !self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .is_some_and(is_morph_holder)
        {
            return Ok(false);
        }
        let raw = self.morph_holder_is_raw(source_slot);
        self.step_morph_holder_source_slot(source_slot)
            .map_err(|error| error.to_string())?;
        let live = &mut self.session.state.live;
        if advance_morph_holder_phase(&mut live.arena, &mut live.shared_spells, source_slot, raw) {
            self.commit_imported_spell_source_projection(source_slot)
                .map_err(|error| error.to_string())?;
        }
        Ok(true)
    }

    /// Fixed-address parent input for sub_6A030, including retained and typed
    /// occupants. The holder never substitutes a cached player singleton.
    pub(super) fn current_morph_parent(&self, owner: u16) -> Result<Option<EntitySnapshot>> {
        let live = &self.session.state.live;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        context.collision_shapes = self.session.definition.collision_shapes();
        source_target::status_parent(&live.arena, context, owner).map_err(NativeWorldError::new)
    }

    pub(super) fn morph_parent_is_local(&self, parent: &EntitySnapshot) -> Result<bool> {
        let live = &self.session.state.live;
        morph_parent_is_local(&live.shared_spells, &live.core, parent)
    }

    pub(super) fn morph_holder_is_raw(&self, slot: u16) -> bool {
        self.session
            .state
            .live
            .shared_spells
            .morph_holder_is_raw(slot)
    }

    /// One active Morph holder visit, with the source award → constructor →
    /// current-address control/payment → flicker → countdown/expiry order.
    pub(super) fn step_morph_holder_source_slot(&mut self, source_slot: u16) -> Result<bool> {
        let raw = self.morph_holder_is_raw(source_slot);
        let live = &self.session.state.live;
        let holder = if raw {
            live.arena.entities.get(usize::from(source_slot))
        } else {
            live.shared_spells.pickup(source_slot)
        }
        .filter(|row| is_morph_holder(row))
        .cloned()
        .ok_or_else(|| NativeWorldError::new("Morph holder source row is not live"))?;
        let owner = holder.source_spell_parent_entity_index();
        let mut parent = self.current_morph_parent(owner)?;
        let first = holder.active_value == holder.activation_value.cast_signed();
        let castle = parent
            .as_ref()
            .map(|parent| {
                source_target::status_castle_mana(&live.arena, &live.shared_spells, parent)
            })
            .transpose()
            .map_err(NativeWorldError::new)?
            .flatten();
        let gate = parent.as_ref().is_some_and(|parent| {
            parent.life >= 0
                && parent.mana >= 0
                && (holder.mana_regen == 0 || castle.is_some_and(|mana| mana >= holder.mana_regen))
                && (!first || parent.mana >= holder.max_mana)
        });
        let transition = crate::spell_activation::step_morph_spell(
            crate::spell_activation::MorphSpellStepInput {
                active_value: holder.active_value,
                activation_value: holder.activation_value.cast_signed(),
                presentation_timer: u16::from_le_bytes([holder.record[58], holder.record[59]]),
                parent_valid: parent.is_some(),
                source_gate_passed: gate,
                parent_mana_regen: parent.as_ref().map_or(0, |row| row.mana_regen),
                mana_cost: holder.max_mana,
            },
        );
        let holder_handle = live.arena.handle(source_slot);
        if transition.award_experience {
            award_source_spell_experience(&mut self.session.state.live, owner, 4, 1);
        }
        let mut spawned = None;
        if transition.request_creature
            && let Some(before) = parent.as_ref()
        {
            let tier = u8::try_from(holder.level_gate)
                .ok()
                .filter(|tier| *tier < 3)
                .ok_or_else(|| NativeWorldError::new("Morph holder has invalid physical tier"))?;
            let product = creatures::morph::select_product(
                self.session.state.live.terrain.map_type,
                tier,
                self.session.definition.morph_properties,
            )
            .ok_or_else(|| NativeWorldError::new("Morph has no configured source product"))?;
            let live = &mut self.session.state.live;
            spawned = if product == 2 {
                creatures::bee::mc2::allocate_morph(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    owner,
                    before.source_id,
                    before.position,
                )
                .map(|body| body.source_entity_index)
            } else {
                creatures::morph::allocate(
                    &mut live.arena,
                    &mut live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    product,
                    before,
                    before.position,
                )
                .map_err(NativeWorldError::new)?
            };
            // NewEvent may replace either pointer. The source reads both again
            // after construction instead of copying the predecessor's payload.
            parent = self.current_morph_parent(owner)?;
        }
        let current_holder = if spawned == Some(source_slot) {
            self.current_morph_parent(source_slot)?.ok_or_else(|| {
                NativeWorldError::new("Morph replacement holder address is absent")
            })?
        } else {
            holder.clone()
        };
        let mut active = if gate {
            current_holder.active_value
        } else if parent.is_some() && holder.active_value > 0 {
            1
        } else {
            holder.active_value
        };
        let mut child_slot = current_holder.source_word_96();
        if let Some(slot) = spawned {
            let live = &mut self.session.state.live;
            let parent_id = parent.as_ref().map_or(0, |row| row.source_id);
            let child_parent = current_holder.source_spell_parent_entity_index();
            let body = &mut live.arena.entities[usize::from(slot)];
            let model = live
                .arena
                .objects
                .bee_creatures
                .iter()
                .find(|row| row.active && row.source_entity_index == slot)
                .map_or(body.model, |row| row.model);
            body.set_source_action(model.wrapping_mul(8).wrapping_add(7));
            body.record[77] = 12;
            body.record[44..46].copy_from_slice(&child_parent.to_le_bytes());
            body.source_id = parent_id;
            body.record[30..32].copy_from_slice(&parent_id.to_le_bytes());
            body.set_control_flags(body.control_flags | 1);
            if let Some(bee) = live
                .arena
                .objects
                .bee_creatures
                .iter_mut()
                .find(|row| row.active && row.source_entity_index == slot)
            {
                bee.parent_entity_index = child_parent;
                bee.entity_id = parent_id;
                bee.control_flags |= 1;
            }
            if let (Some(child), Some(parent)) =
                (live.arena.handle(slot), live.arena.handle(child_parent))
            {
                live.arena.bind_creature_parent(child, parent);
            }
            child_slot = slot;
            if let (Some(holder_handle), Some(body_handle)) =
                (holder_handle, live.arena.handle(slot))
                && live.arena.resolve(holder_handle).is_some()
            {
                live.arena
                    .objects
                    .morph
                    .bind_body(holder_handle, body_handle);
            }
            if let Some(current_parent) = parent.as_mut() {
                let flags = current_parent.control_flags | 0x21;
                self.commit_source_parent_control(current_parent, flags)?;
                current_parent.set_control_flags(flags);
                if !self.morph_parent_is_local(current_parent)? {
                    self.set_morph_body_hidden(slot, false);
                }
            }
            mark_source_audio_call(SourceAudioCallTag::MorphSpellStart);
            self.session
                .state
                .live
                .shared_spells
                .emit_spell_audio(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::MorphSpellActivation,
                    entity_index: owner,
                    player_index: -1,
                    sound_id: 60,
                }, sim_definition::CampaignSpellAudioRole::MorphCast);
        }
        if holder.active_value > 0
            && let Some(current_parent) = parent.as_mut()
        {
            if gate {
                let fresh =
                    current_holder.active_value == current_holder.activation_value.cast_signed();
                if fresh || current_parent.mana_regen > 0 {
                    #[cfg(test)]
                    let payment_before = (current_parent.mana, current_parent.mana_regen);
                    let regen = if fresh {
                        if current_parent.mana_regen >= 0 {
                            current_holder.max_mana.wrapping_neg()
                        } else {
                            current_parent
                                .mana_regen
                                .wrapping_sub(current_holder.max_mana)
                        }
                    } else {
                        0
                    };
                    let mut after = current_parent.clone();
                    after.set_mana_regen(regen);
                    let live = &mut self.session.state.live;
                    source_target::commit_status_parent(
                        &mut live.arena,
                        &mut live.shared_spells,
                        None,
                        current_parent,
                        &after,
                    )
                    .map_err(NativeWorldError::new)?;
                    if current_parent.class == 3
                        && matches!(current_parent.model, 0 | 1)
                        && live.arena.objects.live_arena_kind(owner).is_none()
                        && matches!(current_parent.special_relation, EntitySpecialRelation::PlayerState(index)
                            if live.shared_spells.players.get(usize::from(index)).is_some_and(|player| player.entity_index == owner))
                    {
                        self.commit_spell_parent_mana_regen(owner, regen);
                    }
                    current_parent.set_mana_regen(regen);
                    #[cfg(test)]
                    if fresh && CREATURE17_TRACE.with(|trace| trace.borrow().is_some()) {
                        let arena = &self.session.state.live.arena;
                        if let (Some(holder), Some(parent)) = (
                            arena.handle(source_slot),
                            arena.handle(current_parent.index),
                        ) {
                            let body = arena
                                .objects
                                .morph
                                .body_for_holder(holder)
                                .filter(|body| arena.resolve(*body).is_some());
                            let committed = self
                                .current_morph_parent(current_parent.index)
                                .map(|row| row.map(|row| (row.mana, row.mana_regen)))
                                .map_err(|error| error.to_string());
                            CREATURE17_TRACE.with(|trace| {
                                if let Some(trace) = trace.borrow_mut().as_mut() {
                                    trace.morph_payments.push(MorphPaymentReceipt {
                                        holder,
                                        parent,
                                        body,
                                        cost: current_holder.max_mana,
                                        before_mana: payment_before.0,
                                        before_regen: payment_before.1,
                                        after_regen: current_parent.mana_regen,
                                        committed,
                                    });
                                }
                            });
                        }
                    }
                }
            }
            let local = self.morph_parent_is_local(current_parent)?;
            let body_current = holder_handle.is_some_and(|handle| {
                self.session
                    .state
                    .live
                    .arena
                    .objects
                    .morph
                    .body_for_holder(handle)
                    .is_some_and(|child| {
                        child.source_slot == child_slot
                            && self.session.state.live.arena.resolve(child).is_some()
                    })
            });
            if !local && body_current {
                let hidden = crate::spell_activation::morph::remote_body_hidden(
                    active,
                    current_holder.activation_value.cast_signed(),
                );
                if let Some(hidden) = hidden {
                    self.set_morph_body_hidden(child_slot, hidden);
                    let flags = if hidden {
                        current_parent.control_flags & !1
                    } else {
                        current_parent.control_flags | 1
                    };
                    self.commit_source_parent_control(current_parent, flags)?;
                    current_parent.set_control_flags(flags);
                }
            }
            active = active.wrapping_sub(1);
            if active == 0 {
                let live = &mut self.session.state.live;
                let body = holder_handle
                    .and_then(|handle| live.arena.objects.morph.take_body(handle))
                    .filter(|body| {
                        body.source_slot == child_slot && live.arena.resolve(*body).is_some()
                    });
                if let Some(body) = body {
                    creatures::morph::expire(&mut live.arena, body.source_slot);
                    let _ = live.arena.objects.disable_morph_bee(body.source_slot);
                }
                child_slot = 0;
                let flags = if local {
                    current_parent.control_flags & !0x20
                } else {
                    current_parent.control_flags & !0x21
                };
                self.commit_source_parent_control(current_parent, flags)?;
                if local {
                    mark_source_audio_call(SourceAudioCallTag::MorphSpellExpiry);
                    self.session.state.live.shared_spells.emit_spell_audio(
                        FlightEvent::PrepareSound {
                            #[cfg(test)]
                            audio_site: crate::MissionAudioSite::MorphSpellActivation,
                            entity_index: owner,
                            player_index: -1,
                            sound_id: 60,
                        },
                        sim_definition::CampaignSpellAudioRole::MorphExpiry,
                    );
                }
            }
        }
        let presentation_timer = if spawned == Some(source_slot) {
            u16::from_le_bytes([current_holder.record[58], current_holder.record[59]])
                .saturating_sub(1)
        } else {
            transition.presentation_timer
        };
        let queued_profile = if active == 0
            && holder.active_value > 0
            && parent.is_some()
            && current_holder.source_word_2c() != 0
        {
            let tier = u8::try_from(current_holder.source_word_2c() - 1)
                .ok()
                .filter(|tier| *tier < 3)
                .ok_or_else(|| NativeWorldError::new("Morph holder has invalid queued tier"))?;
            Some((
                tier,
                self.session
                    .state
                    .live
                    .source_spell_profile(
                        4,
                        tier,
                        current_holder.source_spell_parent_entity_index(),
                    )
                    .ok_or_else(|| NativeWorldError::new("Morph queued profile is absent"))?,
            ))
        } else {
            None
        };
        let live = &mut self.session.state.live;
        let row = if raw || spawned == Some(source_slot) {
            live.arena.entities.get_mut(usize::from(source_slot))
        } else {
            live.shared_spells.pickup_mut(source_slot)
        };
        if let Some(row) = row {
            row.active_value = active;
            row.record[50..52].copy_from_slice(&active.to_le_bytes());
            row.record[58..60].copy_from_slice(&presentation_timer.to_le_bytes());
            row.set_source_word_96(child_slot);
            if let Some((tier, profile)) = queued_profile {
                row.set_source_word_2c(0);
                row.apply_nyphur_spell_profile(profile, tier);
            }
        }
        if !raw
            && spawned != Some(source_slot)
            && let Some(fire) = live.core.context.spell_fire.as_mut()
            && let Some(holder) = fire
                .holders
                .iter_mut()
                .find(|holder| holder.entity_index == source_slot)
        {
            holder.active_value = active;
        }
        Ok(true)
    }

    pub(super) fn set_morph_body_hidden(&mut self, slot: u16, hidden: bool) {
        let live = &mut self.session.state.live;
        set_morph_body_hidden(&mut live.arena, slot, hidden)
    }

    pub(super) fn step_dynamic_morph_holder(&mut self, pass: u8, source_slot: u16) -> bool {
        if let Err(error) = self.step_morph_holder_source_slot(source_slot) {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error.to_string(),
            });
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
            return false;
        };
        if !self
            .session
            .state
            .live
            .arena
            .sync_spell_pickup_projection(source_slot, action, position)
        {
            return false;
        }
        let remains_live = self
            .session
            .state
            .live
            .arena
            .step_spell_pickup_slot(source_slot);
        if self
            .commit_imported_spell_source_projection(source_slot)
            .is_err()
        {
            return false;
        }
        remains_live
    }
}

pub(super) fn is_morph_holder_action(row: &EntitySnapshot) -> bool {
    row.model == 4 && row.action == 12
}

pub(super) fn is_morph_holder(row: &EntitySnapshot) -> bool {
    row.active && row.class == 15 && is_morph_holder_action(row)
}

/// Returns whether the projected holder must be committed back to the arena.
fn advance_morph_holder_phase(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    source_slot: u16,
    raw: bool,
) -> bool {
    if !raw && arena.entities[usize::from(source_slot)].class == 15 {
        if let Some(row) = spells.pickup_mut(source_slot) {
            row.set_phase(row.phase.wrapping_add(1));
        }
        true
    } else {
        let row = &mut arena.entities[usize::from(source_slot)];
        row.set_phase(row.phase.wrapping_add(1));
        false
    }
}

fn morph_parent_is_local(
    spells: &CampaignSpellState,
    core: &CanonicalRuntimeState,
    parent: &EntitySnapshot,
) -> Result<bool> {
    let color = match parent.special_relation {
        EntitySpecialRelation::PlayerState(index) => spells
            .players
            .iter()
            .chain(core.players.iter())
            .find(|player| player.slot == index)
            .map(PlayerSnapshot::player_color_index)
            .ok_or_else(|| {
                NativeWorldError::new("Morph current parent A4 player record is absent")
            })?,
        // NewEvent uses the static zero-initialized unk_F42B0x. Source
        // writes playerColorIndex only in the player constructor.
        EntitySpecialRelation::GlobalSpecialState => 0,
        EntitySpecialRelation::None => {
            return Err(NativeWorldError::new(
                "Morph current parent has no A4 relation",
            ));
        }
    };
    Ok(color == spells.local_player.slot)
}

fn set_morph_body_hidden(arena: &mut SourceArena, slot: u16, hidden: bool) {
    if let Some(body) = arena.entities.get_mut(usize::from(slot)) {
        body.set_control_flags(if hidden {
            body.control_flags | 1
        } else {
            body.control_flags & !1
        });
    }
    if let Some(body) = arena
        .objects
        .bee_creatures
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == slot)
    {
        if hidden {
            body.control_flags |= 1;
        } else {
            body.control_flags &= !1;
        }
    }
}

impl crate::native_world::CampaignSpellState {
    pub(super) fn morph_holder_is_raw(&self, slot: u16) -> bool {
        self.local_player.enabled_spell_holders[4] != slot
    }
}
