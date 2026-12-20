use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    CASTLE_SPELL_FAMILY, EntitySnapshot, CampaignSpellState, Mc2DispatchEvent,
    Mc2Simulation, PLAYER_LEGACY_RECORD_BYTES, PlayerSnapshot, SourceAudioCallTag, area_damage,
    economy, mark_source_audio_call, source_target,
};
use crate::{FlightEvent, FlightWorld};

impl Mc2Simulation {
    pub(super) fn step_dynamic_castle_projectile(
        &mut self,
        pass: u8,
        source_slot: u16,
        effect_lists: Option<&area_damage::EffectLists>,
    ) -> bool {
        let step = {
            let live = &mut self.session.state.live;
            let captured;
            let lists = if let Some(lists) = effect_lists {
                lists
            } else {
                captured = area_damage::capture_effect_lists(
                    &mut live.arena,
                    Some(area_damage::ActorDomains::new(
                        &mut live.goats,
                        &mut live.ordinary,
                    )),
                );
                &captured
            };
            let target_slot = live
                .arena
                .castle_projectiles()
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map_or(0, |row| row.source_word_96);
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                collision_shapes: self.session.definition.collision_shapes(),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let target = match source_target::read(&live.arena, context, target_slot) {
                Ok(view) => {
                    view.and_then(|view| view.collision.map(|shape| (view.position, shape)))
                }
                Err(message) => {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
            };
            let site_rows = match lists.castle_site_rows(&live.arena, context) {
                Ok(rows) => rows,
                Err(message) => {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
            };
            let prior_allocations = live.arena.castle_source_allocations();
            let step = live
                .arena
                .objects
                .step_castle_projectile_slot_with_target_and_site_rows(
                    source_slot,
                    &live.arena.entities,
                    &live.terrain,
                    target,
                    Some(&site_rows),
                );
            let products = live
                .arena
                .castle_children()
                .iter()
                .filter(|row| {
                    row.active
                        && row.model == 43
                        && row.action == 45
                        && prior_allocations.get(&row.source_entity_index)
                            != Some(&live.arena.slot_generation(row.source_entity_index))
                })
                .map(|row| row.source_entity_index)
                .collect::<Vec<_>>();
            live.arena
                .retire_new_castle_source_projections(&prior_allocations);
            if !products.is_empty() {
                let Some(particle) = self.session.definition.presentation.particles.get(41) else {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message: "Castle upgrade requires source particle41".into(),
                    });
                    return false;
                };
                for slot in products {
                    live.arena
                        .objects
                        .bind_castle_upgrade_particle(slot, particle);
                    if let Err(message) =
                        source_target::bind_castle_upgrade_record(&mut live.arena, slot, particle)
                    {
                        self.push_dispatch_effect(Mc2DispatchEvent::Error {
                            pass,
                            source_slot,
                            message,
                        });
                        return false;
                    }
                }
            }
            step
        };
        if let Some(owner) = step.clear_holder_owner
            && let Err(message) = self.commit_castle_holder_source_update(owner, false)
        {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message,
            });
            return false;
        }
        step.live
    }

    /// Re-run the queued `SetSpell_6D5E0` write when the Castle holder's
    /// source countdown reaches zero. The active holder keeps its current
    /// physical profile while W is nonzero; only the source cleanup boundary
    /// consumes `word_0x2E` and reinstalls the selected profile.
    pub(in crate::native_world) fn apply_castle_spell_holder_cleanup(&mut self, holder_index: u16) {
        let queued_spell = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .map(|holder| {
                u16::from_le_bytes(
                    holder.record[48..50]
                        .try_into()
                        .expect("queued Castle SetSpell word extent"),
                )
            })
            .unwrap_or_default();
        if queued_spell != 0 {
            let tier = queued_spell.saturating_sub(1).min(2) as u8;
            let owner = self
                .session
                .state
                .live
                .shared_spells
                .pickup(holder_index)
                .map_or(0, EntitySnapshot::source_spell_parent_entity_index);
            if let Some(profile) =
                self.session
                    .state
                    .live
                    .source_spell_profile(CASTLE_SPELL_FAMILY, tier, owner)
                && let Some(holder) = self
                    .session
                    .state
                    .live
                    .shared_spells
                    .pickup_mut(holder_index)
            {
                holder.level_gate = tier.cast_signed();
                holder.subspell_index = profile.subspell_index;
                holder.activation_value = profile.word_0x30;
                holder.byte_3b = profile.byte_0x3b;
                holder.mana_regen = profile.mana_regen;
                holder.max_mana = profile.max_mana;
                holder.mana_cost = profile.max_mana;
                holder.mana = profile.mana;
                holder.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
                holder.record[48..50].fill(0);
                holder.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
                holder.record[63] = profile.byte_0x3b;
                holder.record[74] = tier;
                holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
                holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
                holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
            }
        }
    }

    /// Dispatch the source class-15/model-2/action-6 Castle holder at slot
    /// 117 through `sub_69AB0`. W==0 enters immediate cleanup; a valid fresh
    /// pulse charges before attempting allocation and only a successful
    /// class-9/model-10 allocation writes W=D-1. Allocation failure and an
    /// invalid parent leave W unchanged. The route epilogue owns phase.
    pub(in crate::native_world) fn step_castle_holder_source_slot(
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
                    && holder.model == CASTLE_SPELL_FAMILY
                    && holder.action == CASTLE_SPELL_FAMILY.saturating_mul(3)
            })
            .cloned()
        else {
            return None;
        };

        let prior_allocations = self.session.state.live.arena.castle_source_allocations();
        let parent_entity_index = holder.source_spell_parent_entity_index();
        let local_parent =
            parent_entity_index == self.session.state.live.shared_spells.player_entity.index;
        let parent = if local_parent {
            Some(self.session.state.live.shared_spells.player_entity.clone())
        } else {
            self.session
                .state
                .live
                .arena
                .entities
                .get(usize::from(parent_entity_index))
                .filter(|parent| {
                    parent_entity_index != 0
                        && parent.active
                        && parent.class == 3
                        && matches!(parent.model, 0 | 1)
                })
                .cloned()
        };
        let mut next_active_value = holder.active_value;
        let mut spawned = None;
        if holder.active_value <= 0 {
            // `sub_6D880` consumes the queued SetSpell word immediately at
            // the zero-W callback. word36 still decrements below.
            self.apply_castle_spell_holder_cleanup(holder_index);
        } else if let Some(parent) = parent {
            let fresh = holder.active_value == holder.activation_value.cast_signed();
            let parent_life = parent.life;
            let parent_mana = parent.mana;
            let parent_mana_regen = parent.mana_regen;
            let castle_mana = self
                .session
                .state
                .live
                .arena
                .castle_for_owner(holder.source_spell_parent_entity_index())
                .map(|castle| castle.mana);
            let predicate = parent_life >= 0
                && parent_mana >= 0
                && (holder.mana_regen == 0
                    || castle_mana.is_some_and(|mana| mana >= holder.mana_regen))
                && (!fresh || parent_mana >= holder.max_mana);
            if !predicate {
                // Source leaves cleanup for the next zero-W callback.
                next_active_value = 0;
            } else if fresh {
                let castle_shape = self.session.definition.collision_shapes().get(
                    crate::spells::castle::source::CASTLE_PROJECTILE_RENDER_INDEX,
                )?;
                let stage = self
                    .session
                    .state
                    .live
                    .arena
                    .castle_for_owner(holder.source_spell_parent_entity_index())
                    .map_or(1, |castle| castle.level.saturating_add(1));
                // Spells.cpp's Castle profile conversion feeds the source
                // Type_str_164 arrays: stage coefficient is 256 plus the
                // selected profile subspell index shifted by eight, while
                // the controller coefficient is the physical tier byte.
                let stage_coefficient =
                    256_i32.wrapping_add(i32::from(holder.subspell_index as i8) << 8);
                let _ = self
                    .session
                    .state
                    .live
                    .arena
                    .set_castle_stage_coefficient_for_owner(
                        parent_entity_index,
                        stage,
                        stage_coefficient as u16,
                    );
                let _ = self
                    .session
                    .state
                    .live
                    .arena
                    .set_castle_controller_coefficient_for_owner(
                        parent_entity_index,
                        stage,
                        holder.level_gate.clamp(0, 2).cast_unsigned(),
                    );
                // `sub_68DE0` charges before `sub_69AB0` attempts NewEvent;
                // allocation failure therefore retains the charge but leaves
                // W unchanged.
                let mana_regen = if parent_mana_regen >= 0 {
                    -holder.max_mana
                } else {
                    parent_mana_regen.wrapping_sub(holder.max_mana)
                };
                self.commit_spell_parent_mana_regen(parent_entity_index, mana_regen);

                // `sub_69AB0` calls `sub_68E50(parent, flyer, holder)` after
                // NewEvent succeeds.  The selected/left hand displaces the
                // raw parent position by yaw-512, the right hand by yaw+512;
                // a strict ground penetration rolls the displacement back.
                // The parent collision height and two A4 angle words are then used with
                // source-width wrapping into the new class-9/model-10 row.
                let (parent_position, parent_yaw, parent_pitch, actual_speed) =
                    if local_parent {
                        let state = &self.session.state.live.core.state;
                        (
                            state.position,
                            state.yaw,
                            state.display_pitch,
                            state.actual_speed,
                        )
                    } else {
                        (
                            parent.position,
                            parent.yaw,
                            parent.pitch,
                            parent.actual_speed,
                        )
                    };
                let launch_height = if local_parent {
                    if self.session.replay_policy.legacy_actor_collision_height {
                        self.session.state.live.core.state.entity_fov
                    } else {
                        self.session.state.live.arena.entities[usize::from(parent_entity_index)]
                            .array_fov()
                    }
                } else {
                    parent.array_fov()
                };
                let mut launch_position = parent_position;
                let direction_bits = parent.control_flags & 0x0300;
                let hand_yaw = if direction_bits & 0x0100 != 0 {
                    Some(parent_yaw.wrapping_sub(512))
                } else if direction_bits & 0x0200 != 0 {
                    Some(parent_yaw.wrapping_add(512))
                } else {
                    None
                };
                if let Some(hand_yaw) = hand_yaw {
                    crate::move_entity(&mut launch_position, hand_yaw, 0, crate::spells::castle::source::CASTLE_PROJECTILE_HAND_OFFSET);
                    let terrain = &self.session.state.live.terrain;
                    if terrain.ground_height(launch_position) > launch_position.z {
                        launch_position = parent_position;
                    }
                }
                launch_position.z = launch_position.z.wrapping_add(launch_height);

                let (aim_yaw, aim_pitch) = if local_parent {
                    let auxiliary = self
                        .session
                        .state
                        .live
                        .shared_spells
                        .beyond_sight_auxiliary();
                    (auxiliary.next_entity, auxiliary.entity_index2)
                } else {
                    self.session
                        .state
                        .live
                        .shared_spells
                        .players
                        .iter()
                        .find(|player| player.entity_index == parent_entity_index)
                        .and_then(|player| {
                            player.record.get(
                                PLAYER_LEGACY_RECORD_BYTES + 24..PLAYER_LEGACY_RECORD_BYTES + 28,
                            )
                        })
                        .map_or((0, 0), |bytes| {
                            (
                                i16::from_le_bytes([bytes[0], bytes[1]]),
                                i16::from_le_bytes([bytes[2], bytes[3]]),
                            )
                        })
                };
                let source_a4_byte_154 = self
                    .session
                    .state
                    .live
                    .rival_wizards
                    .get_in_arena(&self.session.state.live.arena, parent_entity_index)
                    .and_then(|dispatcher| {
                        dispatcher.source_byte_0x154_for_owner(parent_entity_index)
                    })
                    .unwrap_or_else(|| {
                        self.session
                            .state
                            .live
                            .shared_spells
                            .players
                            .iter()
                            .find(|player| player.entity_index == parent_entity_index)
                            .and_then(PlayerSnapshot::type_str_164_auxiliary)
                            .map_or(0, |carrier| carrier.byte_0x154_340)
                    });
                let launch_yaw = aim_yaw.wrapping_add(parent_yaw);
                let launch_pitch = aim_pitch.wrapping_add(parent_pitch);
                let terrain = &self.session.state.live.terrain;
                let mut axis_position = parent_position;
                crate::move_entity(&mut axis_position, launch_yaw, 0, crate::spells::castle::source::CASTLE_PROJECTILE_TARGET_DISTANCE);
                axis_position.z = terrain.ground_height(axis_position);
                spawned = self
                    .session
                    .state
                    .live
                    .arena
                    .spawn_castle_projectile_with_payload(
                        economy::castle_projectile::CastleProjectileLaunchPayload {
                            position: launch_position,
                            axis_position,
                            yaw: launch_yaw,
                            pitch: launch_pitch,
                            source_id_entity_index: parent_entity_index,
                            source_subspell_index: holder.subspell_index,
                            source_mana: holder.mana,
                            source_a4_byte_154,
                        },
                        holder_index,
                        actual_speed,
                        terrain,
                    );
                if let Some(spawned_slot) = spawned {
                    self.session
                        .state
                        .live
                        .arena
                        .set_castle_projectile_shape(spawned_slot, castle_shape);
                    // The A4 byte transfer and sound are success-only source
                    // epilogue writes; predicate or allocator failure leaves
                    // the parent byte and audio journal untouched.
                    let live = &mut self.session.state.live;
                    if let Some(dispatcher) = live
                        .rival_wizards
                        .get_mut_in_arena(&live.arena, parent_entity_index)
                    {
                        dispatcher.clear_source_byte_0x154_for_owner(parent_entity_index);
                    }
                    if let Some(player) = self
                        .session
                        .state
                        .live
                        .shared_spells
                        .players
                        .iter_mut()
                        .find(|player| player.entity_index == parent_entity_index)
                    {
                        player.set_source_cast_auxiliary(0);
                        if self
                            .session
                            .state
                            .live
                            .shared_spells
                            .local_player
                            .entity_index
                            == parent_entity_index
                        {
                            self.session.state.live.shared_spells.local_player = player.clone();
                        }
                    }
                    mark_source_audio_call(SourceAudioCallTag::InitialCastleLaunch);
                    self.push_flight_effect_with_cue(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::InitialCastleLaunch,
                        entity_index: spawned_slot,
                        player_index: -1,
                        sound_id: crate::spells::castle::source::CASTLE_PROJECTILE_SOUND,
                    }, Some(crate::campaign::journal::CampaignAudioCue::Spell(sim_definition::CampaignSpellAudioRole::CastleLaunch)));
                    next_active_value = holder.activation_value.cast_signed().wrapping_sub(1);
                }
            }
        }
        if let Some(authoritative) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
        {
            authoritative.active_value = next_active_value;
            authoritative.record[50..52].copy_from_slice(&next_active_value.to_le_bytes());
        }
        // word36 is the package record word at bytes 58..60. It is consumed
        // by every active action-6 callback, including invalid-parent and
        // zero-W cleanup callbacks; bytes 40..42 are the unrelated word24.
        if let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
        {
            let word_36 = u16::from_le_bytes(
                holder.record[58..60]
                    .try_into()
                    .expect("Castle holder word-36 extent"),
            );
            if word_36 != 0 {
                holder.record[58..60].copy_from_slice(&word_36.saturating_sub(1).to_le_bytes());
            }
        }
        if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut()
            && let Some(in_flight) = fire
                .holders
                .iter_mut()
                .find(|candidate| candidate.entity_index == holder_index)
        {
            in_flight.active_value = next_active_value;
        }
        self.session
            .state
            .live
            .arena
            .retire_new_castle_source_projections(&prior_allocations);
        spawned
    }

    /// `sub_5F890(caster, 0)` clears the originating model-2 holder's
    /// cooldown when `sub_11CB0` rejects the flyer site.
    pub(in crate::native_world) fn clear_castle_spell_holder_cooldown(
        &mut self,
        holder_index: u16,
    ) {
        let live = &mut self.session.state.live;
        clear_castle_spell_holder_cooldown(&mut live.shared_spells, &mut live.core, holder_index)
    }

    pub(super) fn commit_castle_holder_source_update(
        &mut self,
        owner: u16,
        busy: bool,
    ) -> std::result::Result<Option<u16>, String> {
        let live = &mut self.session.state.live;
        live.shared_spells.apply_castle_holder_source_update(
            &mut live.arena,
            &live.core.players,
            &live.rival_wizards,
            live.core.context.spell_fire.as_mut(),
            owner,
            busy,
        )
    }

    pub(super) fn step_dynamic_castle_holder(&mut self, pass: u8, source_slot: u16) -> bool {
        self.step_castle_holder_source_slot(source_slot);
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
                message: "dynamic Castle holder lost its shared entity projection".to_owned(),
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
                message: "dynamic Castle holder lost its source-arena projection".to_owned(),
            });
            return false;
        }
        // The active holder and the ordinary pickup share this NewEvent
        // carrier. Keep its phase current while action6 owns the callback;
        // cleanup can return it to action7 in this same visit.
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

fn clear_castle_spell_holder_cooldown(
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    holder_index: u16,
) {
    for holder in spells
        .pickups
        .iter_mut()
        .chain(spells.holders.iter_mut())
        .chain(spells.dynamic_pickups.iter_mut())
    {
        if holder.index == holder_index {
            holder.active_value = 0;
            holder.record[50..52].fill(0);
        }
    }
    // The source rejection occurs before the same outer pass's
    // `sync_spell_fire_authority` write-back.  Clear the in-flight
    // mirror as well so that authority cannot replay the pre-rejection
    // cooldown into the shared holder on that pass.
    if let Some(fire) = core.context.spell_fire.as_mut()
        && let Some(holder) = fire
            .holders
            .iter_mut()
            .find(|holder| holder.entity_index == holder_index)
    {
        holder.active_value = 0;
    }
}
