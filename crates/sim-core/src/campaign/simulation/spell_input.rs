use super::spell_dispatch;
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    CASTLE_SPELL_FAMILY, ArenaObjectKind, CampaignSpellState, Mc2Simulation,
    SOURCE_SPELL_INDEX_MAP, SpellActivationHolder, support_spells,
    sync_spell_candidate_projection,
};
use crate::{PlayerCommand, SpellHolder};
use std::collections::BTreeSet;

impl Mc2Simulation {
    /// Refresh the shared spell scan from the live source entity arena at the
    /// source-cursor boundary. Movement has already committed to `state`, so
    /// the local source row is synchronized before the linked-list walk; the
    /// remaining candidate projections receive only the source-owned fields
    /// used by `sub_68FF0`, leaving holder/mana state in its existing owner.
    pub(in crate::native_world) fn refresh_spell_owner_candidates(&mut self) -> Vec<usize> {
        let live = &mut self.session.state.live;
        let mut order = refresh_spell_owner_candidates(
            &mut live.arena, &mut live.shared_spells, &mut live.core,
        );
        if self.lockstep_tick.is_some() {
            for (slot, entity, _) in self.human_targets() {
                let players = self.shared_spells().players();
                if players.get(slot).is_some_and(|player| player.entity_index == entity)
                    && !order.contains(&slot)
                {
                    order.push(slot);
                }
            }
        }
        order
    }

    /// Commit only the spell holder(s) the latched input could have mutated.
    ///
    /// Source handlers run before the generic entity pass.  Writing every
    /// pre-source `SpellFireContext` holder back afterwards would replay stale
    /// timer state over a source-owned pulse (notably family 11's 181 -> 180
    /// transition).  The command flags identify the only holder mirrors the
    /// generic pass is permitted to hand back to the source authority.
    pub(in crate::native_world) fn sync_spell_fire_authority(&mut self, command_flags: u8) {
        let live = &mut self.session.state.live;
        sync_spell_fire_authority(
            &mut live.arena,
            &mut live.shared_spells,
            &mut live.core,
            command_flags,
        )
    }

