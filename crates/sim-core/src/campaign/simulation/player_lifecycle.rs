use super::award_source_spell_experience;
#[cfg(test)]
use super::test_trace::{
    ActorContactDamageReceipt, CREATURE17_TRACE, CURRENT_ACTOR_CONTACT_SOURCE, FIREFLY_ATTACK_TRACE,
};
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    EntitySpecialRelation, SettlementState, CampaignSpellState,
    Mc2DispatchEvent, Mc2Simulation, NativeWorldError, RenderableMapSeed, Result, SessionTerrain,
    area_damage, next_rng16, player_damage, source_target,
};
use crate::{FlightWorld, Position};

impl Mc2Simulation {
    pub(super) fn step_dynamic_player_death_marker(&mut self, pass: u8, source_slot: u16) -> bool {
        let result = (|| -> std::result::Result<bool, String> {
            let live = &mut self.session.state.live;
            let Some(marker) = live
                .arena
                .player_death_markers
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .copied()
            else {
                return Ok(false);
            };
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                collision_shapes: self.session.definition.collision_shapes(),
                map_type: Some(live.terrain.map_type()),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let possessor_class =
                source_target::read(&live.arena, context, marker.pending_possession_owner)?
                    .map(|view| view.class);
            if let Some(possessor) = live.arena.step_player_death_marker_possession(
                source_slot,
                &live.terrain,
                possessor_class,
            ) {
                source_target::transfer_possession_player_relations(
                    &mut live.arena,
                    &mut live.ordinary.houses,
                    &mut live.ordinary.villagers,
                    &mut live.shared_spells,
                    source_slot,
                    possessor,
                )?;
            }
            area_damage::publish_player_death_marker(
                &mut live.arena,
                source_slot,
                &self.session.definition.presentation.particles,
            )?;
            Ok(true)
        })();
        match result {
            Ok(live) => live,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                false
            }
        }
    }

    /// Queue the source `sub_11900` contact payload for the local player.
    /// Contact writes overwrite an already-owned player mailbox and otherwise
    /// add to an unowned payload, matching the source primitive.  Shield
    /// status is evaluated later by the player's source callback.
    pub(in crate::native_world) fn queue_player_contact_damage(
        &mut self,
        damage: i32,
        attacker: u16,
    ) {
        // sub_11900 receives an unsigned source word and writes even a zero
        // payload/owner or an already-dead target. The player's own later
        // callback decides whether the resulting mailbox is consumed.
        let live = &self.session.state.live;
        let player_entity_index = live.core.state.entity_index;
        let Some(damage) = area_damage::team_damage(
            live.core.coop_teams(), &live.arena, attacker, player_entity_index, i32::from(damage as u16),
        ) else {
            return;
        };
        #[cfg(test)]
        let actor_contact_source = CURRENT_ACTOR_CONTACT_SOURCE.with(|source| source.get());
        #[cfg(test)]
        let contact_observation = (|| {
            let enabled = FIREFLY_ATTACK_TRACE.with(|trace| {
                trace
                    .borrow()
                    .as_ref()
                    .is_some_and(|trace| trace.contacts.len() < 64)
            }) || CREATURE17_TRACE.with(|trace| {
                trace
                    .borrow()
                    .as_ref()
                    .is_some_and(|trace| trace.contacts.len() < 64)
            });
            if !enabled {
                return None;
            }
            let live = &self.session.state.live;
            Some((
                actor_contact_source,
                actor_contact_source.and_then(|producer| live.arena.handle(producer.source_slot)),
                live.arena.handle(player_entity_index)?,
                live.player_life,
            ))
        })();
        let entity = self
            .session
            .state
            .live
            .arena
            .entities
            .iter_mut()
            .find(|entity| entity.index == player_entity_index)
            .expect("Level 2 local player entity remains present");
        let raw_attacker = u16::from_le_bytes(
            entity.record[102..104]
                .try_into()
                .expect("player attacker mailbox bytes"),
        );
        let raw_damage = i32::from_le_bytes(
            entity.record[98..102]
                .try_into()
                .expect("player damage mailbox bytes"),
        );
        let mut next_damage = raw_damage;
        let mut next_attacker = raw_attacker;
        crate::combat::actors::DamageMailboxMut::new(&mut next_damage, &mut next_attacker).submit(
            damage,
            attacker,
            crate::combat::actors::DamageWriter::Contact,
        );
        entity.record[98..102].copy_from_slice(&next_damage.to_le_bytes());
        entity.record[102..104].copy_from_slice(&next_attacker.to_le_bytes());
        self.session.state.live.player_pending_damage = next_damage;
        self.session.state.live.player_pending_attacker = next_attacker;
        self.session
            .state
            .live
            .shared_spells
            .set_player_entity_damage_mailbox(next_damage, next_attacker);
        #[cfg(test)]
        let writer_sequence = area_damage::trace_player_mailbox_write(
            &self.session.state.live.arena,
            player_entity_index,
            actor_contact_source.map(area_damage::PlayerMailboxSource::Contact),
        );
        #[cfg(test)]
        if let Some((actor_source, actor_current, target, player_life_before)) = contact_observation
            && let Some((producer, current_producer)) = actor_source
                .map(|source| (source, actor_current))
                .or_else(|| {
                    // Web/status effects use the same source contact primitive.
                    // Observe its actual fresh writer without relabeling Effect
                    // as Contact or borrowing an older equal-valued mailbox.
                    let live = &self.session.state.live;
                    let writer = area_damage::current_actor_mailbox_writer(
                        target,
                        (next_damage, next_attacker),
                    )?;
                    if Some(writer.sequence) != writer_sequence {
                        return None;
                    }
                    let area_damage::PlayerMailboxSource::Effect(source) = writer.source else {
                        return None;
                    };
                    Some((source, live.arena.handle(source.source_slot)))
                })
        {
            let live = &self.session.state.live;
            let row = &live.arena.entities[usize::from(player_entity_index)];
            let receipt = ActorContactDamageReceipt {
                producer,
                current_producer,
                target,
                payload: damage,
                attacker,
                mailbox_before: (raw_damage, raw_attacker),
                mailbox_after: (row.source_upkeep_payload(), row.source_upkeep_word_62()),
                player_life_before,
                player_life_after: live.player_life,
                event_cursor: live.arena.events().len(),
                writer_sequence,
            };
            FIREFLY_ATTACK_TRACE.with(|trace| {
                if let Some(trace) = trace.borrow_mut().as_mut()
                    && trace.contacts.len() < 64
                {
                    trace.contacts.push(receipt);
                }
            });
            CREATURE17_TRACE.with(|trace| {
                if let Some(trace) = trace.borrow_mut().as_mut()
                    && trace.contacts.len() < 64
                {
                    trace.contacts.push(receipt);
                }
            });
        }
    }

    /// Consume the local-player mailbox on the player's source-cursor visit.
    /// Return the applied payload for the typed dispatcher proof.
    pub(in crate::native_world) fn consume_player_damage(
        &mut self,
    ) -> Option<(i32, u16, bool)> {
        let player_entity_index = self.session.state.live.core.state.entity_index;
        if self.session.state.live.debug_cheats.god_mode {
            self.session.state.live.restore_debug_vitals(true, None);
            return None;
        }
        let (attacker, damage, previous_killer) = {
            let entity = self
                .session
                .state
                .live
                .arena
                .entities
                .iter()
                .find(|entity| entity.index == player_entity_index)
                .expect("Level 2 local player entity remains present");
            (
                u16::from_le_bytes(
                    entity.record[102..104]
                        .try_into()
                        .expect("player attacker mailbox bytes"),
                ),
                i32::from_le_bytes(
                    entity.record[98..102]
                        .try_into()
                        .expect("player damage mailbox bytes"),
                ),
                entity.word_24(),
            )
        };
        #[cfg(test)]
        let consumed_mailbox = self
            .session
            .state
            .live
            .arena
            .handle(player_entity_index)
            .map(|target| {
                (
                    target,
                    area_damage::take_player_mailbox_writer(target, (damage, attacker)),
                    self.session.state.live.player_life,
                )
            });
        let attacker_is_model67 = self
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .any(|entity| {
                entity.index == attacker
                    && entity.active
                    && entity.class == 10
                    && entity.model == 67
            });
        if attacker == 0 {
            let entity = self
                .session
                .state
                .live
                .arena
                .entities
                .iter_mut()
                .find(|entity| entity.index == player_entity_index)
                .expect("Level 2 local player entity remains present");
            entity.record[42..44].fill(0);
            self.session
                .state
                .live
                .shared_spells
                .set_player_entity_damage_result(previous_killer, 0, false);
            return None;
        }

        // `sub_5EFA0` leaves a lethal player's owner mailbox intact and only
        // clears the per-visit attacker word. It does not apply the payload
        // again on later visits because the life guard has already failed.
        if self.session.state.live.player_life < 0 {
            let entity = self
                .session
                .state
                .live
                .arena
                .entities
                .iter_mut()
                .find(|entity| entity.index == player_entity_index)
                .expect("Level 2 local player entity remains present");
            entity.record[42..44].fill(0);
            self.session
                .state
                .live
                .shared_spells
                .set_player_entity_damage_result(previous_killer, 0, false);
            return None;
        }

        let shield_damage = self
            .session
            .state
            .live
            .shared_spells
            .absorb_player_shield_damage(player_entity_index, damage, attacker);
        let applied_damage = shield_damage.map_or(damage, |damage| damage.applied_damage);
        if shield_damage.is_some() {
            award_source_spell_experience(&mut self.session.state.live, player_entity_index, 6, 1);
        }
        self.session.state.live.player_life = self
            .session
            .state
            .live
            .player_life
            .wrapping_sub(applied_damage);
        self.session
            .state
            .live
            .shared_spells
            .set_player_hit_frame_time(crate::campaign::mc2_rules::player::PLAYER_HIT_FRAME_TICKS);
        // sub_5EFA0 writes this linked-player countdown even when Shield
        // absorbs the payload. The following upkeep owns its first decrement.
        self.session
            .state
            .live
            .shared_spells
            .player_life_regen_cooldown = i32::from(crate::campaign::mc2_rules::player::PLAYER_REGEN_BLOCK_TICKS);
        let lethal = self.session.state.live.player_life < 0;
        let killer = if lethal && attacker_is_model67 {
            0
        } else if lethal {
            attacker
        } else {
            previous_killer
        };
        let player_life = self.session.state.live.player_life;
        let shield_projection = self
            .session
            .state
            .live
            .shared_spells
            .shield_state()
            .filter(|shield| shield.parent_entity_index == player_entity_index)
            .map(|shield| {
                (
                    shield.parent_mana,
                    shield.parent_mana_regen,
                    shield.parent_status_flags,
                )
            });
        {
            let entity = self
                .session
                .state
                .live
                .arena
                .entities
                .iter_mut()
                .find(|entity| entity.index == player_entity_index)
                .expect("Level 2 local player entity remains present");
            entity.set_damage_result_words(killer, attacker);
            if lethal {
                entity.set_player_death_state();
            } else {
                // `sub_5EFA0` clears only the owner word after a nonlethal
                // visit. The payload remains for the next ownerless add.
                entity.record[102..104].copy_from_slice(&0_u16.to_le_bytes());
            }
            entity.life = player_life;
            entity.record[12..16].copy_from_slice(&player_life.to_le_bytes());
            entity.record[98..102].copy_from_slice(&applied_damage.to_le_bytes());
            if let Some((mana, mana_regen, status_flags)) = shield_projection {
                entity.mana = mana;
                entity.mana_regen = mana_regen;
                entity.control_flags = status_flags;
                entity.record[16..20].copy_from_slice(&status_flags.to_le_bytes());
                entity.record[140..144].copy_from_slice(&mana_regen.to_le_bytes());
                entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
            }
        }
        self.session.state.live.player_pending_attacker = if lethal { attacker } else { 0 };
        self.session.state.live.player_pending_damage = applied_damage;
        self.session
            .state
            .live
            .shared_spells
            .set_player_entity_life(self.session.state.live.player_life);
        self.session
            .state
            .live
            .shared_spells
            .set_player_entity_damage_mailbox(applied_damage, if lethal { attacker } else { 0 });
        self.session
            .state
            .live
            .shared_spells
            .set_player_entity_damage_result(killer, attacker, lethal);
        let feedback = {
            let live = &mut self.session.state.live;
            let attacker_position = live.arena.entities[usize::from(attacker)].position;
            let numeric_player = &mut live.arena.entities[usize::from(player_entity_index)];
            let sound = player_damage::receive_hit(
                &mut live.core.state,
                numeric_player,
                attacker_position,
                applied_damage,
                lethal,
            );
            live.shared_spells
                .sync_player_entity_from_authority(numeric_player);
            for player in &mut live.core.players {
                if live.lockstep_tick.is_none() || player.entity_index == player_entity_index {
                    player_damage::publish_flight_feedback(&live.core.state, player);
                }
            }
            for player in &mut live.shared_spells.players {
                if live.lockstep_tick.is_none() || player.entity_index == player_entity_index {
                    player_damage::publish_flight_feedback(&live.core.state, player);
                }
            }
            player_damage::publish_flight_feedback(
                &live.core.state,
                &mut live.shared_spells.local_player,
            );
            live.arena
                .fields
                .palette
                .request(crate::world::fields::PaletteRequest { mode: 2, count: 0 });
            if let Some(effects) = live.core.context.effects.as_mut() {
                effects.palette_submode = 2;
            }
            sound
        };
        self.push_flight_effect(feedback);
        #[cfg(test)]
        if let Some((target, writer, life_before)) = consumed_mailbox {
            // Keep the actor identity at the damage visit. An authored Bee
            // can select a new target before the next contact adds to this
            // retained player mailbox. Each forecast owns its own receipt.
            let economy = &self.session.state.live.arena;
            self.session.state.scratch.last_applied_bee_contact = economy
                .bee_creatures()
                .iter()
                .find(|bee| {
                    bee.active
                        && bee.authored_index().is_some()
                        && bee.source_entity_index == attacker
                        && bee.entity_id == attacker
                        && bee.target_entity_index == Some(player_entity_index)
                        && (bee.source_class, bee.model, bee.subspell_index) == (5, 2, 200)
                })
                .and_then(|bee| economy.handle(bee.source_entity_index))
                .map(|bee| crate::campaign::state::AppliedBeeContact {
                    bee,
                    player: target,
                    damage: applied_damage,
                });
            area_damage::trace_player_damage_consumption(
                area_damage::PlayerDamageConsumptionReceipt {
                    target,
                    writer,
                    mailbox: (damage, attacker),
                    life_before,
                    life_after: self.session.state.live.player_life,
                    event_cursor: self.session.state.live.arena.events().len(),
                },
            );
        }
        shield_damage
            .is_none()
            .then_some((damage, attacker, lethal))
    }

    /// Forward `AddPlayer03_00_5E010`'s current mailbox to the owned Castle.
    /// The immediately following word159 protection branch owns the full
    /// source mailbox clear; this transfer must not leave an ownerless residue.
    pub(super) fn redirect_player_damage_to_castle(&mut self) -> bool {
        let live = &mut self.session.state.live;
        let castle_slot = live.flight_castle_index();
        redirect_player_damage_to_castle(&mut live.arena, &mut live.core, castle_slot)
    }

    /// PlayerEvents action 15 reuses the current human actor. Without a
    /// Castle a solo player retries, while a competitive wizard is banished.
    pub(super) fn revive_player_at_castle(&mut self) -> Result<bool> {
        let class = self.session.definition.wizard_classes().get(crate::level_definition::PlayerKind::Human);
        let live = &self.session.state.live;
        let actor_index = live.core.state.entity_index;
        let actor = &live.arena.entities[usize::from(actor_index)];
        if let Some(config) = live.core.active_coop() {
            if actor.life >= 0 || actor.action != 3 || actor.source_dword_10() > 0 {
                return Ok(false);
            }
            let policy = config.revive_policy;
            let site = live.allied_castles()
                .filter(|castle| policy.allied_castle_revive || castle.owner_entity_index == actor_index)
                .filter_map(|castle| {
                    let cost = (i64::from(castle.mana_capacity.max(0))
                        * i64::from(policy.revive_mana_cost_pct) / 100) as i32;
                    (castle.mana >= cost).then_some((castle, cost))
                })
                .min_by_key(|(castle, _)| (
                    castle.owner_entity_index != actor_index,
                    crate::distance_3d_wrapped(actor.position, castle.position),
                    castle.source_entity_index,
                ))
                .map(|(castle, cost)| (castle.source_entity_index, castle.position, cost));
            let Some((castle_index, position, cost)) = site else { return Ok(false) };
            self.revive_player_at_site(castle_index, Some(position))?;
            let arena = &mut self.session.state.live.arena;
            let castle = arena.castle_at_mut(castle_index)
                .expect("revival retains its selected Castle");
            castle.mana -= cost;
            arena.objects.refresh_owner_mana_rows();
            return Ok(true);
        }
        if class.revival_wait_visits.is_some() && actor.action == 3 && actor.source_dword_10() > 0 {
            return Ok(false);
        }
        let castle_index = match actor.special_relation {
            EntitySpecialRelation::PlayerState(slot) => {
                let player = live
                    .core
                    .players
                    .iter()
                    .find(|player| player.slot == slot)
                    .ok_or_else(|| {
                        NativeWorldError::new(format!(
                            "reviving player has no current A4 slot {slot}"
                        ))
                    })?;
                u16::from_le_bytes([player.record[42], player.record[43]])
            }
            EntitySpecialRelation::GlobalSpecialState => {
                live.shared_spells.global_special_state.castle_entity_index
            }
            EntitySpecialRelation::None => {
                return Err(NativeWorldError::new("reviving player has no current A4"));
            }
        };
        if live.core.free_for_all() {
            if actor.life >= 0 || actor.action != 3
                || live.shared_spells.local_player.objective_player_state() == Some(0)
            {
                return Ok(false);
            }
            if castle_index == 0 {
                // Keep the banished camera. The objective pass reads the
                // roster, including when another participant owns the view.
                let live = &mut self.session.state.live;
                for row in live.core.players.iter_mut()
                    .chain(&mut live.shared_spells.players)
                    .chain(std::iter::once(&mut live.shared_spells.local_player))
                    .filter(|row| row.entity_index == actor_index)
                {
                    row.record_human_banishment();
                }
                return Ok(false);
            }
        }
        self.revive_player_at_site(castle_index, None)?;
        Ok(true)
    }

    fn revive_player_at_site(&mut self, castle_index: u16, position: Option<Position>) -> Result<()> {
        let legacy_music = self.session.replay_policy.legacy_castle_revival_music;
        let class = self.session.definition.wizard_classes().get(crate::level_definition::PlayerKind::Human);
        let live = &mut self.session.state.live;
        let actor_index = live.core.state.entity_index;
        if position.is_none() && castle_index == 0 {
            live.source_player_result.record_single_player_no_castle_recovery();
        }
        live.arena
            .rebuild_source_arena_with_terrain(&mut live.terrain, &[])
            .map_err(NativeWorldError::new)?;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            map_type: Some(live.terrain.map_type()),
            player: Some((actor_index, live.core.state.position, live.player_life)),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let castle_position = if let Some(position) = position {
            position
        } else if castle_index == 0 {
            let player_row = live.source_player_result.source_player_slot();
            let mut position = live.player_spawn_positions.get(player_row).ok_or_else(|| {
                NativeWorldError::new(format!(
                    "revival player row {player_row} is outside the source spawn table"
                ))
            })?;
            position.z = live.terrain.ground_height(position).wrapping_add(256);
            position
        } else {
            source_target::read(&live.arena, context, castle_index)
                .map_err(NativeWorldError::new)?
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "revival Castle address {castle_index} is unavailable"
                    ))
                })?
                .position
        };
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            actor_index,
            castle_position,
            true,
            false,
        )
        .map_err(NativeWorldError::new)?;
        let actor = live.arena.entities[usize::from(actor_index)].clone();
        live.shared_spells.sync_player_entity_from_authority(&actor);
        let holders = live.shared_spells.revive_local_player_at_castle(
            &mut live.arena,
            &mut live.terrain,
            castle_index,
            castle_position,
            true,
            class.lifecycle(),
        )?;
        for holder in holders {
            let slot = holder.index;
            let position = holder.position;
            let active = holder.active;
            live.arena.entities[usize::from(slot)] = holder;
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                position,
                active,
                false,
            )
            .map_err(NativeWorldError::new)?;
        }
        let mut actor = live.shared_spells.player_entity().clone();
        actor.set_map_links(
            live.arena.map_chains.old_map_entity(actor_index),
            live.arena.map_chains.next_entity(actor_index),
        );
        live.arena.entities[usize::from(actor_index)] = actor.clone();
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            actor_index,
            actor.position,
            actor.active,
            false,
        )
        .map_err(NativeWorldError::new)?;
        if position.is_some() {
            area_damage::clear_coop_death_marker(&mut live.arena, actor_index);
            live.player_pending_damage = 0;
            live.player_pending_attacker = 0;
        }
        live.player_life = actor.life;
        live.player_protection_ticks = 100;
        live.player_visibility
            .bind_beyond_sight(&live.arena, &live.shared_spells.local_player);
        for player in &mut live.core.players {
            if let Some(authority) = live
                .shared_spells
                .players
                .iter()
                .find(|candidate| candidate.entity_index == player.entity_index)
            {
                *player = authority.clone();
            }
        }
        live.core.state.position = castle_position;
        live.core.state.target_speed = 0;
        live.core.state.strafe_speed = 0;
        live.core.state.recoil_speed = 0;
        live.core.state.recoil_yaw = 0;
        if !legacy_music {
            // sub_5C950 clears the local A4 music countdown before the next
            // ordinary player callback publishes its UpdateMusic request.
            live.core.state.music_countdown = 0;
            if live
                .shared_spells
                .local_player
                .source_music_countdown
                .is_some()
            {
                live.shared_spells.local_player.source_music_countdown = Some(0);
            }
            for player in live
                .shared_spells
                .players
                .iter_mut()
                .chain(live.core.players.iter_mut())
            {
                if player.entity_index == actor_index && player.source_music_countdown.is_some() {
                    player.source_music_countdown = Some(0);
                }
            }
        }
        live.core.state.ambient_loop_5_distance = 2048;
        live.core.state.ambient_loop_31_distance = 2048;
        live.arena.finish_source_group();
        self.refresh_source_spell_census();
        self.sync_spell_fire_context();
        self.refresh_spell_fire_holder_projection();
        Ok(())
    }

    pub(super) fn coop_heal_caster(&self, holder_slot: u16) -> Option<u16> {
        self.core.active_coop()?;
        self.human_spell_owner(holder_slot)?;
        let live = &self.session.state.live;
        let holder = live.shared_spells.pickup(holder_slot)?;
        if holder.model != 5 || holder.active_value <= 0
            || holder.active_value != holder.activation_value.cast_signed()
        {
            return None;
        }
        let caster_slot = holder.source_spell_parent_entity_index();
        let caster = &live.arena.entities[usize::from(caster_slot)];
        if caster.life < 0 || caster.mana < 0 || caster.mana < holder.max_mana {
            return None;
        }
        (holder.mana_regen == 0 || source_target::status_castle_mana(
            &live.arena, &live.shared_spells, caster,
        ).ok().flatten().is_some_and(|mana| mana >= holder.mana_regen))
            .then_some(caster_slot)
    }

    /// A successful Heal cast raises the closest downed ally in range.
    pub(super) fn coop_heal_downed_ally(&mut self, caster: u16) -> Result<()> {
        let live = &self.session.state.live;
        let Some(config) = live.core.active_coop() else { return Ok(()) };
        let caster_position = live.arena.entities[usize::from(caster)].position;
        let target = live.arena.player_death_markers.iter()
            .filter(|marker| marker.active && marker.control_flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT == 0)
            .filter_map(|marker| {
                let entity = marker.trigger_player_entity_index;
                let slot = self.human_slot_for_entity(entity)?;
                let body = &live.arena.entities[usize::from(entity)];
                (entity != caster && body.active && body.life < 0 && body.action == 3)
                    .then_some((slot, marker.position))
            })
            .map(|(slot, position)| (crate::distance_3d_wrapped(caster_position, position), slot, position))
            .filter(|(distance, _, _)| *distance <= config.revive_policy.downed_heal_radius as u32)
            .min_by_key(|&(distance, slot, _)| (distance, slot));
        if let Some((_, slot, mut position)) = target {
            position.z = position.z.wrapping_add(256);
            self.with_human(slot, |simulation| simulation.revive_player_at_site(0, Some(position)))?;
        }
        Ok(())
    }

    /// Execute the source Castle protection prefix before the player body.
    /// Overlap refreshes word159 even without incoming damage. Its nonzero
    /// branch clears all 36 mailbox bytes, decrements once and skips sub5EFA0;
    /// the retained one visit also protects the first callback after departure.
    pub(super) fn step_player_castle_protection(&mut self, castle_overlap: bool) -> bool {
        let mut counter = self.session.state.live.player_protection_ticks;
        if castle_overlap {
            self.redirect_player_damage_to_castle();
            counter = 2;
        }
        let protected = counter != 0;
        if protected {
            let live = &mut self.session.state.live;
            let player_entity_index = live.core.state.entity_index;
            live.arena.entities[usize::from(player_entity_index)].clear_source_upkeep_mailbox();
            live.shared_spells
                .player_entity
                .clear_source_upkeep_mailbox();
            for entity in &mut live.shared_spells.player_entities {
                if entity.index == player_entity_index {
                    entity.clear_source_upkeep_mailbox();
                }
            }
            live.player_pending_damage = 0;
            live.player_pending_attacker = 0;
            counter = counter.wrapping_sub(1);
        }
        self.session.state.live.player_protection_ticks = counter;
        protected
    }

    pub(super) fn release_player_spell_holders(
        &mut self,
        player_position: Position,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        release_player_spell_holders(
            &mut live.arena,
            &mut live.terrain,
            &mut live.ordinary,
            &mut live.shared_spells,
            &mut live.core,
            player_position,
        )
    }

    pub(super) fn step_player_dying_action(
        &mut self,
        pass: u8,
        source_slot: u16,
        burst_position: Position,
        mana_chain: &crate::campaign::source_arena::SourceManaChain,
    ) -> std::result::Result<(), String> {
        let player_entity_index = self.session.state.live.core.state.entity_index;
        let (old_fall_velocity, collision_vertical_offset) = {
            let player =
                &self.session.state.live.arena.entities[usize::from(player_entity_index)];
            let collision_vertical_offset = player
                .parameter_relation
                .and_then(|index| {
                    self.session
                        .definition
                        .presentation
                        .entity_parameters
                        .get(usize::from(index))
                })
                .map(|row| i16::from_le_bytes([row[12], row[13]]))
                .expect("qualified Level 2 player parameter row remains present");
            (player.source_word_2c(), collision_vertical_offset)
        };
        let color_phase_6 =
            ((self.session.state.live.shared_spells.local_player.turn / 6) & 1) != 0;
        if color_phase_6
            && let Some(effects) = self.session.state.live.core.context.effects.as_mut()
        {
            effects.palette_submode = 7;
        }
        if self.session.state.live.player_menu_state != 0 {
            self.session.state.live.player_menu_state = 0;
        }
        let position = self.session.state.live.core.state.position;
        let altitude = self.session.state.live.terrain.ground_height(position);
        let rules = self.wizard_lifecycle(crate::level_definition::PlayerKind::Human);
        let fall = crate::native_world::creatures::player_lifecycle::fall(
            rules,
            position,
            old_fall_velocity,
            altitude,
            collision_vertical_offset,
        );
        let position = fall.position;
        {
            let player =
                &mut self.session.state.live.arena.entities[usize::from(player_entity_index)];
            player.set_source_word_2c(fall.next_velocity);
        }
        self.set_entity_position(player_entity_index, position)
            .expect("qualified Level 2 player map carrier remains valid");

        let burst = {
            let live = &mut self.session.state.live;
            crate::native_world::creatures::player_lifecycle::spawn_dying_burst(
                &mut live.arena,
                &mut live.terrain,
                &self.session.definition.presentation.particles,
                player_entity_index,
                burst_position,
            )?
        };

        let grounded = if burst == Some(player_entity_index) {
            i32::from(
                self.session.state.live.arena.entities[usize::from(player_entity_index)]
                    .position
                    .z,
            ) == i32::from(altitude) + i32::from(collision_vertical_offset)
        } else {
            fall.grounded
        };
        if grounded {
            let reset_free_slots = self
                .session
                .baseline
                .arena
                .objects
                .slots
                .free_slots
                .clone();
            {
                let live = &mut self.session.state.live;
                live.ordinary
                    .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)?;
                live.arena
                    .rebuild_source_arena_with_terrain(&mut live.terrain, &reset_free_slots)?;
            }

            let killer = self.session.state.live.arena.entities[usize::from(player_entity_index)]
                .word_24();
            let victim_color = usize::from(
                self.session
                    .state
                    .live
                    .shared_spells
                    .local_player
                    .player_color_index(),
            );
            let qualifying_killer = self
                .session
                .state
                .live
                .arena
                .entities
                .get(usize::from(killer))
                .is_some_and(|entity| {
                    killer != 0 && entity.class == 3 && matches!(entity.model, 0 | 1)
                });
            if victim_color < 8
                && qualifying_killer
                && let Some(player) = self
                    .session
                    .state
                    .live
                    .core
                    .players
                    .iter_mut()
                    .find(|player| player.entity_index == killer)
            {
                let _ = player.increment_kill_score_for_color(victim_color);
                let _ = self
                    .session
                    .state
                    .live
                    .shared_spells
                    .increment_player_kill_score(killer, victim_color);
            }

            self.session.state.live.player_pending_damage = 0;
            self.session.state.live.player_pending_attacker = 0;
            self.session.state.live.arena.entities[usize::from(player_entity_index)]
                .clear_source_upkeep_mailbox();
            self.session
                .state
                .live
                .shared_spells
                .set_player_entity_damage_mailbox(0, 0);
            self.session.state.live.player_lifecycle_notifications.publish(
                victim_color as u8, player_entity_index,
                crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind::Died,
                rules.death_notice_frames,
            ).map_err(|error| error.to_string())?;
            self.release_player_spell_holders(position)?;

            let marker = {
                let live = &mut self.session.state.live;
                let current_position =
                    live.arena.entities[usize::from(player_entity_index)].position;
                crate::native_world::creatures::player_lifecycle::construct_death_marker(
                    &mut live.arena,
                    &mut live.terrain,
                    player_entity_index,
                    current_position,
                )?
            };
            if marker.is_some() || self.core.active_coop().is_some() {
                let player =
                    &mut self.session.state.live.arena.entities[usize::from(player_entity_index)];
                player.set_source_action(3);
                player.set_source_dword_10(rules.revival_wait_visits);
            }
            if let Some(marker) = marker {
                self.session
                    .state
                    .live
                    .arena
                    .redirect_mana_chain_to_marker(
                        mana_chain,
                        player_entity_index,
                        marker.source_entity_index,
                    );
            }
            self.session.state.live.arena.entities[usize::from(player_entity_index)]
                .set_player_death_hidden_bit();
            self.session
                .state
                .live
                .arena
                .decrement_replacement_cursor_after_player_contact();
        }

        let phase = self.session.state.live.core.state.entity_phase;
        self.session.state.live.arena.entities[usize::from(player_entity_index)].set_phase(phase);
        let player =
            self.session.state.live.arena.entities[usize::from(player_entity_index)].clone();
        self.session
            .state
            .live
            .shared_spells
            .sync_player_entity_from_authority(&player);
        self.append_new_economy_events(pass, source_slot);
        Ok(())
    }

    pub(super) fn step_player_banished_action(&mut self) -> std::result::Result<(), String> {
        let player_entity_index = self.session.state.live.core.state.entity_index;
        let class = self.session.definition.wizard_classes().get(crate::level_definition::PlayerKind::Human);
        let role = crate::native_world::creatures::player_lifecycle::kind(
            &self.session.state.live.shared_spells.local_player,
        );
        if role == crate::level_definition::PlayerKind::Rival {
            // The qualified owner route is human. Refuse to run the active
            // flight body for an unclosed AI action-3 branch.
            return Ok(());
        }
        if let Some(effects) = self.session.state.live.core.context.effects.as_mut() {
            effects.palette_submode = 7;
        }
        self.session.state.live.core.state.recoil_speed = 0;
        for player in &mut self.session.state.live.core.players {
            if player.entity_index == player_entity_index {
                player.clear_banished_camera_feedback();
            }
        }
        self.session
            .state
            .live
            .shared_spells
            .clear_local_player_banished_camera_feedback();
        let (actor_position, actor_yaw, _killer, target, altitude) = {
            let live = &self.session.state.live;
            let actor = &live.arena.entities[usize::from(player_entity_index)];
            let killer = actor.word_24();
            let target = if killer == 0 {
                None
            } else if killer == player_entity_index {
                Some(actor.position)
            } else {
                let context = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                Some(
                    source_target::read(&live.arena, context, killer)?
                        .ok_or_else(|| {
                            format!("banished player killer address {killer} is unavailable")
                        })?
                        .position,
                )
            };
            (
                actor.position,
                actor.yaw,
                killer,
                target,
                live.terrain.ground_height(actor.position),
            )
        };
        let camera = crate::native_world::creatures::player_lifecycle::camera(
            actor_position,
            actor_yaw,
            target,
            altitude,
        );
        #[cfg(test)]
        if let Some(player) = self.session.state.live.arena.handle(player_entity_index) {
            crate::native_world::creatures::player_lifecycle::record_camera_visit(
                crate::native_world::creatures::player_lifecycle::CameraReceipt {
                    player,
                    killer_slot: _killer,
                    player_position: actor_position,
                    player_yaw: actor_yaw,
                    target_position: target,
                    altitude,
                    result: camera,
                },
            );
        }
        let state = &mut self.session.state.live.core.state;
        state.position = camera.position;
        state.yaw = camera.yaw;
        if let Some(fov) = camera.entity_fov {
            state.entity_fov = fov;
        }
        state.display_pitch = 0;
        state.pitch_accumulator = 0;
        state.roll_accumulator = 0;
        state.entity_phase = state.entity_phase.wrapping_add(1);
        state.tick = state.tick.wrapping_add(1);
        let position = state.position;
        let yaw = state.yaw;
        let phase = state.entity_phase;
        self.set_entity_position(player_entity_index, position)
            .expect("qualified Level 2 player map carrier remains valid");
        let waits_for_revival = class.revival_wait_visits.is_some() || self.core.active_coop().is_some();
        let player =
            &mut self.session.state.live.arena.entities[usize::from(player_entity_index)];
        if waits_for_revival && player.source_dword_10() > 0 {
            player.set_source_dword_10(player.source_dword_10() - 1);
        }
        player.set_yaw(yaw);
        player.set_pitch(0);
        if let Some(roll) = camera.entity_roll {
            player.set_source_roll(roll);
        }
        if let Some(fov) = camera.entity_fov {
            player.set_fov(fov);
        }
        player.set_phase(phase);
        let snapshot = player.clone();
        self.session
            .state
            .live
            .shared_spells
            .sync_player_entity_from_authority(&snapshot);
        Ok(())
    }
}

