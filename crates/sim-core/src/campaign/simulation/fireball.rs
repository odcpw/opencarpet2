use super::{award_source_spell_experience, projectile_launch};
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
#[cfg(test)]
use crate::native_world::area_damage;
use crate::native_world::{
    CampaignSpellState, EntitySnapshot, EntitySpecialRelation, FIREBALL_SPELL_FAMILY,
    FireballProjectileOrigin, Mc2DispatchEvent, Mc2Simulation, PLAYER_SPELL_COUNT, PlayerSnapshot,
    RivalWizardRoster, SourceAudioCallTag, economy, mark_source_audio_call, source_target,
    support_spells,
};
use crate::{FlightEvent, Position};

impl Mc2Simulation {
    /// Source `sub_693F0` for the canonical Nyphur class-15/model-0/action-0
    /// holder.  The handler owns only the holder/parent transition and calls
    /// the shared class-9 arena for allocation; the following callback stays
    /// on the generic dynamic cursor.
    pub(in crate::native_world) fn step_rival_wizard_fireball_holder_source_slot(
        &mut self,
        holder_index: u16,
    ) -> Option<u16> {
        self.step_fireball_holder(holder_index, true)
    }

    /// Dispatch an imported holder after selecting its authoritative owner.
    pub(super) fn visit_fireball_holder(&mut self, slot: u16) -> Result<(), String> {
        if self.is_rival_holder(slot) {
            self.step_rival_wizard_fireball_holder_source_slot(slot);
        } else {
            // The selected source row is authoritative over a stale pickup.
            self.refresh_imported_spell_source_projection(slot)
                .map_err(|error| error.to_string())?;
            self.step_fireball_holder_source_slot(slot);
        }
        Ok(())
    }

    pub(super) fn step_dynamic_fireball_projectile(
        &mut self,
        pass: u8,
        source_slot: u16,
        settlement_memberships: Option<(&[Vec<u16>; 29], &[u16])>,
    ) -> bool {
        let live = &mut self.session.state.live;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            map_type: Some(live.terrain.map_type()),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let step = match crate::native_world::effects::step_projectile(
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            context,
            &[],
            0,
            settlement_memberships.map(|(models, players)| (players, models)),
        ) {
            Ok(step) => step,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        };
        if let Some(reflection) = step.reflection {
            let live = &mut self.session.state.live;
            support_spells::commit_reflection(
                &mut live.shared_spells,
                &mut live.arena,
                &mut live.core,
                reflection,
            );
        }
        step.live
    }