    /// Persist the source ordinary menu commands after `latch_command` has
    /// applied them to the transient Fire context. The generic latch owns the
    /// command ABI projection; this Level 2 seam owns only the local acquired
    /// holder, its raw player record, and the cold/active SetSpell distinction.
    /// Remote or unowned relations fail closed and cannot borrow a local row.
    pub(in crate::native_world) fn reconcile_spell_menu_command(
        &mut self,
        command: PlayerCommand,
    ) -> std::result::Result<(), (u16, String)> {
        let is_menu_command = matches!(command.opcode, 31 | 32 | 38 | 40 | 41);
        if !is_menu_command {
            return Ok(());
        }
        let Some(fire_snapshot) = self
            .session
            .state
            .live
            .core
            .context
            .spell_fire
            .as_ref()
            .cloned()
        else {
            return Ok(());
        };

        if command.opcode == 38 {
            let Ok(family_index) = usize::try_from(command.argument_1) else {
                return Ok(());
            };
            let Some(&mark) = fire_snapshot.spell_hand_eligibility.get(family_index) else {
                return Ok(());
            };
            if !(0..=2).contains(&command.argument_2) || mark != command.argument_2.cast_unsigned()
            {
                return Ok(());
            }
            let shared = &mut self.session.state.live.shared_spells;
            let owner_entity = shared.local_player.entity_index;
            let holder_index = shared.local_player.enabled_spell_holders[family_index];
            if holder_index == 0
                || !shared.pickup(holder_index).is_some_and(|holder| {
                    holder.active
                        && holder.class == 15
                        && usize::from(holder.model) == family_index
                        && holder.source_spell_parent_entity_index() == owner_entity
                })
            {
                return Ok(());
            }
            let Some(local_index) = shared
                .players
                .iter()
                .position(|player| player.entity_index == owner_entity)
            else {
                return Ok(());
            };
            // The latch already owns source action38 and its cue14. Persist
            // that accepted write in the existing saved mark carrier before
            // same-pass observations and the next input's cycle scan.
            let mut owner = shared.players[local_index].clone();
            owner.spell_hand_eligibility[family_index] = mark;
            owner.record[398 + family_index] = mark;
            shared.players[local_index] = owner.clone();
            shared.local_player = owner;
            shared.sync_typed_spell_parent_caches_from_player_entity();
            return Ok(());
        }

        let (ui_index, requested_tier, hand_side) = match command.opcode {
            31 | 32 => {
                let Ok(ui_index) = usize::try_from(command.argument_1) else {
                    return Ok(());
                };
                if SOURCE_SPELL_INDEX_MAP.get(ui_index).is_none() {
                    return Ok(());
                }
                (ui_index, command.argument_2, Some(command.opcode == 31))
            }
            40 => {
                let Ok(ui_index) = usize::try_from(command.argument_1) else {
                    return Ok(());
                };
                let Some(&family) = SOURCE_SPELL_INDEX_MAP.get(ui_index) else {
                    return Ok(());
                };
                (
                    ui_index,
                    fire_snapshot.family_selected_tiers[usize::from(family)],
                    None,
                )
            }
            41 => {
                let ui_index = usize::from(fire_snapshot.selected_spell_ui_index);
                if SOURCE_SPELL_INDEX_MAP.get(ui_index).is_none() {
                    return Ok(());
                }
                (ui_index, command.argument_1, None)
            }
            _ => return Ok(()),
        };
        let Some(&family) = SOURCE_SPELL_INDEX_MAP.get(ui_index) else {
            return Ok(());
        };
        let family_index = usize::from(family);
        let holder_index = fire_snapshot.enabled_holder_indices[family_index];
        if holder_index == 0
            || !self
                .session
                .state
                .live
                .shared_spells
                .local_player
                .enabled_spell_holders
                .contains(&holder_index)
            || !self
                .session
                .state
                .live
                .shared_spells
                .pickup(holder_index)
                .is_some_and(|holder| {
                    holder.active
                        && holder.class == 15
                        && holder.model == family
                        && holder.source_spell_parent_entity_index()
                            == self
                                .session
                                .state
                                .live
                                .shared_spells
                                .local_player
                                .entity_index
                })
        {
            return Ok(());
        }

        // PlayerEvents_51BB0 preserves opcode-41's raw requested tier.  The
        // source's downward unlocked-tier projection belongs to the later
        // sub_6D9C0 XP recomputation, not this input boundary.
        let selected_tier = requested_tier;
        // `SetSpell_6D5E0` only applies the modeled family profile range for
        // hand assignment (31/32). Opcode 41 is a raw PlayerEvents write;
        // its selected tier remains raw until sub_6D9C0 recomputes the XP
        // projection and applies any downward clamp.
        let physical_tier = if hand_side.is_some() {
            requested_tier.clamp(0, 2)
        } else {
            requested_tier
        };
        let local_player_index = self
            .session
            .state
            .live
            .shared_spells
            .players
            .iter()
            .position(|player| {
                player.entity_index
                    == self
                        .session
                        .state
                        .live
                        .shared_spells
                        .local_player
                        .entity_index
            });
        let Some(local_player_index) = local_player_index else {
            return Ok(());
        };

        if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut() {
            match command.opcode {
                31 | 32 => {
                    fire.family_selected_tiers[family_index] = selected_tier;
                    if let Some(left) = hand_side {
                        if left {
                            fire.left_holder_index = holder_index;
                            fire.left_subspell_index = selected_tier;
                        } else {
                            fire.right_holder_index = holder_index;
                            fire.right_subspell_index = selected_tier;
                        }
                    }
                    if let Some(holder) = fire
                        .holders
                        .iter_mut()
                        .find(|holder| holder.entity_index == holder_index)
                        .filter(|holder| holder.active_value == 0)
                    {
                        holder.level_gate = physical_tier;
                    }
                }
                40 | 41 => {
                    fire.selected_spell_ui_index = u8::try_from(ui_index)
                        .expect("source spell UI index fits the exported selector");
                    fire.selected_subspell_index = selected_tier;
                    if command.opcode == 41 {
                        fire.family_selected_tiers[family_index] = selected_tier;
                    }
                }
                _ => unreachable!("menu command was checked above"),
            }
        }

        let mut owner = self.session.state.live.shared_spells.players[local_player_index].clone();
        match command.opcode {
            31 | 32 => {
                // The player/hand fields retain the raw selector. SetSpell's
                // physical holder projection is clamped separately below.
                owner.family_selected_tiers[family_index] = selected_tier;
                owner.record[528 + family_index] = selected_tier.cast_unsigned();
                let family_i16 = i16::from(family);
                if hand_side == Some(true) {
                    owner.left_spell_slot_raw = family_i16;
                    owner.left_spell_slot = family;
                    owner.left_subspell_index = selected_tier;
                    owner.record[554..556].copy_from_slice(&family_i16.to_le_bytes());
                    owner.record[558] = selected_tier.cast_unsigned();
                } else {
                    owner.right_spell_slot_raw = family_i16;
                    owner.right_spell_slot = family;
                    owner.right_subspell_index = selected_tier;
                    owner.record[556..558].copy_from_slice(&family_i16.to_le_bytes());
                    owner.record[559] = selected_tier.cast_unsigned();
                }
            }
            40 => {
                owner.selected_spell_ui_index = u8::try_from(ui_index)
                    .expect("source spell UI index fits the exported selector");
                owner.record[560] = command.argument_2.cast_unsigned();
                owner.record[561] = owner.selected_spell_ui_index;
                // Source opcode 0x28 writes only menu stage and UI index. It
                // deliberately leaves subSpellIndex459/record[562] alone.
            }
            41 => {
                owner.selected_spell_ui_index = u8::try_from(ui_index)
                    .expect("source spell UI index fits the exported selector");
                owner.selected_subspell_index = selected_tier;
                owner.record[561] = owner.selected_spell_ui_index;
                // Opcode 0x29 stores the requested argument byte in the raw
                // subspell field and selected-family byte. No physical
                // holder projection occurs here; sub_6D9C0 performs any
                // downward clamp when XP recomputation later runs.
                owner.record[562] = command.argument_1.cast_unsigned();
                owner.family_selected_tiers[family_index] = selected_tier;
                owner.record[528 + family_index] = selected_tier.cast_unsigned();
            }
            _ => unreachable!("menu command was checked above"),
        }
        self.session.state.live.shared_spells.players[local_player_index] = owner.clone();
        self.session.state.live.shared_spells.local_player = owner;

        // Only op31/32 call SetSpell. op40/41 change the menu selection but
        // leave the holder's physical profile and queued word untouched.
        if hand_side.is_none() {
            return Ok(());
        }

        let active_word = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .map(|holder| {
                u16::from_le_bytes(
                    holder.record[50..52]
                        .try_into()
                        .expect("menu holder active word extent"),
                )
            })
            .unwrap_or_default();
        let parent_position = self.session.state.live.core.state.position;
        let profile = self.session.state.live.source_spell_profile(
            family,
            physical_tier.cast_unsigned(),
            self.session.state.live.core.state.entity_index,
        );
        if let Some(holder) = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
        {
            if active_word != 0 {
                let queued_spell = u16::from(physical_tier.cast_unsigned()) + 1;
                holder.record[48..50].copy_from_slice(&queued_spell.to_le_bytes());
            } else if let Some(profile) = profile {
                holder.level_gate = physical_tier;
                holder.record[74] = physical_tier.cast_unsigned();
                holder.subspell_index = profile.subspell_index;
                holder.activation_value = profile.word_0x30;
                holder.byte_3b = profile.byte_0x3b;
                holder.mana_regen = profile.mana_regen;
                holder.max_mana = profile.max_mana;
                holder.mana_cost = profile.max_mana;
                holder.mana = profile.mana;
                holder.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
                holder.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
                holder.record[63] = profile.byte_0x3b;
                holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
                holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
                holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
            }
            support_spells::capture_return_position(holder, requested_tier, parent_position);
        }
        self.session
            .state
            .live
            .shared_spells
            .sync_typed_spell_profile_from_holder(holder_index);

        let imported_source = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(holder_index))
            .is_some_and(|entity| {
                entity.active && entity.index == holder_index && entity.class == 15
            })
            && !self
                .session
                .state
                .live
                .arena
                .live_arena_cursor_rows()
                .iter()
                .any(|row| {
                    row.source_slot == holder_index
                        && matches!(
                            row.kind,
                            ArenaObjectKind::SpellPickup
                                | ArenaObjectKind::SpellReplacement
                        )
                });
        if imported_source {
            self.commit_imported_spell_source_projection(holder_index)
                .map_err(|error| (holder_index, error.to_string()))?;
        }
        Ok(())
    }

    pub(super) fn step_projectile_spell_holder_source_slot(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        spell_dispatch::ProjectileHolders {
            spells: &mut live.shared_spells,
            arena: &mut live.arena,
            terrain: &mut live.terrain,
            particles: &self.session.definition.presentation.particles,
            rivals: &live.rival_wizards,
            player: &live.core.state,
            players: &mut live.core.players,
            fire: &mut live.core.context.spell_fire,
        }
        .step(source_slot)
    }

    pub(crate) fn sync_spell_fire_context(&mut self) {
        let live = &mut self.session.state.live;
        sync_spell_fire_context(&mut live.shared_spells, &mut live.core)
    }

    /// Refresh source-owned holder fields after the source pass without
    /// rebuilding hand or selected-command relations.  The latter were latched
    /// before the pass and must remain intact until the generic command pass
    /// consumes them.
    pub(in crate::native_world) fn refresh_spell_fire_holder_projection(&mut self) {
        let live = &mut self.session.state.live;
        refresh_spell_fire_holder_projection(&mut live.shared_spells, &mut live.core)
    }
}