fn redirect_player_damage_to_castle(
    arena: &mut SourceArena,
    core: &mut CanonicalRuntimeState,
    castle_slot: u16,
) -> bool {
    let player_entity_index = core.state.entity_index;
    if castle_slot == 0 {
        return false;
    }
    let (damage, attacker) = {
        let player = &arena.entities[usize::from(player_entity_index)];
        (
            i32::from_le_bytes(
                player.record[98..102]
                    .try_into()
                    .expect("player damage mailbox bytes"),
            ),
            u16::from_le_bytes(
                player.record[102..104]
                    .try_into()
                    .expect("player attacker mailbox bytes"),
            ),
        )
    };
    if damage <= 0 || attacker == 0 {
        return false;
    }
    if !arena.submit_damage(castle_slot, damage, attacker) {
        return false;
    }

    true
}

fn release_player_spell_holders(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    ordinary: &mut SettlementState,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    player_position: Position,
) -> std::result::Result<(), String> {
    let player_entity_index = core.state.entity_index;
    let enabled = spells.enabled_spell_holder_indices();
    let mut rng = arena.entities[usize::from(player_entity_index)].entity_rng;

    for (family, holder_index) in enabled.into_iter().enumerate() {
        if holder_index == 0 || usize::from(holder_index) >= arena.entities.len() {
            spells.set_enabled_spell_holder_index(family, 0);
            continue;
        }

        spells.set_enabled_spell_holder_index(family, 1);
        if holder_index == 1 {
            if crate::native_world::creatures::player_lifecycle::scatter_current_sentinel_house(
                &mut *arena,
                &mut ordinary.houses,
                &mut *terrain,
                player_entity_index,
                player_position,
                &mut rng,
            )? {
                continue;
            }
            if arena.objects.live_arena_kind(1).is_some() {
                return Err(
                    "released-holder sentinel1 has no current typed scatter owner".to_owned(),
                );
            }
        }
        {
            let holder = &mut arena.entities[usize::from(holder_index)];
            holder.set_control_flags(holder.control_flags & !1);
            holder.set_source_action(holder.action.wrapping_add(1));
        }

        rng = next_rng16(rng);
        arena.entities[usize::from(player_entity_index)].set_entity_rng(rng);
        let x_offset = i16::try_from(i32::from(rng & 0x01ff) - 256)
            .expect("nine-bit holder x offset fits i16");
        rng = next_rng16(rng);
        arena.entities[usize::from(player_entity_index)].set_entity_rng(rng);
        let y_offset = i16::try_from(i32::from(rng & 0x01ff) - 256)
            .expect("nine-bit holder y offset fits i16");
        let position = Position {
            x: player_position.x.wrapping_add_signed(x_offset),
            y: player_position.y.wrapping_add_signed(y_offset),
            z: player_position.z,
        };

        let mut snapshot = {
            let holder = &mut arena.entities[usize::from(holder_index)];
            holder.set_position(position);
            holder.clone()
        };
        arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: holder_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("released Level 2 holder source slot fits map chain");
        spells.sync_released_holder(&snapshot);

        // Pinned sub_5E310 copies the released holder position before
        // drawing the third random value and assigning its life.
        rng = next_rng16(rng);
        arena.entities[usize::from(player_entity_index)].set_entity_rng(rng);
        let life = i32::from(rng % 90) + 200;
        snapshot.set_life(life);
        arena.entities[usize::from(holder_index)] = snapshot.clone();
        spells.sync_released_holder(&snapshot);
    }

    arena.entities[usize::from(player_entity_index)].set_entity_rng(rng);
    if let Some(fire) = core.context.spell_fire.as_mut() {
        fire.enabled_holder_indices = spells.enabled_spell_holder_indices();
    }
    Ok(())
}