    /// `sub_6D880` cleanup for the direct family-0 holder.  Keep the profile
    /// lookup explicit: a queued unsupported tier or a non-family-0 row is a
    /// closed no-op rather than a neighboring-family fallback.
    pub(in crate::native_world) fn apply_fireball_spell_holder_cleanup(
        &mut self,
        holder_index: u16,
    ) {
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
                        .expect("queued Fireball SetSpell word extent"),
                )
            })
            .unwrap_or_default();
        if queued_spell == 0 {
            return;
        }
        let Some(tier) = queued_spell
            .checked_sub(1)
            .and_then(|value| u8::try_from(value).ok())
            .filter(|tier| *tier <= 2)
        else {
            return;
        };
        let owner = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .map(|holder| holder.source_spell_parent_entity_index())
            .unwrap_or(0);
        let Some(profile) =
            self.session
                .state
                .live
                .source_spell_profile(FIREBALL_SPELL_FAMILY, tier, owner)
        else {
            return;
        };
        if let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
            .filter(|holder| {
                holder.class == 15 && holder.model == FIREBALL_SPELL_FAMILY && holder.action == 0
            })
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

    /// Source `sub_693F0` for the ordinary class-15/model-0/action-0
    /// Fireball holder. The parent gate, allocator, A4 transfer, launch sound,
    /// source charge, W decrement, and word-36 epilogue retain their source
    /// order. In particular, an exhausted projectile allocation still charges
    /// the admitted cast but publishes neither a flyer nor launch sound.
    pub(in crate::native_world) fn step_fireball_holder_source_slot(
        &mut self,
        holder_index: u16,
    ) -> Option<u16> {
        self.step_fireball_holder(holder_index, false)
    }

    pub(super) fn fireball_auxiliary(&self, parent: &EntitySnapshot) -> (i16, i16, u8, bool) {
        let live = &self.session.state.live;
        fireball_auxiliary(
            &live.arena,
            &live.shared_spells,
            &live.core,
            &live.rival_wizards,
            parent,
        )
    }

    pub(super) fn clear_fireball_auxiliary(&mut self, parent: &EntitySnapshot) {
        let live = &mut self.session.state.live;
        clear_fireball_auxiliary(
            &mut live.arena,
            &mut live.shared_spells,
            &mut live.core,
            &mut live.rival_wizards,
            parent,
        )
    }

    pub(super) fn spawn_fireball_from_holder(
        &mut self,
        holder: &EntitySnapshot,
        parent: &EntitySnapshot,
        source_life: u8,
    ) -> Option<u16> {
        let owner = holder.source_spell_parent_entity_index();
        let power = self.session.state.live.shared_spells.effective_holder_power(holder);
        let properties = self.session.definition.fireball_properties;
        let slot = {
            let live = &mut self.session.state.live;
            live.arena
                .allocate_source_slot_with_terrain(&mut live.terrain)?
        };
        let alias = slot == owner;
        let origin = if alias {
            Position::default()
        } else {
            parent.position
        };
        {
            let live = &mut self.session.state.live;
            live.arena.retire_previous_source_projection(slot);
            live.arena
                .objects
                .initialize_fireball_projectile_with_properties(
                    slot,
                    economy::fireball::FireballProjectileLaunchPayload {
                        origin: FireballProjectileOrigin::PlayerSpell,
                        position: origin,
                        yaw: 0,
                        pitch: 0,
                        axis_position: Position::default(),
                        source_id_entity_index: slot,
                        holder_entity_index: 0,
                        source_subspell_index: 100,
                        source_mana: 50,
                        source_dword_0x10: 0,
                        target_source_entity_index: 0,
                        target_class: 0,
                        target_model: 0,
                    },
                    parent.actual_speed,
                    source_life,
                    properties,
                )?;
            crate::world::effects::lighting::admit_source(
                &mut live.arena,
                &live.terrain,
                slot,
                origin,
                crate::world::effects::lighting::SourceLight::Fireball,
            );
        }
        // sub_6DCA0 receives speed by value, then sub_693F0 rereads the
        // fixed parent pointer after NewEvent and all constructor work.
        let current_parent = {
            let live = &self.session.state.live;
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            context.collision_shapes = self.session.definition.collision_shapes();
            source_target::status_parent(&live.arena, context, owner)
                .ok()
                .flatten()?
        };
        let (aux_yaw, aux_pitch, byte, local) = self.fireball_auxiliary(&current_parent);
        let position =
            projectile_launch::launch_position(&current_parent, self.canonical_terrain());
        let yaw = aux_yaw.wrapping_add(current_parent.yaw);
        let pitch = aux_pitch.wrapping_add(current_parent.pitch);
        let mut axis = if alias {
            position
        } else {
            current_parent.position
        };
        crate::move_entity(
            &mut axis,
            if alias {
                aux_yaw.wrapping_add(yaw)
            } else {
                yaw
            },
            if alias {
                aux_pitch.wrapping_add(pitch)
            } else {
                pitch
            },
            properties.aim_distance,
        );
        {
            let live = &mut self.session.state.live;
            let projectile = live
                .arena
                .objects
                .fireball_projectiles
                .iter_mut()
                .find(|row| row.source_entity_index == slot)
                .expect("new Fireball carrier");
            projectile.position = position;
            projectile.owner_entity_index = current_parent.source_id;
            projectile.holder_entity_index = holder.index;
            projectile.source_subspell_index = if slot == holder.index { 100 } else { power };
            projectile.payload = i32::from(projectile.source_subspell_index);
            projectile.source_mana = if slot == holder.index {
                50
            } else {
                holder.mana
            };
            projectile.yaw = yaw;
            projectile.pitch = pitch;
            projectile.dword_0x10 = i32::from(byte);
            projectile.axis_position = axis;
            if local {
                projectile.visual_index = properties.local_render_index;
            }
            live.arena
                .objects
                .source_owner
                .insert(slot, current_parent.source_id);
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                position,
                true,
                false,
            )
            .expect("source-allocated Fireball map membership");
        }
        #[cfg(test)]
        area_damage::trace_fireball_launch(
            &self.session.state.live.arena,
            slot,
            current_parent.source_id,
        );
        self.clear_fireball_auxiliary(&current_parent);
        mark_source_audio_call(SourceAudioCallTag::ProjectileDeliveryLaunch);
        self.push_flight_effect_with_cue(
            FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::FireballLaunch,
                entity_index: owner,
                player_index: -1,
                sound_id: self.session.state.live.fireball_launch_sound_id,
            },
            local.then_some(crate::campaign::journal::CampaignAudioCue::FireballLaunch),
        );
        Some(slot)
    }

    pub(super) fn step_fireball_holder(&mut self, holder_index: u16, raw: bool) -> Option<u16> {
        let live = &self.session.state.live;
        let holder = if raw {
            live.arena.entities.get(usize::from(holder_index))
        } else {
            live.shared_spells.pickup(holder_index)
        }
        .filter(|holder| {
            holder.active
                && holder.index == holder_index
                && holder.class == 15
                && holder.model == FIREBALL_SPELL_FAMILY
                && holder.action == 0
        })?
        .clone();
        let owner = holder.source_spell_parent_entity_index();
        let tier = u8::try_from(holder.level_gate)
            .ok()
            .filter(|tier| *tier < 3)?;
        let source_life =
            self.session.definition.fireball_properties.tiers[usize::from(tier)].source_life;
        let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        context.spells = Some(&live.shared_spells);
        context.collision_shapes = self.session.definition.collision_shapes();
        let parent = source_target::status_parent(&live.arena, context, owner)
            .ok()
            .flatten();
        let castle = parent.as_ref().and_then(|parent| {
            source_target::status_castle_mana(&live.arena, &live.shared_spells, parent)
                .ok()
                .flatten()
        });
        let fresh = holder.active_value == holder.activation_value.cast_signed();
        let admitted = parent.as_ref().is_some_and(|parent| {
            parent.life >= 0
                && parent.mana >= 0
                && (holder.mana_regen == 0 || castle.is_some_and(|mana| mana >= holder.mana_regen))
                && (!fresh || parent.mana >= holder.max_mana)
        });
        let transition =
            crate::spell_activation::fireball::step(crate::spell_activation::fireball::Input {
                active: holder.active_value,
                duration: holder.activation_value.cast_signed(),
                timer: u16::from_le_bytes([holder.record[58], holder.record[59]]),
                parent_present: parent.is_some(),
                gate: admitted,
            });
        let spawned = if transition.launch {
            parent
                .as_ref()
                .and_then(|parent| self.spawn_fireball_from_holder(&holder, parent, source_life))
        } else {
            None
        };
        let parent = if spawned.is_some() {
            let live = &self.session.state.live;
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            context.collision_shapes = self.session.definition.collision_shapes();
            source_target::status_parent(&live.arena, context, owner)
                .ok()
                .flatten()
        } else {
            parent
        };
        if transition.charge
            && let Some(parent) = parent.as_ref()
            && (fresh || parent.mana_regen > 0)
        {
            let cost = if spawned == Some(holder_index) {
                0
            } else {
                holder.max_mana
            };
            let mana_regen = if fresh {
                if parent.mana_regen >= 0 {
                    cost.wrapping_neg()
                } else {
                    parent.mana_regen.wrapping_sub(cost)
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
        // A constructor can replace the holder address. Never publish the
        // predecessor's timer into the new projectile's typed carrier.
        if spawned == Some(holder_index) {
            let row = &mut self.session.state.live.arena.entities[usize::from(holder_index)];
            row.active_value = row.active_value.wrapping_sub(1);
            row.record[50..52].copy_from_slice(&row.active_value.to_le_bytes());
            let timer = u16::from_le_bytes([row.record[58], row.record[59]]);
            if timer != 0 {
                row.record[58..60].copy_from_slice(&timer.wrapping_sub(1).to_le_bytes());
            }
        } else {
            let live = &mut self.session.state.live;
            let current = if raw {
                live.arena.entities.get_mut(usize::from(holder_index))
            } else {
                live.shared_spells.pickup_mut(holder_index)
            };
            if let Some(current) =
                current.filter(|row| row.class == 15 && row.model == 0 && row.action == 0)
            {
                current.active_value = transition.active;
                current.record[50..52].copy_from_slice(&transition.active.to_le_bytes());
                current.record[58..60].copy_from_slice(&transition.timer.to_le_bytes());
            }
            if transition.expired {
                if raw {
                    self.apply_rival_wizard_holder_cleanup(holder_index, FIREBALL_SPELL_FAMILY, 0);
                } else {
                    self.apply_fireball_spell_holder_cleanup(holder_index);
                }
            }
            if !raw
                && let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut()
                && let Some(in_flight) = fire
                    .holders
                    .iter_mut()
                    .find(|row| row.entity_index == holder_index)
            {
                in_flight.active_value = transition.active;
            }
        }
        spawned
    }
}

impl Mc2Simulation {
    /// Run a scheduled Fireball carrier and publish its source-order consequences.
    pub(super) fn visit_fireball_projectile(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: crate::native_world::ArenaObjectKind,
        pass_start_capture_slots: &[u16],
        pass_start_class3_slots: &[u16],
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        effect_lists: &crate::native_world::area_damage::EffectLists,
    ) -> Result<(), String> {
        let step = {
            let live = &mut self.session.state.live;
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                collision_shapes: self.session.definition.collision_shapes(),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let owner_range = projectile_owner_range(
                &live.arena,
                &self.session.definition.presentation.entity_parameters,
                source_slot,
            );
            let capture_slots = if effect_lists.is_current(&live.arena) {
                pass_start_capture_slots
            } else {
                &[]
            };
            let teams = live.core.coop_teams();
            let team_owner = teams.and_then(|teams| {
                live.arena.fireball_projectiles().iter().find(|row| {
                    row.active && row.source_entity_index == source_slot
                        && teams.team_of(row.owner_entity_index).is_some()
                }).map(|row| (teams, row.owner_entity_index, row.target_source_entity_index))
            });
            let class3 = crate::combat::projectile::hostile_guidance_slots(
                pass_start_class3_slots,
                &live.arena,
                teams,
                team_owner.map_or(0, |(_, owner, _)| owner),
            );
            if team_owner.is_some_and(|(teams, owner, target)| {
                teams.allied_targets(&live.arena, owner, target)
            }) {
                let row = live.arena.objects.fireball_projectiles.iter_mut()
                    .find(|row| row.active && row.source_entity_index == source_slot)
                    .expect("active projectile was read above");
                row.target_source_entity_index = 0;
                row.acquisition_attempted = false;
            }
            let empty_models = std::array::from_fn(|_| Vec::new());
            let frozen_targets = if effect_lists.is_current(&live.arena) {
                (class3.as_ref(), pass_start_class5_model_slots)
            } else {
                (&[][..], &empty_models)
            };
            crate::native_world::effects::step_projectile_with_accuracy_policy(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                source_slot,
                context,
                capture_slots,
                owner_range,
                Some(frozen_targets),
                self.session.replay_policy.legacy_source_results,
            )?
        };
        if let Some(reflection) = step.reflection {
            let live = &mut self.session.state.live;
            support_spells::commit_reflection(
                &mut live.shared_spells,
                &mut live.arena,
                &mut live.core,
                reflection,
            );
        }
        if let Some(holder_slot) = step.captured_holder {
            let rival = self.is_rival_holder(holder_slot);
            let live = &mut self.session.state.live;
            let mut context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
            context.spells = Some(&live.shared_spells);
            let current = source_target::read(&live.arena, context, holder_slot)?;
            commit_captured_holder(
                &mut live.arena,
                &mut live.shared_spells,
                live.core.context.spell_fire.as_mut(),
                holder_slot,
                rival,
                current.as_ref().map(|row| (row.class, row.model)),
            );
        }
        if let Some((owner, hit)) = step.accuracy {
            let live = &mut self.session.state.live;
            record_projectile_accuracy(&mut live.core.players, &mut live.shared_spells, owner, hit);
        }
        if let (Some(owner), Some(family)) = (step.direct_hit_owner, step.direct_hit_family) {
            let live = &self.session.state.live;
            if invalid_human_hit_family(&live.arena, &live.shared_spells, owner, family) {
                return Err(format!(
                    "Fireball {source_slot} current holder family {family} exceeds the human spell table"
                ));
            }
            award_source_spell_experience(&mut self.session.state.live, owner, family, 1);
        }
        self.append_new_economy_events(pass, source_slot);
        if step.live {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind,
            });
        }
        Ok(())
    }
}