fn refresh_spell_owner_candidates(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
) -> Vec<usize> {
    let local_entity_index = core.state.entity_index;
    let local_position = core.state.position;
    if let Some(local_entity) = arena
        .entities
        .iter_mut()
        .find(|entity| entity.index == local_entity_index)
    {
        local_entity.set_position(local_position);
    }
    for player_index in 0..spells.players.len() {
        let entity_index = spells.players[player_index].entity_index;
        let Some(live_entity) = arena
            .entities
            .iter()
            .find(|entity| entity.index == entity_index)
            .cloned()
        else {
            continue;
        };
        if let Some(projected) = spells.player_entities.get_mut(player_index) {
            sync_spell_candidate_projection(projected, &live_entity);
        }
        if entity_index == local_entity_index {
            sync_spell_candidate_projection(&mut spells.player_entity, &live_entity);
        }
    }

    // `next_relation` is the source list's order carrier. Keep every
    // active class-3 row in the traversal, then admit only live model-0
    // rows that map to a shared player snapshot. There is deliberately no
    // pool-order fallback when the source chain is absent or malformed.
    let chain_entities = arena
        .entities
        .iter()
        .filter(|entity| entity.index != 0 && entity.active && entity.class == 3)
        .map(|entity| entity.index)
        .collect::<BTreeSet<_>>();
    let linked = chain_entities
        .iter()
        .filter_map(|index| arena.entities.get(usize::from(*index)))
        .filter_map(|entity| entity.next_relation)
        .collect::<BTreeSet<_>>();
    let Some(mut current) = chain_entities
        .iter()
        .copied()
        .find(|index| !linked.contains(index))
    else {
        return Vec::new();
    };
    let mut visited = BTreeSet::new();
    let mut player_order = Vec::new();
    while current != 0 && visited.insert(current) {
        let Some(entity) = arena.entities.get(usize::from(current)) else {
            break;
        };
        if chain_entities.contains(&current)
            && entity.model == 0
            && entity.life >= 0
            && let Some(player_index) = spells
                .players
                .iter()
                .position(|player| player.entity_index == current)
        {
            player_order.push(player_index);
        }
        current = entity.next_relation.unwrap_or(0);
    }
    player_order
}

