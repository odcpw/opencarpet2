//! Campaign spell progression and acquisition visits.
use crate::native_world::*;

impl CampaignSpellState {
    /// Apply the source `sub_6D8B0(parent, 12, 1)` family-12 award and
    /// `sub_6D9C0` projection to the exact owning player row. The persistent
    /// and runtime words are summed with source i32 wrapping; a newly
    /// computed unlocked level can clamp a selected tier downward, but never
    /// raises it automatically. The convenience arrays are local-player
    /// projections only.
    pub(in crate::native_world) fn award_beyond_sight_experience(&mut self, parent_entity_index: u16, amount: i32) {
        let family = usize::from(BEYOND_SIGHT_FAMILY);
        let owner_index = self
            .players
            .iter()
            .position(|player| player.entity_index == parent_entity_index)
            .expect("Beyond Sight parent remains in the source player rows");
        let mut owner = self.players[owner_index].clone();
        let previous_unlocked = owner.spell_unlocked_levels[family];
        let runtime = owner.runtime_spell_experience[family].wrapping_add(amount);
        let total = owner.persistent_spell_experience[family].wrapping_add(runtime);
        let unlocked = beyond_sight_unlocked_tier(total);
        owner.runtime_spell_experience[family] = runtime;
        owner.spell_unlocked_levels[family] = unlocked;
        owner.record[164 + family * std::mem::size_of::<i32>()
            ..164 + (family + 1) * std::mem::size_of::<i32>()]
            .copy_from_slice(&runtime.to_le_bytes());
        owner.record[502 + family] = unlocked.cast_unsigned();
        if owner.family_selected_tiers[family] > unlocked {
            owner.family_selected_tiers[family] = unlocked;
            owner.record[528 + family] = unlocked.cast_unsigned();
        }
        let source_family_enabled =
            owner.spell_enabled_flags[family] != 0 || owner.enabled_spell_holders[family] != 0;
        let owner_is_local = owner.entity_index == self.local_player.entity_index;
        self.players[owner_index] = owner.clone();
        if owner_is_local {
            self.spell_experience[family] = runtime;
            self.spell_levels[family] = unlocked;
            self.local_player = owner;
        }
        if unlocked != previous_unlocked && source_family_enabled {
            mark_source_audio_call(SourceAudioCallTag::AbilityImprovedTier);
            self.emit_shared_spell_effect(SpellEvent::AbilityImproved {
                source_family: BEYOND_SIGHT_FAMILY,
                tier: unlocked,
            });
            self.emit_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::AbilityImproved,
                entity_index: 0,
                player_index: -1,
                sound_id: 61,
            });
        }
    }

    /// Apply `sub_6D8B0(parent, 3, 1)` for the active Speed holder.
    pub(in crate::native_world) fn award_speed_experience(&mut self, parent_entity_index: u16, amount: i32) {
        self.award_spell_experience(parent_entity_index, 3, amount);
    }

    /// Apply the shared `sub_6D8B0` spell-experience transition for a
    /// package-backed physical spell family.
    pub(crate) fn award_spell_experience(
        &mut self,
        parent_entity_index: u16,
        family: u8,
        amount: i32,
    ) {
        if !self.mission_rewards.allows_experience()
            || parent_entity_index == 0
            || !self.player_entities.iter().any(|entity| {
                entity.index == parent_entity_index && entity.class == 3 && entity.model == 0
            })
        {
            return;
        }
        self.update_spell_experience(parent_entity_index, family, amount, true, true);
    }

    /// The ordinary sub_6D8B0 entry when the caller owns the real arena. Its
    /// Castle visit refreshes the fixed SpellEnabled[2] address after XP add
    /// and before sub_6D9C0's cap/tier visit. Other families use that same
    /// canonical progression transition without a physical holder write.
    pub(crate) fn award_source_spell_experience(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        parent: u16,
        family: u8,
        amount: i32,
    ) -> std::result::Result<(), String> {
        if !self.mission_rewards.allows_experience() || parent == 0 {
            return Ok(());
        }
        let context = crate::native_world::source_target::Context { spells: Some(self), ..Default::default() };
        let Some(actor) = crate::native_world::source_target::status_parent(arena, context, parent)?
            .filter(|row| row.class == 3 && row.model == 0)
        else {
            return Ok(());
        };
        self.sync_player_entity_from_authority(&actor);
        if family != CASTLE_SPELL_FAMILY {
            self.award_spell_experience(parent, family, amount);
            return Ok(());
        }
        let owner_index = self.players.iter().position(|row| row.entity_index == parent)
            .ok_or("source spell reward human has no player state")?;
        let castle = usize::from(CASTLE_SPELL_FAMILY);
        let owner = &self.players[owner_index];
        let slot = owner.enabled_spell_holders[castle];
        let tier = applied_spell_tier(owner.family_selected_tiers[castle])
            .ok_or("source Castle reward selected a negative tier")?;
        // Never accept a typed carrier's stale raw shadow as a spell packet.
        // No ordinary jar producer into other typed kinds is established;
        // their general SetSpell mutation remains explicit unfinished scope.
        if let Some(kind) = crate::native_world::source_target::status_kind(arena, slot)
            && !matches!(kind, ArenaObjectKind::SpellPickup | ArenaObjectKind::SpellReplacement)
        {
            return Err(format!("source Castle reward SetSpell has unsupported current typed carrier {kind:?} at {slot}"));
        }
        let mut holder = if slot == 0 {
            arena.entities.first().cloned()
        } else {
            crate::native_world::source_target::status_parent(
                arena,
                crate::native_world::source_target::Context { spells: Some(self), ..Default::default() },
                slot,
            )?
        }.ok_or("source Castle reward holder address has no current packet")?;
        if usize::from(holder.model) >= PLAYER_SPELL_COUNT {
            return Err("source Castle reward holder has no admitted spell table".into());
        }
        let owner = &mut self.players[owner_index];
        owner.runtime_spell_experience[castle] =
            owner.runtime_spell_experience[castle].wrapping_add(amount);
        owner.record[164 + castle * 4..168 + castle * 4]
            .copy_from_slice(&owner.runtime_spell_experience[castle].to_le_bytes());
        if holder.record[50..52] != [0, 0] {
            holder.record[48..50].copy_from_slice(&u16::from(tier + 1).to_le_bytes());
        } else {
            let physical_parent = holder.source_spell_parent_entity_index();
            let profile = self.source_spell_profile(arena, holder.model, tier, physical_parent)
                .ok_or("source Castle reward holder profile is unavailable")?;
            holder.apply_nyphur_spell_profile(profile, tier);
        }
        arena.entities[usize::from(slot)] = holder.clone();
        self.sync_pickup_from_authority(&holder);
        self.sync_typed_spell_profile_from_holder(slot);
        self.sync_player_entity_from_authority(&holder);
        // The addition is already committed above, so this common visit adds
        // zero and applies the source cap, tier/clamp and announcement order.
        self.update_spell_experience(parent, family, 0, true, true);
        Ok(())
    }

    pub(in crate::native_world) fn update_spell_experience(
        &mut self,
        parent_entity_index: u16,
        family: u8,
        amount: i32,
        announce_improvement: bool,
        cap_castle_experience: bool,
    ) {
        let family = usize::from(family);
        assert!(family < PLAYER_SPELL_COUNT, "spell family is in range");
        let owner_index = self
            .players
            .iter()
            .position(|player| player.entity_index == parent_entity_index)
            .expect("spell holder parent remains in the source player rows");
        let mut owner = self.players[owner_index].clone();
        let previous_unlocked = owner.spell_unlocked_levels[family];
        owner.runtime_spell_experience[family] =
            owner.runtime_spell_experience[family].wrapping_add(amount);
        // sub_6D9C0 caps Castle before calculating the requested family's
        // total, including visits to other families. Revival supplies its
        // existing explicit WINDY/normal cap context; ordinary rewards cap.
        let castle = usize::from(CASTLE_SPELL_FAMILY);
        if cap_castle_experience {
            owner.runtime_spell_experience[castle] = owner.runtime_spell_experience[castle].min(7);
            owner.record[164 + castle * 4..168 + castle * 4]
                .copy_from_slice(&owner.runtime_spell_experience[castle].to_le_bytes());
        }
        let runtime = owner.runtime_spell_experience[family];
        let total = owner.persistent_spell_experience[family].wrapping_add(runtime);
        let unlocked = SPELL_TIER_THRESHOLDS[family]
            .iter()
            .rposition(|threshold| total >= *threshold)
            .unwrap_or(0) as i8;
        owner.spell_unlocked_levels[family] = unlocked;
        owner.record[164 + family * std::mem::size_of::<i32>()
            ..164 + (family + 1) * std::mem::size_of::<i32>()]
            .copy_from_slice(&runtime.to_le_bytes());
        owner.record[502 + family] = unlocked.cast_unsigned();
        if owner.family_selected_tiers[family] > unlocked {
            owner.family_selected_tiers[family] = unlocked;
            owner.record[528 + family] = unlocked.cast_unsigned();
        }
        let family_enabled =
            (owner.spell_enabled_flags[family] != 0 || owner.enabled_spell_holders[family] != 0)
                && (self.progression_map_type == MapType::Cave || family != 25);
        let owner_is_local = owner.entity_index == self.local_player.entity_index;
        self.players[owner_index] = owner.clone();
        if owner_is_local {
            self.spell_experience = owner.runtime_spell_experience;
            self.spell_levels = owner.spell_unlocked_levels;
            self.local_player = owner;
        }
        if announce_improvement && unlocked != previous_unlocked && family_enabled {
            mark_source_audio_call(SourceAudioCallTag::AbilityImprovedTier);
            self.emit_shared_spell_effect(SpellEvent::AbilityImproved {
                source_family: family as u8,
                tier: unlocked,
            });
            self.emit_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::AbilityImproved,
                entity_index: 0,
                player_index: -1,
                sound_id: 61,
            });
        }
    }

    /// Run the source `UpdateScroll_59C80` callback for a live model-5 row.
    /// The source scans every live model-0 player in linked-list order, but
    /// only the local LevelIndex player receives XP and tier updates. A
    /// remote collision still consumes the scroll, so the scan deliberately
    /// does not return early after the first overlap.
    pub fn collect_experience_scroll(
        &mut self,
        source_slot: u16,
        experience_award: i32,
        scroll_position: Position,
        local_player_slot: u8,
        local_player_entity_index: u16,
        local_player_position: Position,
        local_player_life: i32,
        entities: &[EntitySnapshot],
        is_cave: bool,
    ) -> bool {
        if !self.mission_rewards.allows_experience() {
            return false;
        }
        let mut first_collision_entity = None;
        let mut local_collision = false;
        let mut local_player_index = None;
        for (index, player) in self.players.iter().enumerate() {
            let is_local = player.player_color_index() == local_player_slot
                && player.entity_index == local_player_entity_index;
            if is_local {
                local_player_index = Some(index);
            }
            let (active, class, model, life, position) = if is_local {
                (true, 3, 0, local_player_life, local_player_position)
            } else if let Some(entity) = entities
                .iter()
                .find(|entity| entity.index == player.entity_index)
            {
                (
                    entity.active,
                    entity.class,
                    entity.model,
                    entity.life,
                    entity.position,
                )
            } else {
                continue;
            };
            if !active
                || class != 3
                || model != 0
                || life < 0
                || !experience_scroll_overlap(scroll_position, position)
            {
                continue;
            }
            first_collision_entity.get_or_insert(player.entity_index);
            local_collision |= is_local;
        }
        let Some(first_collision_entity) = first_collision_entity else {
            return false;
        };
        self.emit_shared_spell_effect(SpellEvent::ExperienceScrollCollected {
            source_slot,
            player_entity_index: first_collision_entity,
        });
        if local_collision {
            let owner_index =
                local_player_index.expect("local player is present for a local collision");
            let enabled_holders = self.players[owner_index].enabled_spell_holders;
            let mut improved = Vec::new();
            let mut owner = self.players[owner_index].clone();
            // UpdateExperience_6E090 adds only to enabled holders, then caps
            // Castle independently. Normal campaign entry has no WINDY
            // name-cheat bit; that separate input route is not inferred here.
            for family in 0..PLAYER_SPELL_COUNT {
                if enabled_holders[family] != 0 {
                    owner.runtime_spell_experience[family] = owner.runtime_spell_experience[family]
                        .wrapping_add(experience_award);
                }
            }
            let castle = usize::from(CASTLE_SPELL_FAMILY);
            owner.runtime_spell_experience[castle] = owner.runtime_spell_experience[castle].min(7);
            // The following sub_6DB50(0,1) visits ALL 26 rows. Disabled
            // families retain XP but still recompute tiers and clamp their
            // selected tier. Ownership/Cave gate announcements, not the visit.
            for family in 0..PLAYER_SPELL_COUNT {
                let experience = owner.runtime_spell_experience[family];
                owner.record[164 + family * std::mem::size_of::<i32>()
                    ..164 + (family + 1) * std::mem::size_of::<i32>()]
                    .copy_from_slice(&experience.to_le_bytes());
                self.spell_experience[family] = experience;
                let previous_level = owner.spell_unlocked_levels[family];
                let total = owner.persistent_spell_experience[family].wrapping_add(experience);
                let level = SPELL_TIER_THRESHOLDS[family]
                    .iter()
                    .rposition(|threshold| total >= *threshold)
                    .unwrap_or(0) as i8;
                owner.spell_unlocked_levels[family] = level;
                owner.record[502 + family] = level.cast_unsigned();
                self.spell_levels[family] = level;
                if owner.family_selected_tiers[family] > level {
                    owner.family_selected_tiers[family] = level;
                    owner.record[528 + family] = level.cast_unsigned();
                }
                let announce = (owner.spell_enabled_flags[family] != 0
                    || enabled_holders[family] != 0)
                    && (is_cave || family != 25);
                if level != previous_level && announce {
                    improved.push((family as u8, level));
                }
            }
            self.players[owner_index] = owner.clone();
            mark_source_audio_call(SourceAudioCallTag::ExperienceScrollPickup);
            self.emit_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ExperienceScroll,
                // Preserve the literal color/LevelIndex argument. Normal
                // player zero uses source sound's centered null sentinel.
                entity_index: u16::from(local_player_slot),
                player_index: -1,
                sound_id: 63,
            });
            for (family, tier) in improved {
                mark_source_audio_call(SourceAudioCallTag::AbilityImprovedTier);
                self.emit_shared_spell_effect(SpellEvent::AbilityImproved {
                    source_family: family,
                    tier,
                });
                self.emit_flight_effect(FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::AbilityImproved,
                    entity_index: u16::from(local_player_slot),
                    player_index: -1,
                    sound_id: 61,
                });
            }
            self.local_player = owner;
        }
        true
    }

    #[must_use]
    pub fn acquisition_states(&self) -> &[SpellHolderAcquisitionState] {
        &self.acquisitions
    }

    #[must_use]
    pub fn persistent_acquisition_states(&self) -> &BTreeMap<u16, SpellHolderAcquisitionState> {
        &self.persistent_acquisitions
    }

    /// Reach the pinned generic `sub_68FF0` acquisition helper from the
    /// production Level 2 reset projection.  The caller owns collision
    /// detection (the source `sub_106C0` query); this method applies the
    /// source relation, hand, timer, action, player-record, and presentation
    /// writes once that predicate is true.
    pub fn acquire_spell_holder(
        &mut self,
        family: u8,
        role: PhysicalSpellActionRole,
        overlaps: bool,
    ) -> Result<SpellHolderAcquisitionOutcome> {
        let owner_index = self
            .players
            .iter()
            .position(|player| player.entity_index == self.player_entity.index)
            .unwrap_or(0);
        self.acquire_spell_holder_for_player(family, role, overlaps, owner_index)
    }

    pub(in crate::native_world) fn acquire_spell_holder_for_player(
        &mut self,
        family: u8,
        role: PhysicalSpellActionRole,
        overlaps: bool,
        owner_index: usize,
    ) -> Result<SpellHolderAcquisitionOutcome> {
        let index = self
            .acquisitions
            .iter()
            .position(|state| state.family == family)
            .ok_or_else(|| {
                NativeWorldError::new(format!("unsupported Level 2 spell family {family}"))
            })?;
        let owner = self.players[owner_index].clone();
        let family_index = usize::from(family);
        let left_spell_slot = owner.left_spell_slot_raw;
        let right_spell_slot = owner.right_spell_slot_raw;
        let left_subspell_index = owner.left_subspell_index;
        let right_subspell_index = owner.right_subspell_index;
        self.acquisitions[index].owner_entity_index = owner.entity_index;
        self.acquisitions[index].holder_relation = owner.enabled_spell_holders[usize::from(family)];
        // SetSpell reads the owner's current array_0x437 entry on every
        // acquisition; do not keep the reset-time tier when gameplay changes
        // the selected tier between source pulses.
        self.acquisitions[index].selected_tier = owner.family_selected_tiers[family_index];
        self.acquisitions[index].left_spell_slot = left_spell_slot;
        self.acquisitions[index].right_spell_slot = right_spell_slot;
        self.acquisitions[index].left_subspell_index = left_subspell_index;
        self.acquisitions[index].right_subspell_index = right_subspell_index;
        if let Some(pickup) = self.pickup(self.acquisitions[index].source_slot) {
            self.acquisitions[index].return_side = pickup.source_word_4a();
        }
        // `SetSpell_6D5E0` has a distinct active-holder branch: it only
        // rewrites word_0x2C and must leave the cold payload/hash projection
        // untouched.  Preserve those fields across the generic owner/hand
        // transition so the typed state follows the same branch.
        let active_setspell_projection = self
            .pickup(self.acquisitions[index].source_slot)
            .and_then(|pickup| {
                (u16::from_le_bytes(
                    pickup.record[50..52]
                        .try_into()
                        .expect("entity word 0x2e record extent"),
                ) != 0)
                    .then_some(self.acquisitions[index])
            });
        let return_side = self.acquisitions[index].return_side;
        let result = acquire_spell_holder_with_return_side(
            &mut self.acquisitions[index],
            role,
            overlaps,
            return_side,
        );
        let outcome = match result {
            SpellHolderAcquisitionResult::Acquired(outcome) => outcome,
            SpellHolderAcquisitionResult::Rejected(failure) => {
                return Err(NativeWorldError::new(format!(
                    "Level 2 spell family {family} acquisition rejected: {failure:?}"
                )));
            }
        };
        if let Some(previous) = active_setspell_projection {
            let state = &mut self.acquisitions[index];
            state.subspell_index = previous.subspell_index;
            state.word_0x30 = previous.word_0x30;
            state.byte_0x3b = previous.byte_0x3b;
            state.byte_0x3c = previous.byte_0x3c;
            state.font_type_index = previous.font_type_index;
            state.mana_regen = previous.mana_regen;
            state.max_mana = previous.max_mana;
            state.mana = previous.mana;
        } else if applied_spell_tier(owner.family_selected_tiers[family_index])
            .is_some_and(|tier| {
                self.local_spell_price(family, tier, owner.entity_index).is_some()
                    || self.published_spell_power(family, tier).is_some()
            })
        {
            // Acquisition shares the menu/SetSpell power and local price policy.
            let tier = applied_spell_tier(owner.family_selected_tiers[family_index])
                .expect("successful acquisition has a valid tier");
            let profile = self.physical_spell_profile(family, tier, owner.entity_index, None)
                .expect("successful acquisition has a source profile");
            let state = &mut self.acquisitions[index];
            state.subspell_index = profile.subspell_index;
            state.max_mana = profile.max_mana;
            state.mana = profile.mana;
            state.mana_regen = profile.mana_regen;
        } else if self.free_spell_usage {
            // Cold `SetSpell_6D5E0` applies the global free-spell option only
            // after calculating the ordinary profile. `max_mana` remains the
            // source mana-cost result; only these two fields are overridden.
            let state = &mut self.acquisitions[index];
            state.mana_regen = 0;
            state.mana = 1;
        }
        let state = self.acquisitions[index];
        let owner_entity_index = self.players[owner_index].entity_index;
        {
            let owner = &mut self.players[owner_index];
            owner.enabled_spell_holders[family_index] = outcome.source_slot;
            owner.acquired_spell_flags[family_index] = state.learned;
            owner.record[268 + family_index * 2..270 + family_index * 2]
                .copy_from_slice(&outcome.source_slot.to_le_bytes());
            owner.record[476 + family_index] = state.learned;
            match outcome.hand {
                crate::spell_activation::SpellHand::Left => {
                    owner.left_spell_slot_raw = state.left_spell_slot;
                    owner.left_spell_slot = family;
                    owner.left_subspell_index = state.left_subspell_index;
                    owner.record[554..556].copy_from_slice(&state.left_spell_slot.to_le_bytes());
                    owner.record[558] = state.left_subspell_index.to_le_bytes()[0];
                }
                crate::spell_activation::SpellHand::Right => {
                    owner.right_spell_slot_raw = state.right_spell_slot;
                    owner.right_spell_slot = family;
                    owner.right_subspell_index = state.right_subspell_index;
                    owner.record[556..558].copy_from_slice(&state.right_spell_slot.to_le_bytes());
                    owner.record[559] = state.right_subspell_index.to_le_bytes()[0];
                }
            }
            if owner_index == 0 {
                self.local_player = owner.clone();
            }
        }
        if let Some(pickup) = self.pickup_mut(outcome.source_slot) {
            pickup.control_flags |= 1;
            pickup.record[16] |= 1;
            pickup.record[19] &= !2;
            pickup.control_flags = u32::from_le_bytes(
                pickup.record[16..20]
                    .try_into()
                    .expect("entity control flag record extent"),
            );
            pickup.record[44..46].copy_from_slice(&state.parent_entity_index.to_le_bytes());
            pickup.action = outcome.holder_action;
            pickup.record[73] = outcome.holder_action;
            pickup.record[58..60].copy_from_slice(&state.presentation_timer.to_le_bytes());
            // SetSpell_6D5E0's source-visible writes. An already-active
            // holder updates only word_0x2C; a cold holder receives the full
            // subspell/font/mana payload.
            let active_word_2e = u16::from_le_bytes(
                pickup.record[50..52]
                    .try_into()
                    .expect("entity word 0x2e record extent"),
            );
            if active_word_2e != 0 {
                let loc_spell_id = u16::from(
                    applied_spell_tier(state.selected_tier)
                        .expect("successful SetSpell keeps a non-negative tier"),
                ) + 1;
                pickup.record[48..50].copy_from_slice(&loc_spell_id.to_le_bytes());
            } else {
                pickup.subspell_index = state.subspell_index;
                pickup.record[46..48].copy_from_slice(&state.subspell_index.to_le_bytes());
                pickup.record[52..54].copy_from_slice(&state.word_0x30.to_le_bytes());
                pickup.activation_value = state.word_0x30;
                pickup.byte_3b = state.byte_0x3b;
                pickup.record[63] = state.byte_0x3b;
                pickup.byte_3c = 0;
                pickup.record[64] = 0;
                pickup.action_marker = 0;
                pickup.font_type_index = 0;
                pickup.record[65] = 0;
                pickup.mana_regen = state.mana_regen;
                pickup.record[140..144].copy_from_slice(&state.mana_regen.to_le_bytes());
                pickup.max_mana = state.max_mana;
                pickup.mana_cost = state.max_mana;
                pickup.record[144..148].copy_from_slice(&state.max_mana.to_le_bytes());
                pickup.mana = state.mana;
                pickup.record[148..152].copy_from_slice(&state.mana.to_le_bytes());
                let applied_tier = applied_spell_tier(state.selected_tier)
                    .expect("successful SetSpell keeps a non-negative tier");
                pickup.record[74] = applied_tier;
                pickup.level_gate = applied_tier.cast_signed();
            }
            // Successful `sub_68FF0` sets the pickup ownership bit; it does
            // not call DisableEntityDrawing. The latter is only applied by
            // the positive-life prefix when life decrements from one to zero.
            pickup.record[78..80].copy_from_slice(&0_i16.to_le_bytes());
        }
        // The active SetSpell branch only queues the newly selected tier in
        // word_0x2E; the running holder keeps its current word_0x30/mana
        // payload until cleanup. Read that post-branch projection before
        // seeding a typed active lifecycle so it cannot jump tiers early.
        let active_holder_projection = self.pickup(outcome.source_slot).cloned();
        if family == 6 && outcome.parent_entity_index == self.player_entity.index {
            let parent = self
                .player_entities
                .get(owner_index)
                .cloned()
                .unwrap_or_else(|| self.player_entity.clone());
            let mut shield = ShieldState::new(
                applied_spell_tier(state.selected_tier)
                    .expect("successful Shield SetSpell keeps a non-negative tier"),
                outcome.source_slot,
                outcome.parent_entity_index,
                parent.mana,
                parent.life,
            )
            .expect("validated Level 2 Shield tier");
            shield.parent_mana_regen = parent.mana_regen;
            shield.parent_status_flags = parent.control_flags;
            self.shield = Some(shield);
            self.sync_shield_projection();
        } else if family == 11 && outcome.parent_entity_index == self.player_entity.index {
            let parent = self
                .player_entities
                .get(owner_index)
                .cloned()
                .unwrap_or_else(|| self.player_entity.clone());
            let mut invisible = InvisibleState::new(
                applied_spell_tier(state.selected_tier)
                    .expect("successful Invisible SetSpell keeps a non-negative tier"),
                outcome.source_slot,
                outcome.parent_entity_index,
                parent.mana,
                parent.life,
            )
            .expect("validated Level 2 Invisible tier");
            invisible.parent_mana_regen = parent.mana_regen;
            invisible.parent_status_flags = parent.control_flags;
            self.invisible = Some(invisible);
            self.sync_invisible_projection();
        } else if family == BEYOND_SIGHT_FAMILY
            && outcome.parent_entity_index == self.player_entity.index
        {
            let parent = self
                .player_entities
                .get(owner_index)
                .cloned()
                .unwrap_or_else(|| self.player_entity.clone());
            let mut beyond_sight = BeyondSightState::new(
                applied_spell_tier(state.selected_tier)
                    .expect("successful Beyond Sight SetSpell keeps a non-negative tier"),
                outcome.source_slot,
                outcome.parent_entity_index,
                parent.mana,
                parent.life,
            )
            .expect("validated Level 2 Beyond Sight tier");
            beyond_sight.parent_mana_regen = parent.mana_regen;
            if let Some(holder) = active_holder_projection.as_ref() {
                Self::copy_beyond_sight_holder(&mut beyond_sight, holder);
            }
            self.beyond_sight = Some(beyond_sight);
            self.sync_beyond_sight_projection();
        }
        // `sub_68FF0` prepares sound 18 before writing the holder/player
        // transition. The state mutation is transactional here, but the
        // externally observable journal must retain that source chronology.
        mark_source_audio_call(SourceAudioCallTag::SpellPickup);
        self.emit_spell_audio(FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::SpellPickup,
            entity_index: owner_entity_index,
            player_index: -1,
            sound_id: 18,
        }, sim_definition::CampaignSpellAudioRole::SpellPickup);
        self.emit_shared_spell_effect(SpellEvent::SpellAcquired {
            source_slot: outcome.source_slot,
            player_entity_index: owner_entity_index,
            family,
            holder_action: outcome.holder_action,
        });
        Ok(outcome)
    }

    /// Source-pass adapter for the authored Level 2 pickup rows. This follows
    /// the `sub_68FF0` prefix before calling the owner transition: life is
    /// decremented first, the pickup is terrain-relaxed, and the source map
    /// scan considers only live model-0 players with an empty SpellEnabled
    /// relation. Rows 155/156 are admitted only after their authored event
    /// constructor materialises a live map entity.
    #[cfg(test)]
    pub(crate) fn step_spell_acquisition(
        &mut self,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        let source_player_order = (0..self.players.len()).collect::<Vec<_>>();
        self.step_spell_acquisition_with_castle_mana(
            family,
            player_entity_index,
            player_position,
            terrain,
            None,
            &source_player_order,
        )
    }

    fn step_spell_acquisition_with_castle_mana(
        &mut self,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
        parent_castle_mana: Option<i32>,
        source_player_order: &[usize],
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        if player_entity_index != self.player_entity.index {
            return Err(NativeWorldError::new(format!(
                "Level 2 spell acquisition received player slot {player_entity_index}, expected {}",
                self.player_entity.index
            )));
        }
        self.player_entity.position = player_position;
        self.player_entity.record[80..82].copy_from_slice(&player_position.x.to_le_bytes());
        self.player_entity.record[82..84].copy_from_slice(&player_position.y.to_le_bytes());
        self.player_entity.record[84..86].copy_from_slice(&player_position.z.to_le_bytes());
        if let Some(player_entity) = self
            .player_entities
            .iter_mut()
            .find(|entity| entity.index == player_entity_index)
        {
            player_entity.position = player_position;
            player_entity.record[80..82].copy_from_slice(&player_position.x.to_le_bytes());
            player_entity.record[82..84].copy_from_slice(&player_position.y.to_le_bytes());
            player_entity.record[84..86].copy_from_slice(&player_position.z.to_le_bytes());
        }
        let Some(index) = self
            .acquisitions
            .iter()
            .position(|state| state.family == family)
        else {
            return Err(NativeWorldError::new(format!(
                "unsupported Level 2 spell family {family}"
            )));
        };
        let source_slot = self.acquisitions[index].source_slot;
        let source_action = self
            .pickup(source_slot)
            .map(|pickup| pickup.action)
            .unwrap_or(self.acquisitions[index].source_action);
        let role = if physical_spell_action(family, PhysicalSpellActionRole::PersistentPickup)
            == Some(source_action)
        {
            PhysicalSpellActionRole::PersistentPickup
        } else if physical_spell_action(family, PhysicalSpellActionRole::OrdinaryPickup)
            == Some(source_action)
        {
            PhysicalSpellActionRole::OrdinaryPickup
        } else if physical_spell_action(family, PhysicalSpellActionRole::Active)
            == Some(source_action)
        {
            if family == 6 && source_action == SHIELD_ACTIVE_ACTION {
                self.step_shield_source_slot(source_slot, parent_castle_mana);
            } else if family == 11 && source_action == INVISIBLE_ACTIVE_ACTION {
                self.step_invisible_source_slot(source_slot, parent_castle_mana);
            } else if family == BEYOND_SIGHT_FAMILY && source_action == BEYOND_SIGHT_ACTIVE_ACTION {
                self.step_beyond_sight_source_slot(source_slot, parent_castle_mana);
            }
            // The source cursor still reaches the live holder row, but its
            // pickup transition has already completed. The active family
            // lifecycles advance above; other active families remain
            // deliberately bounded to their acquisition seam.
            return Ok(None);
        } else {
            return Err(NativeWorldError::new(format!(
                "Level 2 spell family {family} has unsupported source action {source_action}"
            )));
        };
        let continue_scan = self.acquisitions[index].step_source_life();
        let source_life = self.acquisitions[index].source_life;
        if let Some(pickup) = self.pickup_mut(source_slot) {
            pickup.life = source_life;
            pickup.record[12..16].copy_from_slice(&source_life.to_le_bytes());
            if !continue_scan {
                pickup.disable_drawing();
            }
        }
        if !continue_scan {
            return Ok(None);
        }
        if self.pickup(source_slot).is_none() {
            return Ok(None);
        }
        let mut pickup = self
            .pickup(source_slot)
            .cloned()
            .expect("validated Level 2 spell source row remains live");
        let ground = terrain.ground_height(pickup.position);
        if pickup.position.z > ground {
            pickup.position.z = pickup.position.z.wrapping_sub(128);
        }
        if pickup.position.z <= ground {
            pickup.position.z = ground;
        }
        pickup.record[84..86].copy_from_slice(&pickup.position.z.to_le_bytes());
        // Source `byte_0x3E_62` is the action cadence byte at record 66,
        // distinct from the byte0 control flags at record 16.
        if pickup.phase & 3 != 0 {
            if let Some(live) = self.pickup_mut(source_slot) {
                live.clone_from(&pickup);
            }
            return Ok(None);
        }
        // First source-list pass: the active level/player-colour owner marks
        // the pickup's byte0 flag before the collision owner pass. Level 2's
        // local source colour is zero (the same `LevelIndex_0xc` selector
        // used by the pinned routine); this branch is intentionally kept
        // separate from the SpellEnabled collision gate below.
        if pickup.control_flags & 1 == 0
            && source_player_order.iter().copied().any(|player_index| {
                let Some(player) = self.players.get(player_index) else {
                    return false;
                };
                player.enabled_spell_holders[usize::from(family)] != 0
                    && player.player_color_index() == 0
                    && self
                        .player_entities
                        .get(player_index)
                        .is_some_and(|entity| {
                            entity.active && entity.model == 0 && entity.life >= 0
                        })
            })
        {
            pickup.control_flags |= 1;
            pickup.record[16] |= 1;
        }
        let mut owner_index = None;
        for &player_index in source_player_order {
            let Some(player) = self.players.get(player_index) else {
                continue;
            };
            if player.enabled_spell_holders[usize::from(family)] != 0 {
                continue;
            }
            let Some(entity) = self.player_entities.get(player_index) else {
                continue;
            };
            // The source linked-list filter is model==0 and life>=0. The
            // collision query itself is exactly `sub_106C0`.
            if entity.active
                && entity.model == 0
                && entity.life >= 0
                && source_intersects(&pickup, entity)
            {
                owner_index = Some(player_index);
                break;
            }
        }
        let Some(owner_index) = owner_index else {
            if let Some(live) = self.pickup_mut(source_slot) {
                live.clone_from(&pickup);
            }
            return Ok(None);
        };
        if let Some(live) = self.pickup_mut(source_slot) {
            live.clone_from(&pickup);
        }
        self.acquire_spell_holder_for_player(family, role, true, owner_index)
            .map(Some)
    }

    /// Production source-dispatch wrapper for `sub_69250`: when the live
    /// source carries a persistent action, the successful holder transition
    /// creates the next replacement in the shared economy arena and binds it
    /// back into this same entity projection for the run-again cursor.
    #[cfg(test)]
    pub(crate) fn step_spell_acquisition_with_economy(
        &mut self,
        economy: &mut WorldObjectState,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        let source_player_order = (0..self.players.len()).collect::<Vec<_>>();
        self.step_spell_acquisition_with_economy_in_source_order(
            economy,
            family,
            player_entity_index,
            player_position,
            terrain,
            &source_player_order,
        )
    }

    pub(crate) fn step_spell_source_acquisition_in_source_order(
        &mut self,
        economy: &mut WorldObjectState,
        source_slot: u16,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
        source_player_order: &[usize],
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        self.prepare_source_acquisition(source_slot)?;
        if self.acquisitions.iter().any(|state| state.family == family && state.source_slot != source_slot) {
            return self.step_spell_replacement_acquisition_with_economy_in_source_order(
                economy, source_slot, family, player_entity_index, player_position, terrain,
                source_player_order,
            );
        }
        self.step_spell_acquisition_with_economy_in_source_order(
            economy, family, player_entity_index, player_position, terrain, source_player_order,
        )
    }

    fn step_spell_acquisition_with_economy_in_source_order(
        &mut self,
        economy: &mut WorldObjectState,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
        source_player_order: &[usize],
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        let active_parent = self
            .invisible
            .and_then(|invisible| {
                (invisible.holder_entity_index
                    == self
                        .acquisitions
                        .iter()
                        .find(|state| state.family == family)
                        .map_or(0, |state| state.source_slot))
                .then_some(invisible.parent_entity_index)
            })
            .or_else(|| {
                self.beyond_sight.and_then(|beyond_sight| {
                    (beyond_sight.holder_entity_index
                        == self
                            .acquisitions
                            .iter()
                            .find(|state| state.family == family)
                            .map_or(0, |state| state.source_slot))
                    .then_some(beyond_sight.parent_entity_index)
                })
            });
        let parent_castle_mana = economy
            .castle()
            .filter(|castle| {
                castle.active
                    && matches!(family, 11 | BEYOND_SIGHT_FAMILY)
                    && active_parent == Some(castle.owner_entity_index)
            })
            .map(|castle| castle.mana);
        let result = self.step_spell_acquisition_with_castle_mana(
            family,
            player_entity_index,
            player_position,
            terrain,
            parent_castle_mana,
            source_player_order,
        )?;
        let Some(outcome) = result else {
            return Ok(None);
        };
        self.reprice_acquired_castle_holder(economy, outcome);
        if outcome.replacement_action.is_none() {
            return Ok(Some(outcome));
        }
        let economy_before = economy.clone();
        let position = economy
            .mark_spell_replacement_acquired(outcome.source_slot, outcome.holder_action)
            .or_else(|| {
                let position = self.pickup(outcome.source_slot)?.position;
                // Authored/reset persistent sources are not replacement
                // products yet; their first holder conversion is in place.
                let _ = economy.sync_spell_pickup_projection(
                    outcome.source_slot,
                    outcome.holder_action,
                    position,
                );
                Some(position)
            })
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "Level 2 persistent source {} is absent from the economy arena",
                    outcome.source_slot
                ))
            })?;
        let Some(replacement) =
            economy.allocate_spell_replacement(family, outcome.parent_entity_index, position)
        else {
            // `sub_69250` keeps the successful holder transition even when
            // NewEvent has no free row; the next replacement is simply
            // absent until a later source creates one.
            return Ok(Some(outcome));
        };
        if let Err(error) = self.materialize_spell_replacement_pickup(replacement) {
            *economy = economy_before;
            return Err(error);
        }
        Ok(Some(outcome))
    }

    /// Dispatch one economy-owned persistent source without aliasing the
    /// authored ordinary source of the same family. The source game can keep
    /// both rows live at once, so the temporary family slot is restored after
    /// this source-local transition and the replacement state is keyed by its
    /// own arena slot.
    #[cfg(test)]
    pub(crate) fn step_spell_replacement_acquisition_with_economy(
        &mut self,
        economy: &mut WorldObjectState,
        source_slot: u16,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        let source_player_order = (0..self.players.len()).collect::<Vec<_>>();
        self.step_spell_replacement_acquisition_with_economy_in_source_order(
            economy,
            source_slot,
            family,
            player_entity_index,
            player_position,
            terrain,
            &source_player_order,
        )
    }

    pub(in crate::native_world) fn step_spell_replacement_acquisition_with_economy_in_source_order(
        &mut self,
        economy: &mut WorldObjectState,
        source_slot: u16,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
        source_player_order: &[usize],
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        let pickup = self.pickup(source_slot).cloned().filter(|pickup| {
            pickup.active && pickup.class == 15 && pickup.model == family
        }).ok_or_else(|| NativeWorldError::new(format!(
            "Level 2 persistent source row {source_slot} is not current family {family}"
        )))?;
        self.prepare_source_acquisition(source_slot)?;
        let family_index = self
            .acquisitions
            .iter()
            .position(|state| state.family == family)
            .ok_or_else(|| {
                NativeWorldError::new(format!("unsupported Level 2 spell family {family}"))
            })?;
        let base_state = self.acquisitions[family_index];
        // The numeric address may have been reclaimed and reused since an
        // earlier callback. Every input is already owned by the current
        // pickup or player; a cached address is an observation, not authority.
        self.persistent_acquisitions.remove(&source_slot);
        let mut source_state = Self::acquisition_from_source(&pickup, &self.local_player);
        if let Some(source) = economy.spell_pickups().iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
        {
            source_state.authored_source_index = source.authored_index;
        }
        self.acquisitions[family_index] = source_state;
        let result = self.step_spell_acquisition_with_castle_mana(
            family,
            player_entity_index,
            player_position,
            terrain,
            None,
            source_player_order,
        );
        if let Ok(Some(outcome)) = result.as_ref() {
            self.reprice_acquired_castle_holder(economy, *outcome);
        }
        let result_state = self.acquisitions[family_index];
        self.acquisitions[family_index] = base_state;
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                self.persistent_acquisitions
                    .insert(source_slot, result_state);
                return Err(error);
            }
        };
        let Some(outcome) = outcome else {
            self.persistent_acquisitions
                .insert(source_slot, result_state);
            return Ok(None);
        };
        if outcome.replacement_action.is_none() {
            return Ok(Some(outcome));
        }

        let economy_before = economy.clone();
        let position = economy
            .mark_spell_replacement_acquired(source_slot, outcome.holder_action)
            .or_else(|| {
                let position = self.pickup(source_slot)?.position;
                let _ = economy.sync_spell_pickup_projection(
                    source_slot,
                    outcome.holder_action,
                    position,
                );
                Some(position)
            })
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "Level 2 persistent source {source_slot} is absent from the economy arena"
                ))
            })?;
        let Some(replacement) =
            economy.allocate_spell_replacement(family, outcome.parent_entity_index, position)
        else {
            // The holder transition has succeeded; a full source arena simply
            // means there is no next persistent row to materialise.
            return Ok(Some(outcome));
        };
        if let Err(error) = self.materialize_spell_replacement_pickup(replacement) {
            *economy = economy_before;
            self.persistent_acquisitions
                .insert(source_slot, result_state);
            return Err(error);
        }
        let mut next_state = result_state;
        next_state.source_slot = replacement.source_entity_index;
        next_state.authored_source_index = 0;
        next_state.source_action = replacement.action;
        next_state.source_life = 0;
        next_state.source_draw_enabled = true;
        self.persistent_acquisitions
            .insert(replacement.source_entity_index, next_state);
        Ok(Some(outcome))
    }

    /// Dispatch the authored Level 2 Speed pickup at source slot 75.
    ///
    /// This follows the source order of `GetScroll_69DB0`: advance the pickup
    /// cadence byte, reject non-overlap or an already-owned family, then
    /// convert the world pickup into its holder and prepare sound 18. The
    /// model-12 row at slot 38 is intentionally not routed through this
    /// Level 1 family primitive; its later Level 2 family owns that behavior.
    #[cfg(test)]
    pub(crate) fn step_speed_pickup(
        &mut self,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<SpeedPickupStep> {
        self.step_speed_pickup_inner(player_entity_index, player_position, terrain, true)
    }

    /// Source `UpdateEntities` keeps one presentation/event stream across
    /// ascending entity slots. The outer dispatcher therefore uses this
    /// preserving variant; isolated direct calls retain the public method's
    /// per-call event reset.
    fn step_speed_pickup_in_source_order(
        &mut self,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<SpeedPickupStep> {
        self.step_speed_pickup_inner(player_entity_index, player_position, terrain, false)
    }

    fn step_speed_pickup_inner(
        &mut self,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
        clear_events: bool,
    ) -> Result<SpeedPickupStep> {
        if player_entity_index != self.player_entity.index {
            return Err(NativeWorldError::new(format!(
                "Level 2 Speed pickup received player slot {player_entity_index}, expected {}",
                self.player_entity.index
            )));
        }
        if clear_events {
            self.events.clear();
        }
        let pickup_index = self
            .pickups
            .iter()
            .position(|entity| entity.index == LEVEL2_SHARED_SPELL_PICKUP_SLOTS[1])
            .ok_or_else(|| NativeWorldError::new("Level 2 Speed pickup slot 75 is absent"))?;
        let speed_cost = self.local_spell_price(SPEED_SPELL_FAMILY, 0, player_entity_index);
        let published_profile = speed_cost.and_then(|_| {
            self.physical_spell_profile(SPEED_SPELL_FAMILY, 0, player_entity_index, None)
        });
        let pickup = &mut self.pickups[pickup_index];
        let previous_action = pickup.action;
        let previous_phase = pickup.phase;
        // `sub_68FF0` begins by relaxing the pickup body against the shared
        // terrain query. The surrounding Level2 session owns map-chain
        // surgery; this adapter deliberately claims only the row-local Z
        // write and records that boundary in the typed state below.
        let ground = terrain.ground_height(pickup.position);
        if pickup.position.z > ground {
            pickup.position.z = pickup.position.z.wrapping_sub(128);
        }
        if pickup.position.z <= ground {
            pickup.position.z = ground;
        }
        pickup.record[84..86].copy_from_slice(&pickup.position.z.to_le_bytes());
        pickup.phase = pickup.phase.wrapping_add(1);
        pickup.record[66] = pickup.phase;
        self.player_entity.position = player_position;
        self.player_entity.record[80..82].copy_from_slice(&player_position.x.to_le_bytes());
        self.player_entity.record[82..84].copy_from_slice(&player_position.y.to_le_bytes());
        self.player_entity.record[84..86].copy_from_slice(&player_position.z.to_le_bytes());

        let overlaps = source_intersects(pickup, &self.player_entity);
        let already_owned = self.speed.active_value != 0 || pickup.action == 9;
        let in_cadence = previous_phase & 3 == 0;
        if pickup.action != 10 || !overlaps || already_owned || !in_cadence {
            return Ok(SpeedPickupStep {
                source_slot: pickup.index,
                player_entity_index,
                previous_action,
                action: pickup.action,
                previous_phase,
                phase: pickup.phase,
                collected: false,
            });
        }

        // `sub_68FF0` preserves the class-15 source row as the holder. The
        // fixed Speed action/cost are the Level 1 family constants already
        // bound by this Level 2 census.
        pickup.record[16] |= 1;
        pickup.record[19] &= !2;
        pickup.control_flags |= 1;
        pickup.control_flags &= !0x0200_0000;
        pickup.record[44..46].copy_from_slice(&player_entity_index.to_le_bytes());
        pickup.action = 9;
        pickup.record[73] = pickup.action;
        pickup.active_value = 0;
        pickup.record[50..52].copy_from_slice(&0_i16.to_le_bytes());
        pickup.record[58..60].copy_from_slice(&64_i16.to_le_bytes());
        // The player state stores the holder relation and subspell selection
        // separately from the entity row. Level 2's source uses family 3 and
        // the first Speed subspell for this authored pickup.
        let family = usize::from(SPEED_SPELL_FAMILY);
        self.local_player.enabled_spell_holders[family] = pickup.index;
        self.local_player.record[268 + family * 2..270 + family * 2]
            .copy_from_slice(&pickup.index.to_le_bytes());
        self.local_player.acquired_spell_flags[family] = 1;
        self.local_player.record[476 + family] = 1;
        self.local_player.family_selected_tiers[family] = 0;
        self.local_player.record[528 + family] = 0;
        if self.local_player.left_spell_slot_raw < 0 || self.local_player.right_spell_slot_raw != -1
        {
            self.local_player.left_spell_slot_raw = i16::from(SPEED_SPELL_FAMILY);
            self.local_player.left_spell_slot = SPEED_SPELL_FAMILY;
            self.local_player.left_subspell_index = 0;
            self.local_player.record[554..556]
                .copy_from_slice(&i16::from(SPEED_SPELL_FAMILY).to_le_bytes());
            self.local_player.record[558] = 0;
        } else {
            self.local_player.right_spell_slot_raw = i16::from(SPEED_SPELL_FAMILY);
            self.local_player.right_spell_slot = SPEED_SPELL_FAMILY;
            self.local_player.right_subspell_index = 0;
            self.local_player.record[556..558]
                .copy_from_slice(&i16::from(SPEED_SPELL_FAMILY).to_le_bytes());
            self.local_player.record[559] = 0;
        }
        self.speed_pickup_state = SpeedPickupState {
            owner_entity_index: player_entity_index,
            collected: true,
            visible: false,
            state_timer: 64,
        };
        self.speed.entity_index = pickup.index;
        self.speed.model = SPEED_SPELL_FAMILY;
        self.speed.activation_value = SPEED_SPELL_ACTIVATION_TICKS;
        self.speed.mana_cost = speed_cost.unwrap_or(SPEED_SPELL_MANA_COST);
        if let Some(profile) = published_profile {
            pickup.max_mana = profile.max_mana;
            pickup.mana_cost = profile.max_mana;
            pickup.mana = profile.mana;
            pickup.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
            pickup.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
        }
        let source_slot = pickup.index;
        let action = pickup.action;
        let phase = pickup.phase;
        self.emit_shared_spell_effect(SpellEvent::SpellCollected {
            source_slot,
            player_entity_index,
            family: SPEED_SPELL_FAMILY,
        });
        mark_source_audio_call(SourceAudioCallTag::SpellPickup);
        self.emit_spell_audio(FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::SpellPickup,
            entity_index: player_entity_index,
            player_index: 0,
            sound_id: 18,
        }, sim_definition::CampaignSpellAudioRole::SpellPickup);
        Ok(SpeedPickupStep {
            source_slot,
            player_entity_index,
            previous_action,
            action,
            previous_phase,
            phase,
            collected: true,
        })
    }

    /// Dispatch one of the two reset-census pickup rows in source order.
    ///
    /// Slot 38 is returned as a mechanical exclusion (`None`) because its
    /// model-12 family is not implemented here. Unknown slots fail
    /// closed instead of being treated as a nearby Level 1 family.
    pub fn step_shared_pickup(
        &mut self,
        source_slot: u16,
        player_entity_index: u16,
        player_position: Position,
        terrain: &SessionTerrain,
    ) -> Result<Option<SpeedPickupStep>> {
        match source_slot {
            38 if player_entity_index == self.player_entity.index => Ok(None),
            38 => Err(NativeWorldError::new(format!(
                "Level 2 shared pickup received player slot {player_entity_index}, expected {}",
                self.player_entity.index
            ))),
            75 => self
                .step_speed_pickup_in_source_order(player_entity_index, player_position, terrain)
                .map(Some),
            _ => Err(NativeWorldError::new(format!(
                "unknown Level 2 shared pickup source slot {source_slot}"
            ))),
        }
    }
}

#[cfg(test)]
mod scroll_progression_tests;

impl CampaignSpellState {
    pub(crate) fn unlock_debug_spell_tiers(&mut self) {
        let local = &mut self.local_player;
        for (family, holder) in local.enabled_spell_holders.iter().enumerate() {
            if *holder != 0 {
                local.spell_unlocked_levels[family] = 2;
                local.record[502 + family] = 2;
                self.spell_levels[family] = 2;
            }
        }
        for player in &mut self.players {
            if player.entity_index == local.entity_index { *player = local.clone(); }
        }
    }
}