fn projectile_owner_range(arena: &SourceArena, parameters: &[[u8; 34]], slot: u16) -> u16 {
    arena
        .fireball_projectiles()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .and_then(|row| arena.entities.get(usize::from(row.owner_entity_index)))
        .and_then(|owner| owner.parameter_relation)
        .and_then(|index| parameters.get(usize::from(index)))
        .map_or(0, |row| u16::from_le_bytes([row[28], row[29]]))
}

fn commit_captured_holder(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    fire: Option<&mut crate::SpellFireContext>,
    slot: u16,
    rival: bool,
    current_identity: Option<(u8, u8)>,
) {
    if current_identity != Some((15, 0)) {
        return;
    }
    if let Some(raw) = arena.entities.get_mut(usize::from(slot)) {
        raw.active_value = 1;
        raw.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
    }
    if !rival {
        if let Some(holder) = spells.pickup_mut(slot) {
            holder.active_value = 1;
            holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
        }
        if let Some(fire) = fire
            && let Some(holder) = fire.holders.iter_mut().find(|row| row.entity_index == slot)
        {
            holder.active_value = 1;
        }
    }
}

fn record_projectile_accuracy(
    core_players: &mut [PlayerSnapshot],
    spells: &mut CampaignSpellState,
    owner: u16,
    hit: bool,
) {
    for player in core_players
        .iter_mut()
        .chain(spells.players.iter_mut())
        .filter(|player| player.entity_index == owner)
    {
        player.projectile_attempts = player.projectile_attempts.wrapping_add(1);
        if hit {
            player.projectile_hits = player.projectile_hits.wrapping_add(1);
        }
    }
    if spells.local_player.entity_index == owner
        && let Some(player) = spells.players.iter().find(|row| row.entity_index == owner)
    {
        spells.local_player = player.clone();
    }
}