fn sync_spell_fire_authority(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    command_flags: u8,
) {
    let Some(fire) = core.context.spell_fire.as_ref() else {
        return;
    };
    let mut holder_indices = Vec::with_capacity(3);
    for (flag, holder_index) in [
        (0x10, fire.left_holder_index),
        (0x20, fire.right_holder_index),
        (0x40, fire.selected_holder_index),
    ] {
        if command_flags & flag != 0 && !holder_indices.contains(&holder_index) {
            holder_indices.push(holder_index);
        }
    }
    let holders = fire
        .holders
        .iter()
        .copied()
        .filter(|holder| holder_indices.contains(&holder.entity_index))
        .collect::<Vec<_>>();
    if holders.is_empty() {
        return;
    }
    let caster = fire.caster;
    // Activation and movement mutate the same source player. Publish
    // activation into the numeric authority before position synchronization
    // reads that record back into the spell adapter; otherwise it restores
    // pre-cast mana and clears the hand bits before later holder visits.
    let player = &mut arena.entities[usize::from(caster.entity_index)];
    player.set_mana(caster.mana);
    player.set_control_flags(caster.control_flags);
    spells.caster = caster;
    spells.player_mana = caster.mana;
    spells.player_entity.set_mana(caster.mana);
    spells.player_entity.control_flags = caster.control_flags;
    spells.player_entity.record[16..20].copy_from_slice(&caster.control_flags.to_le_bytes());
    for entity in &mut spells.player_entities {
        if entity.index == caster.entity_index {
            entity.set_mana(caster.mana);
            entity.control_flags = caster.control_flags;
            entity.record[16..20].copy_from_slice(&caster.control_flags.to_le_bytes());
        }
    }
    for holder in &holders {
        // Imported callbacks refresh from the numeric arena. Publish the
        // activation there before that refresh can restore the old timer.
        if let Some(authoritative) = arena
            .entities
            .get_mut(usize::from(holder.entity_index))
            .filter(|row| row.active && row.class == 15 && row.model == holder.model)
        {
            authoritative.active_value = holder.active_value;
            authoritative.activation_value = holder.activation_value;
            authoritative.action_marker = holder.action_marker;
            authoritative.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
            authoritative.record[52..54].copy_from_slice(&holder.activation_value.to_le_bytes());
            authoritative.record[64] = holder.action_marker.cast_unsigned();
        }
        for authoritative in spells
            .pickups
            .iter_mut()
            .chain(spells.holders.iter_mut())
            .chain(spells.dynamic_pickups.iter_mut())
        {
            if authoritative.index != holder.entity_index {
                continue;
            }
            authoritative.active_value = holder.active_value;
            authoritative.activation_value = holder.activation_value;
            authoritative.action_marker = holder.action_marker;
            authoritative.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
            authoritative.record[52..54].copy_from_slice(&holder.activation_value.to_le_bytes());
            authoritative.record[64] = holder.action_marker.cast_unsigned();
        }
    }
    spells.sync_shield_from_spell_fire(caster, &holders);
    spells.sync_invisible_from_spell_fire(caster, &holders);
    spells.sync_beyond_sight_from_spell_fire(caster, &holders);
}

fn sync_spell_fire_context(
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
) {
    // `SetSpell_6D5E0` owns the player hand relations and may add a
    // dynamic class-15 holder after the reset-time command mirror was
    // constructed. Rebuild that mirror from the authoritative local
    // player relation on every outer-pass boundary: the next ordinary
    // opcode-6/bit-0x40 latch must be able to select a newly acquired
    // holder, while a remote player's acquisition must remain absent from
    // the local command path.
    let local_player = spells.local_player.clone();
    let enabled_holder_indices = local_player.enabled_spell_holders;
    // Source -1 is an empty hand; the normalized zero also names Fireball.
    let hand_holder_index = |selector: i16| {
        usize::try_from(selector)
            .ok()
            .and_then(|family| enabled_holder_indices.get(family))
            .copied()
            .unwrap_or(0)
    };
    let left_holder_index = hand_holder_index(local_player.left_spell_slot_raw);
    let right_holder_index = hand_holder_index(local_player.right_spell_slot_raw);
    let selected_family = SOURCE_SPELL_INDEX_MAP
        .get(usize::from(local_player.selected_spell_ui_index))
        .copied()
        .unwrap_or(CASTLE_SPELL_FAMILY);
    let selected_holder_index = enabled_holder_indices[usize::from(selected_family)];
    let mut holders = Vec::new();
    for authoritative in spells
        .pickups
        .iter()
        .chain(spells.holders.iter())
        .chain(spells.dynamic_pickups.iter())
    {
        if !enabled_holder_indices.contains(&authoritative.index)
            || holders
                .iter()
                .any(|holder: &SpellActivationHolder| holder.entity_index == authoritative.index)
        {
            continue;
        }
        holders.push(SpellActivationHolder {
            entity_index: authoritative.index,
            model: authoritative.model,
            level_gate: authoritative.level_gate,
            active_value: authoritative.active_value,
            activation_value: authoritative.activation_value,
            mana_cost: if spells.free_spell_usage { 0 } else { authoritative.mana_cost },
            action_marker: authoritative.action_marker,
        });
    }
    let caster = spells.caster;
    let spell_experience = spells.spell_experience;
    let spell_levels = spells.spell_levels;
    let speed_holder_index = enabled_holder_indices[3];
    let speed_holder = holders
        .iter()
        .find(|holder| holder.entity_index == speed_holder_index && holder.model == 3)
        .map(|holder| SpellHolder {
            entity_index: holder.entity_index,
            active_value: holder.active_value,
        });
    core.state.speed_spell_holder_index = speed_holder.map_or(0, |holder| holder.entity_index);
    core.context.speed_spell_holder = speed_holder;
    let Some(fire) = core.context.spell_fire.as_mut() else {
        return;
    };
    fire.caster = caster;
    fire.left_holder_index = left_holder_index;
    fire.right_holder_index = right_holder_index;
    fire.selected_holder_index = selected_holder_index;
    fire.left_subspell_index = local_player.left_subspell_index;
    fire.right_subspell_index = local_player.right_subspell_index;
    fire.selected_spell_ui_index = local_player.selected_spell_ui_index;
    fire.selected_subspell_index = local_player.selected_subspell_index;
    fire.spell_hand_eligibility = local_player.spell_hand_eligibility;
    fire.family_selected_tiers = local_player.family_selected_tiers;
    fire.spell_experience = spell_experience;
    fire.spell_levels = spell_levels;
    fire.enabled_holder_indices = enabled_holder_indices;
    fire.holders = holders;
}

fn refresh_spell_fire_holder_projection(
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
) {
    let caster = spells.caster;
    let holders = spells
        .pickups
        .iter()
        .chain(spells.holders.iter())
        .chain(spells.dynamic_pickups.iter())
        .map(|authoritative| SpellActivationHolder {
            entity_index: authoritative.index,
            model: authoritative.model,
            level_gate: authoritative.level_gate,
            active_value: authoritative.active_value,
            activation_value: authoritative.activation_value,
            mana_cost: if spells.free_spell_usage { 0 } else { authoritative.mana_cost },
            action_marker: authoritative.action_marker,
        })
        .collect::<Vec<_>>();
    let Some(fire) = core.context.spell_fire.as_mut() else {
        return;
    };
    fire.caster = caster;
    for holder in &mut fire.holders {
        if let Some(authoritative) = holders
            .iter()
            .find(|authoritative| authoritative.entity_index == holder.entity_index)
        {
            *holder = *authoritative;
        }
    }
}