fn invalid_human_hit_family(
    arena: &SourceArena,
    spells: &CampaignSpellState,
    owner: u16,
    family: u8,
) -> bool {
    spells.mission_rewards().allows_experience()
        && usize::from(family) >= PLAYER_SPELL_COUNT
        && arena.live_arena_cursor_row(owner).is_none()
        && arena
            .entities
            .get(usize::from(owner))
            .is_some_and(|row| row.active && row.class == 3 && row.model == 0)
        && spells.players.iter().any(|row| row.entity_index == owner)
}

/// Select the source-ordered Fireball holder carrier, preserving the local
/// enabled-holder check for the cached row and the raw-row fallback.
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
        .find(|holder| {
            is_source_holder(holder)
                && holder.index == slot
                && slot
                    == spells.local_player.enabled_spell_holders[usize::from(FIREBALL_SPELL_FAMILY)]
        })
        .or_else(|| (!dynamic_row && current.index == slot).then_some(current))
}

pub(super) fn is_source_holder(row: &EntitySnapshot) -> bool {
    row.active && row.class == 15 && row.model == FIREBALL_SPELL_FAMILY && row.action == 0
}

fn fireball_auxiliary(
    arena: &SourceArena,
    spells: &CampaignSpellState,
    core: &CanonicalRuntimeState,
    rivals: &RivalWizardRoster,
    parent: &EntitySnapshot,
) -> (i16, i16, u8, bool) {
    match parent.special_relation {
        EntitySpecialRelation::GlobalSpecialState => (
            spells.global_special_state.input_yaw,
            spells.global_special_state.input_pitch,
            spells.global_special_state.cast_auxiliary,
            false,
        ),
        EntitySpecialRelation::PlayerState(index) => {
            let Some(player) = spells
                .players
                .iter()
                .chain(core.players.iter())
                .find(|player| player.slot == index)
            else {
                return (0, 0, 0, false);
            };
            let local = index == spells.local_player.slot;
            let (yaw, pitch) = if local {
                let aux = spells.beyond_sight_auxiliary();
                (aux.next_entity, aux.entity_index2)
            } else {
                projectile_launch::saved_player_aim(player).unwrap_or((0, 0))
            };
            let byte = arena
                .handle(player.entity_index)
                .and_then(|handle| rivals.get(handle))
                .map(|dispatcher| dispatcher.source_byte_0x154())
                .or_else(|| {
                    player
                        .type_str_164_auxiliary()
                        .map(|aux| aux.byte_0x154_340)
                })
                .unwrap_or(0);
            (yaw, pitch, byte, local)
        }
        _ => (0, 0, 0, false),
    }
}

fn clear_fireball_auxiliary(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    rivals: &mut RivalWizardRoster,
    parent: &EntitySnapshot,
) {
    match parent.special_relation {
        EntitySpecialRelation::GlobalSpecialState => spells.global_special_state.cast_auxiliary = 0,
        EntitySpecialRelation::PlayerState(index) => {
            for player in spells
                .players
                .iter_mut()
                .chain(core.players.iter_mut())
                .filter(|player| player.slot == index)
            {
                player.set_source_cast_auxiliary(0);
                if let Some(handle) = arena.handle(player.entity_index)
                    && let Some(dispatcher) = rivals.get_mut(handle)
                {
                    dispatcher.clear_source_byte_0x154();
                }
            }
            if let Some(player) = spells
                .players
                .iter()
                .find(|player| player.entity_index == spells.local_player.entity_index)
            {
                spells.local_player = player.clone();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
pub(super) mod autoaim_tests {
    use super::*;
    use crate::PlayerCommand;
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::combat::projectile::projectile_guidance_angles;
    use crate::spells::fireball::{
        FIREBALL_HOMING_PITCH_TURN_LIMIT, FIREBALL_HOMING_YAW_TURN_LIMIT,
        FIREBALL_INITIAL_YAW_TURN_LIMIT,
    };

    fn open_mission(level: u16) -> Mc2Simulation {
        let mut sim = CampaignSession::open(
            crate::campaign::test_fixtures::installed_ordinary_package(level),
            CampaignSelection::ordinary(level).unwrap(),
        )
        .unwrap()
        .simulation()
        .clone();
        // Step a few neutral ticks so pass-1 adoption/spawns (bees, archers, etc.) run.
        for _ in 0..5 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
        }
        sim
    }

    pub(in crate::native_world::simulation) fn spawn_player_fireball_with_offset(
        sim: &mut Mc2Simulation,
        target_pos: Position,
        target_vertical_offset: i16,
        target_model: u8,
        yaw_offset: i16,
        pitch_offset: i16,
        player_dz: i16,
        allow_direct_spawn_without_holder: bool,
    ) -> Option<u16> {
        let player_slot = sim.state.entity_index;
        let mut player_pos = target_pos;
        // Place player ~1,800 world units south (+Y) of target, well within 5,120 range.
        player_pos.y = target_pos.y.wrapping_add(1_800);
        // Ensure player starts well clear of terrain hills between player and target.
        let mut max_ground = crate::FlightWorld::ground_height(sim.canonical_terrain(), player_pos);
        for frac in 1..=4_u16 {
            let probe = Position {
                x: target_pos.x,
                y: target_pos.y.wrapping_add(1_800 / 4 * frac),
                z: target_pos.z,
            };
            max_ground = max_ground.max(crate::FlightWorld::ground_height(
                sim.canonical_terrain(),
                probe,
            ));
        }
        player_pos.z = target_pos
            .z
            .saturating_add(player_dz)
            .max(max_ground.saturating_add(256));
        sim.set_entity_position(player_slot, player_pos).unwrap();
        // Step a few neutral ticks so proximity prepass wakes nearby creatures.
        for _ in 0..4 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
        }
        let player_state = sim.state;
        let player_entity = sim.entities()[usize::from(player_slot)].clone();
        // Account for left-hand launch offset (+0x100 flag -> yaw - 512, dist 256, z + fov).
        let mut launch_pos = player_state.position;
        let hand_yaw = player_state.yaw.wrapping_sub(512);
        crate::move_entity(&mut launch_pos, hand_yaw, 0, 256);
        if crate::FlightWorld::ground_height(sim.canonical_terrain(), launch_pos) > launch_pos.z {
            launch_pos = player_state.position;
        }
        launch_pos.z = launch_pos.z.wrapping_add(player_entity.array_fov());

        let target_top = crate::native_world::guided_projectile::centre(
            target_pos,
            target_model,
            target_vertical_offset,
        );
        let (exact_yaw, exact_pitch) = projectile_guidance_angles(launch_pos, target_top);
        let aim_yaw = exact_yaw.wrapping_add(yaw_offset);
        let aim_pitch = exact_pitch.wrapping_add(pitch_offset);

        let before_slots: std::collections::BTreeSet<u16> = sim
            .world_objects()
            .fireball_projectiles()
            .iter()
            .filter(|row| row.active && row.owner_entity_index == player_slot)
            .map(|row| row.source_entity_index)
            .collect();

        let has_fireball_holder = sim.shared_spells().local_player.enabled_spell_holders[0] != 0;
        if has_fireball_holder {
            let live = &mut sim.session.state.live;
            live.arena.entities[usize::from(player_slot)].set_mana(50_000);
            live.shared_spells.player_entity.set_mana(50_000);
            live.shared_spells.caster.mana = 50_000;
            live.shared_spells.player_mana = 50_000;
            // Cast left-hand Fireball (flag 0x10) with explicit look_yaw / look_pitch offsets.
            let look_yaw = aim_yaw.wrapping_sub(player_state.yaw);
            let look_pitch = aim_pitch.wrapping_sub(player_state.display_pitch);
            sim.step_outer_turn(
                PlayerCommand {
                    flags: 0x10,
                    argument_6: look_yaw.cast_unsigned(),
                    argument_8: look_pitch.cast_unsigned(),
                    ..PlayerCommand::default()
                },
                0,
            );
            return sim
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|row| {
                    row.active
                        && row.owner_entity_index == player_slot
                        && !before_slots.contains(&row.source_entity_index)
                })
                .map(|row| row.source_entity_index);
        }

        if !allow_direct_spawn_without_holder {
            return None;
        }
        // For standalone mid-campaign levels opened without carry-over spell holders,
        // allocate a canonical PlayerSpell Fireball identically to spawn_fireball_from_holder.
        let properties = sim.session.definition.fireball_properties;
        let live = &mut sim.session.state.live;
        let slot = live
            .arena
            .allocate_source_slot_with_terrain(&mut live.terrain)?;
        live.arena.retire_previous_source_projection(slot);
        let (direct_yaw, direct_pitch) =
            projectile_guidance_angles(player_state.position, target_top);
        let direct_aim_yaw = direct_yaw.wrapping_add(yaw_offset);
        let direct_aim_pitch = direct_pitch.wrapping_add(pitch_offset);
        live.arena
            .objects
            .initialize_fireball_projectile_with_properties(
                slot,
                economy::fireball::FireballProjectileLaunchPayload {
                    origin: FireballProjectileOrigin::PlayerSpell,
                    position: player_state.position,
                    yaw: direct_aim_yaw,
                    pitch: direct_aim_pitch,
                    axis_position: player_state.position,
                    source_id_entity_index: player_slot,
                    holder_entity_index: 0,
                    source_subspell_index: 250,
                    source_mana: 50,
                    source_dword_0x10: 0,
                    target_source_entity_index: 0,
                    target_class: 0,
                    target_model: 0,
                },
                player_entity.actual_speed,
                0,
                properties,
            )?;
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            slot,
            player_state.position,
            true,
            false,
        )
        .unwrap();
        Some(slot)
    }

    fn first_live_target(
        sim: &Mc2Simulation,
        preferred_model: Option<u8>,
    ) -> (u16, u8, u8, Position, i16, i32) {
        let live = &sim.session.state.live;
        let ctx = source_target::Context {
            spells: Some(&live.shared_spells),
            map_type: Some(live.terrain.map_type()),
            collision_shapes: sim.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let models = sim.source_arena().rebuilt_class5_model_slots();
        let search_order: Vec<usize> = preferred_model
            .into_iter()
            .map(usize::from)
            .chain((0..models.len()).filter(|&m| m != 22 && Some(m as u8) != preferred_model))
            .collect();
        for model in search_order {
            for &slot in &models[model] {
                if let Ok(Some(view)) = source_target::read(&live.arena, ctx, slot)
                    && view.active
                    && view.life > 0
                    && view.source_id != sim.state.entity_index
                {
                    let voff = view.collision.map_or(0, |c| c.vertical_offset);
                    return (slot, view.class, view.model, view.position, voff, view.life);
                }
            }
        }
        panic!("no live class-5 target found in mission; models={models:?}");
    }

    #[test]
    fn player_fireball_autoaim_mission1_yaw_and_pitch_guidance() {
        let mut sim = open_mission(1);
        // Activate Mission 1 authored group 6 so airborne Fireflies (model 19) are live.
        let _ = sim.activate_authored_group_prerequisite_for_test(6);
        for _ in 0..3 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
        }
        // Pick an airborne Mission 1 Firefly (model 19) for clear line-of-sight flight.
        let (target_slot, _target_class, target_model, target_pos, target_voff, _target_life) =
            first_live_target(&sim, Some(19));

        // 1) Off-axis in BOTH yaw (+60 ≈ 10.5°) and pitch (+50 ≈ 8.8°), player higher than target.
        {
            let mut s = sim.clone();
            let fb_slot = spawn_player_fireball_with_offset(
                &mut s,
                target_pos,
                target_voff,
                target_model,
                60,
                50,
                300,
                false,
            )
            .expect("player cast spawns a Fireball");

            let mut acquired_seen = false;
            let mut prev_yaw = None;
            let mut prev_pitch = None;
            let mut curved_yaw_steps = 0_u32;
            let mut hit_target = false;
            let read_life = |sim: &Mc2Simulation| -> i32 {
                let live = &sim.session.state.live;
                let ctx = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    collision_shapes: sim.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                source_target::read(&live.arena, ctx, target_slot)
                    .ok()
                    .flatten()
                    .map_or(-1, |v| v.life)
            };
            let initial_life = read_life(&s);

            for tick in 0..24 {
                if let Some(fb) = s
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|r| r.source_entity_index == fb_slot)
                {
                    if fb.target_source_entity_index == target_slot {
                        if !acquired_seen {
                            // First acquired step snaps pitch directly to desired fov.
                            assert_eq!(
                                fb.pitch, fb.fov,
                                "initial acquisition must snap pitch to target fov"
                            );
                        }
                        acquired_seen = true;
                        assert!(
                            fb.acquisition_attempted,
                            "tick {tick}: acquisition_attempted must be set after capture"
                        );
                        if let Some(p) = prev_yaw {
                            let step = crate::angle_distance(i32::from(p), i32::from(fb.yaw));
                            assert!(
                                step <= FIREBALL_HOMING_YAW_TURN_LIMIT,
                                "tick {tick}: subsequent yaw step {step} exceeded homing limit {FIREBALL_HOMING_YAW_TURN_LIMIT}"
                            );
                            if step > 0 {
                                curved_yaw_steps += 1;
                            }
                        }
                        if let Some(p) = prev_pitch {
                            let step = crate::angle_distance(i32::from(p), i32::from(fb.pitch));
                            assert!(
                                step <= FIREBALL_HOMING_PITCH_TURN_LIMIT,
                                "tick {tick}: subsequent pitch step {step} exceeded homing limit {FIREBALL_HOMING_PITCH_TURN_LIMIT}"
                            );
                        }
                        prev_yaw = Some(fb.yaw);
                        prev_pitch = Some(fb.pitch);
                    }
                }
                if read_life(&s) < initial_life {
                    hit_target = true;
                    break;
                }
                s.step_outer_turn(PlayerCommand::default(), 0);
            }
            assert!(
                acquired_seen,
                "off-axis player Fireball must acquire Mission 1 target (slot {target_slot}, model {target_model})"
            );
            assert!(
                curved_yaw_steps >= 1,
                "acquired Fireball must continue homing in yaw across subsequent ticks"
            );
            assert!(
                hit_target,
                "off-axis (+60 yaw, +50 pitch) Fireball must curve onto and damage the target"
            );
        }

        // 2) Vertical pitch sign check: player ABOVE target (must descend) & BELOW target (must climb).
        for (label, player_dz, elevate_target, pitch_offset) in [
            ("above_target_steers_down", 500_i16, 0_i16, -60_i16),
            ("below_target_steers_up", -400_i16, 900_i16, 60_i16),
        ] {
            let mut s = sim.clone();
            let mut pos = target_pos;
            if elevate_target != 0 {
                pos.z = pos.z.saturating_add(elevate_target);
                if let Some(row) = s
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .authored_class5
                    .iter_mut()
                    .find(|r| r.source_entity_index == target_slot)
                {
                    row.position = pos;
                } else {
                    s.session.state.live.arena.entities[usize::from(target_slot)].set_position(pos);
                }
            }

            let fb_slot = spawn_player_fireball_with_offset(
                &mut s,
                pos,
                target_voff,
                target_model,
                0,
                pitch_offset,
                player_dz,
                false,
            )
            .expect("player cast spawns Fireball");

            let mut fb = s
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|r| r.source_entity_index == fb_slot)
                .copied()
                .unwrap();
            if !fb.acquisition_attempted {
                s.step_outer_turn(PlayerCommand::default(), 0);
                fb = s
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|r| r.source_entity_index == fb_slot)
                    .copied()
                    .unwrap();
            }
            assert_eq!(
                fb.target_source_entity_index, target_slot,
                "{label}: fireball must acquire target"
            );
            let z_before = fb.position.z;
            s.step_outer_turn(PlayerCommand::default(), 0);
            let fb_after = s
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|r| r.source_entity_index == fb_slot)
                .copied()
                .unwrap();
            let target_z = pos.z.wrapping_add(target_voff);
            if z_before > target_z {
                assert!(
                    fb_after.position.z < z_before,
                    "{label}: fireball at z={z_before} aiming at target z={target_z} must descend, got z={}",
                    fb_after.position.z
                );
            } else {
                assert!(
                    fb_after.position.z > z_before,
                    "{label}: fireball at z={z_before} aiming at target z={target_z} must climb, got z={}",
                    fb_after.position.z
                );
            }
        }

        // 3) Outside acquisition cone (yaw +160 > 0x71 = 113): must NOT acquire!
        {
            let mut s = sim.clone();
            let fb_slot = spawn_player_fireball_with_offset(
                &mut s,
                target_pos,
                target_voff,
                target_model,
                160,
                0,
                200,
                false,
            )
            .expect("player cast spawns Fireball");
            s.step_outer_turn(PlayerCommand::default(), 0);
            let fb = s
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|r| r.source_entity_index == fb_slot)
                .copied()
                .unwrap();
            assert_eq!(
                fb.target_source_entity_index, 0,
                "target outside ±0x71 cone must NOT be acquired"
            );
            assert!(
                fb.acquisition_attempted,
                "missed acquisition must still mark acquisition_attempted = true"
            );
        }
        assert_eq!(FIREBALL_INITIAL_YAW_TURN_LIMIT, 34);
    }

    #[test]
    fn player_fireball_autoaim_mission2_rival_and_mission_sweep() {
        // Test Mission 2 (Day): Rival Wizard Nyphur (class 3, model 1).
        let sim2 = open_mission(2);
        if let Some(rival) = sim2
            .entities()
            .iter()
            .find(|row| row.active && row.class == 3 && row.model == 1 && row.life > 0)
            .cloned()
        {
            let mut s = sim2.clone();
            let fb_slot = spawn_player_fireball_with_offset(
                &mut s,
                rival.position,
                rival.collision_target().collision_vertical_offset,
                rival.model,
                -55,
                40,
                200,
                false,
            )
            .expect("cast at Rival");
            s.step_outer_turn(PlayerCommand::default(), 0);
            let fb = s
                .world_objects()
                .fireball_projectiles()
                .iter()
                .find(|r| r.source_entity_index == fb_slot)
                .copied()
                .unwrap();
            assert_eq!(
                fb.target_source_entity_index, rival.index,
                "Mission 2 off-axis Fireball must acquire Rival Wizard (slot {})",
                rival.index
            );
        }

        // Sweep Missions 1..=10 and verify every distinct live enemy class-5 model can be acquired
        // cleanly without error when the player is nearby and fires slightly off-axis (+45 yaw).
        let mut tested_models = std::collections::BTreeSet::new();
        for level in 1..=10 {
            let base = open_mission(level);
            let model_slots = base.source_arena().rebuilt_class5_model_slots();
            for (model, slots) in model_slots.iter().enumerate() {
                if model == 22 || slots.is_empty() || tested_models.contains(&model) {
                    continue;
                }
                let slot = slots[0];
                let mut s = base.clone();
                let live = &s.session.state.live;
                let ctx = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    collision_shapes: s.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let Some(view) = source_target::read(&live.arena, ctx, slot).unwrap() else {
                    continue;
                };
                if view.source_id == s.state.entity_index {
                    continue;
                }
                let voff = view.collision.map_or(0, |c| c.vertical_offset);
                let Some(fb_slot) = spawn_player_fireball_with_offset(
                    &mut s,
                    view.position,
                    voff,
                    model as u8,
                    45,
                    0,
                    200,
                    true,
                ) else {
                    continue;
                };
                s.step_outer_turn(PlayerCommand::default(), 0);
                // Ensure no dispatch errors occurred during fireball acquisition/step.
                let errors: Vec<_> = s
                    .dispatch_events()
                    .iter()
                    .filter(|e| matches!(e, Mc2DispatchEvent::Error { .. }))
                    .collect();
                assert!(
                    errors.is_empty(),
                    "level {level} model {model} slot {slot} produced dispatch errors: {errors:?}"
                );
                let fb = s
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|r| r.source_entity_index == fb_slot)
                    .copied();
                if let Some(fb) = fb {
                    assert_ne!(
                        fb.target_source_entity_index, 0,
                        "level {level} class5 model {model} (slot {slot}) was NOT acquired by +45 yaw off-axis player Fireball! fb={fb:?}"
                    );
                    tested_models.insert(model);
                }
            }
        }
        assert!(
            tested_models.len() >= 10,
            "expected to verify at least 10 distinct class-5 models across Missions 1..=10, got {tested_models:?}"
        );
    }
}
