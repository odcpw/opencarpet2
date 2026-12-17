//! Campaign defensive spell state and source visits.
use crate::native_world::*;

impl CampaignSpellState {
    #[must_use]
    pub fn shield_state(&self) -> Option<ShieldState> {
        self.shield
    }

    pub(in crate::native_world) fn sync_shield_projection(&mut self) {
        let Some(shield) = self.shield else {
            return;
        };

        if let Some(holder) = self.pickup_mut(shield.holder_entity_index) {
            holder.action = shield.action;
            holder.active_value = shield.active_value;
            holder.activation_value = shield.activation_value.cast_unsigned();
            holder.record[44..46].copy_from_slice(&shield.parent_entity_index.to_le_bytes());
            holder.record[50..52].copy_from_slice(&shield.active_value.to_le_bytes());
            holder.record[52..54].copy_from_slice(&shield.activation_value.to_le_bytes());
            holder.record[58..60].copy_from_slice(&shield.countdown.to_le_bytes());
            holder.record[73] = shield.action;
        }

        let sync_parent = |entity: &mut EntitySnapshot| {
            if entity.index != shield.parent_entity_index {
                return;
            }
            entity.life = shield.parent_life;
            entity.mana = shield.parent_mana;
            entity.mana_regen = shield.parent_mana_regen;
            entity.control_flags = shield.parent_status_flags;
            entity.record[12..16].copy_from_slice(&shield.parent_life.to_le_bytes());
            entity.record[16..20].copy_from_slice(&shield.parent_status_flags.to_le_bytes());
            entity.record[140..144].copy_from_slice(&shield.parent_mana_regen.to_le_bytes());
            entity.record[148..152].copy_from_slice(&shield.parent_mana.to_le_bytes());
        };
        sync_parent(&mut self.player_entity);
        for entity in &mut self.player_entities {
            sync_parent(entity);
        }
        if shield.parent_entity_index == self.player_entity.index {
            self.player_mana = shield.parent_mana;
        }
    }

    pub(in crate::native_world) fn apply_shield_cleanup(&mut self) {
        let Some(shield) = self.shield else {
            return;
        };
        let queued_spell = self
            .pickup(shield.holder_entity_index)
            .map(|holder| {
                u16::from_le_bytes(
                    holder.record[48..50]
                        .try_into()
                        .expect("queued Shield SetSpell word extent"),
                )
            })
            .unwrap_or_default();
        if queued_spell != 0 {
            let tier = queued_spell.saturating_sub(1).min(2) as u8;
            if let Some(profile) = self.physical_spell_profile(6, tier, shield.parent_entity_index, None) {
                if let Some(holder) = self.pickup_mut(shield.holder_entity_index) {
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
                    holder.record[74] = tier.cast_signed().cast_unsigned();
                    holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
                    holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
                    holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
                }
                if let Some(shield) = self.shield.as_mut() {
                    shield.tier = tier;
                    shield.activation_value = profile.word_0x30.cast_signed();
                    shield.mana_cost = profile.max_mana;
                }
            } else if let Some(holder) = self.pickup_mut(shield.holder_entity_index) {
                holder.record[48..50].fill(0);
            }
        }
        if let Some(shield) = self.shield.as_mut() {
            shield.cleanup_requested = false;
        }
    }

    pub fn activate_shield(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let Some(shield) = self.shield.as_mut() else {
            return false;
        };
        let event_start = self.events.len();
        let activated = shield.activate(direction_mask, help_enabled, &mut self.events);
        self.capture_activation_effects(event_start);
        self.sync_shield_projection();
        activated
    }

    /// Submit one source damage mailbox entry for the active family-6 holder.
    /// The outer source pass consumes it at the holder's action-18 callback;
    /// attacker identity is retained for the typed event projection.
    pub fn submit_shield_damage(
        &mut self,
        target_entity_index: u16,
        damage: i32,
        attacker_entity_index: u16,
    ) -> bool {
        if damage <= 0 || attacker_entity_index == 0 {
            return false;
        }
        let Some(shield) = self.shield else {
            return false;
        };
        if shield.parent_entity_index != target_entity_index {
            return false;
        }
        if let Some(pending) = self
            .shield_damage_mailbox
            .as_mut()
            .filter(|pending| pending.target_entity_index == target_entity_index)
        {
            pending.damage = pending.damage.wrapping_add(damage);
            pending.attacker_entity_index = attacker_entity_index;
        } else {
            self.shield_damage_mailbox = Some(ShieldDamageMailbox {
                target_entity_index,
                damage,
                attacker_entity_index,
            });
        }
        true
    }

    /// Consume one source hit through the active family-6 Shield status
    /// branches (`sub_6A480`/`sub_68DE0` consumer projection).  The typed
    /// Shield state remains authoritative, then the holder and parent entity
    /// records are synchronized through the same production projection used
    /// by outer-turn expiry.  A missing Shield is a bounded no-op rather than
    /// a fallback to a neighboring spell family.
    pub fn absorb_shield_damage(&mut self, raw_damage: i32) -> Option<ShieldDamage> {
        let shield = self.shield.as_mut()?;
        let damage = shield.absorb_damage(raw_damage);
        self.sync_shield_projection();
        Some(damage)
    }

    pub(in crate::native_world) fn absorb_player_shield_damage(
        &mut self,
        target_entity_index: u16,
        raw_damage: i32,
        attacker_entity_index: u16,
    ) -> Option<ShieldDamage> {
        let shield = self.shield?;
        if shield.parent_entity_index != target_entity_index
            || raw_damage <= 0
            || shield.parent_status_flags
                & (crate::spell_activation::SHIELD_MANA_STATUS_BIT
                    | crate::spell_activation::SHIELD_INVULNERABLE_STATUS_BIT)
                == 0
        {
            return None;
        }
        let damage = self.shield.as_mut()?.absorb_damage(raw_damage);
        self.sync_shield_projection();
        self.emit_shared_spell_effect(SpellEvent::ShieldDamageApplied {
            target_entity_index,
            attacker_entity_index,
            damage,
        });
        Some(damage)
    }

    pub(in crate::native_world) fn consume_shield_damage_mailbox(
        &mut self,
        source_slot: u16,
    ) -> Option<ShieldDamage> {
        let shield = self
            .shield
            .filter(|shield| shield.holder_entity_index == source_slot)?;
        let mailbox = self
            .shield_damage_mailbox
            .filter(|mailbox| mailbox.target_entity_index == shield.parent_entity_index)?;
        self.shield_damage_mailbox = None;
        let damage = self.absorb_shield_damage(mailbox.damage)?;
        self.emit_shared_spell_effect(SpellEvent::ShieldDamageApplied {
            target_entity_index: mailbox.target_entity_index,
            attacker_entity_index: mailbox.attacker_entity_index,
            damage,
        });
        Some(damage)
    }

    pub(in crate::native_world) fn step_shield_source_slot(&mut self, source_slot: u16, parent_castle_mana: Option<i32>) {
        if self
            .shield
            .is_none_or(|shield| shield.holder_entity_index != source_slot)
        {
            return;
        }
        // The public ABI adapter retains its accepted holder-side consumer.
        // Automatic collision does not use this side mailbox; it writes the
        // player entity mailbox and is evaluated at the player source visit.
        let _ = self.consume_shield_damage_mailbox(source_slot);
        let castle_gate_passed = self.pickup(source_slot).is_some_and(|holder| {
            holder.mana_regen == 0
                || parent_castle_mana.is_some_and(|mana| mana >= holder.mana_regen)
        });
        if let Some(shield) = self.shield.as_mut() {
            let life_mode = crate::spell_activation::shield_tier_profile(shield.tier)
                .expect("validated Shield tier").life_mode;
            let _step: ShieldStep = shield.step(castle_gate_passed, life_mode);
        }
        self.sync_shield_projection();
        if self.shield.is_some_and(|shield| shield.cleanup_requested) {
            self.apply_shield_cleanup();
            self.sync_shield_projection();
        }
    }

    #[must_use]
    pub fn invisible_state(&self) -> Option<InvisibleState> {
        self.invisible
    }

    pub fn activate_invisible(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let Some(invisible) = self.invisible.as_mut() else {
            return false;
        };
        let event_start = self.events.len();
        let activated = invisible.activate(direction_mask, help_enabled, &mut self.events);
        self.capture_activation_effects(event_start);
        self.sync_invisible_projection();
        activated
    }

    pub(in crate::native_world) fn sync_invisible_projection(&mut self) {
        let Some(invisible) = self.invisible else {
            return;
        };

        if let Some(holder) = self.pickup_mut(invisible.holder_entity_index) {
            holder.action = invisible.action;
            holder.active_value = invisible.active_value;
            holder.activation_value = invisible.activation_value.cast_unsigned();
            holder.control_flags = (holder.control_flags & !INVISIBLE_STATUS_BIT)
                | (invisible.spell_status_flags & INVISIBLE_STATUS_BIT);
            holder.record[50..52].copy_from_slice(&invisible.active_value.to_le_bytes());
            holder.record[52..54].copy_from_slice(&invisible.activation_value.to_le_bytes());
            holder.record[58..60].copy_from_slice(&invisible.countdown.to_le_bytes());
            holder.record[16..20].copy_from_slice(&holder.control_flags.to_le_bytes());
            holder.record[73] = invisible.action;
        }

        let sync_parent = |entity: &mut EntitySnapshot| {
            if entity.index != invisible.parent_entity_index {
                return;
            }
            entity.life = invisible.parent_life;
            entity.mana = invisible.parent_mana;
            entity.mana_regen = invisible.parent_mana_regen;
            entity.control_flags = invisible.parent_status_flags;
            entity.record[12..16].copy_from_slice(&invisible.parent_life.to_le_bytes());
            entity.record[16..20].copy_from_slice(&invisible.parent_status_flags.to_le_bytes());
            entity.record[140..144].copy_from_slice(&invisible.parent_mana_regen.to_le_bytes());
            entity.record[148..152].copy_from_slice(&invisible.parent_mana.to_le_bytes());
        };
        sync_parent(&mut self.player_entity);
        for entity in &mut self.player_entities {
            sync_parent(entity);
        }
        if invisible.parent_entity_index == self.player_entity.index {
            self.player_mana = invisible.parent_mana;
        }
    }

    /// Find a generic command mutation that aliases one already-modeled typed
    /// lifecycle. The C ABI command context is local-only, so both holder and
    /// caster identities must agree before it can hand state back to a source
    /// lifecycle.
    fn matching_typed_spell_fire_holder(
        caster: SpellCasterState,
        holders: &[SpellActivationHolder],
        parent_entity_index: u16,
        holder_entity_index: u16,
        family: u8,
    ) -> Option<SpellActivationHolder> {
        if caster.entity_index != parent_entity_index {
            return None;
        }
        holders
            .iter()
            .copied()
            .find(|holder| holder.entity_index == holder_entity_index && holder.model == family)
    }

    /// Mirror the physical SetSpell payload, including cold menu assignments.
    /// An active assignment changes only the queued word, so reading the
    /// physical tier here preserves the running spell until cleanup.
    pub(in crate::native_world) fn sync_typed_spell_profile_from_holder(&mut self, holder_index: u16) {
        let Some(holder) = self.pickup(holder_index) else {
            return;
        };
        let Ok(tier @ 0..=2) = u8::try_from(holder.level_gate) else {
            return;
        };
        let family = holder.model;
        let activation_value = holder.activation_value.cast_signed();
        let mana_cost = holder.max_mana;
        let mana_regen_requirement = holder.mana_regen;
        match family {
            SHIELD_FAMILY => {
                if let Some(state) = self
                    .shield
                    .as_mut()
                    .filter(|state| state.holder_entity_index == holder_index)
                {
                    state.tier = tier;
                    state.activation_value = activation_value;
                    state.mana_cost = mana_cost;
                }
            }
            INVISIBLE_FAMILY => {
                if let Some(state) = self
                    .invisible
                    .as_mut()
                    .filter(|state| state.holder_entity_index == holder_index)
                {
                    state.tier = tier;
                    state.activation_value = activation_value;
                    state.mana_cost = mana_cost;
                    state.mana_regen_requirement = mana_regen_requirement;
                }
            }
            BEYOND_SIGHT_FAMILY => {
                if let Some(state) = self
                    .beyond_sight
                    .as_mut()
                    .filter(|state| state.holder_entity_index == holder_index)
                {
                    state.tier = tier;
                    state.activation_value = activation_value;
                    state.mana_cost = mana_cost;
                    state.mana_regen_requirement = mana_regen_requirement;
                }
            }
            _ => {}
        }
    }

    /// `sub_5F660` mutates the shared command holder after the typed source
    /// callback. Reconcile the matching family-6 alias so the next ordinary
    /// `sub_6A480` visit sees the same active state; remote holders never
    /// enter this local command mirror.
    pub(in crate::native_world) fn sync_shield_from_spell_fire(
        &mut self,
        caster: SpellCasterState,
        holders: &[SpellActivationHolder],
    ) {
        let Some(shield) = self.shield else {
            return;
        };
        let Some(holder) = Self::matching_typed_spell_fire_holder(
            caster,
            holders,
            shield.parent_entity_index,
            shield.holder_entity_index,
            SHIELD_FAMILY,
        ) else {
            return;
        };
        self.sync_typed_spell_profile_from_holder(holder.entity_index);
        let shield = self.shield.as_mut().expect("Shield state remains present");
        shield.active_value = holder.active_value;
        shield.activation_value = holder.activation_value.cast_signed();
        shield.parent_mana = caster.mana;
        shield.parent_status_flags = caster.control_flags;
        if holder.active_value != 0 {
            shield.action = SHIELD_ACTIVE_ACTION;
            shield.cleanup_requested = false;
        }
        self.sync_shield_projection();
    }

    /// `sub_5F660` mutates the shared command holder before the next
    /// family-11 source visit. Keep the existing typed lifecycle as the
    /// authority for that following `sub_6B1C0` pulse by reconciling only the
    /// matching local holder; remote player holders never enter this command
    /// mirror.
    pub(in crate::native_world) fn sync_invisible_from_spell_fire(
        &mut self,
        caster: SpellCasterState,
        holders: &[SpellActivationHolder],
    ) {
        let Some(invisible) = self.invisible else {
            return;
        };
        let Some(holder) = Self::matching_typed_spell_fire_holder(
            caster,
            holders,
            invisible.parent_entity_index,
            invisible.holder_entity_index,
            INVISIBLE_FAMILY,
        ) else {
            return;
        };

        self.sync_typed_spell_profile_from_holder(holder.entity_index);
        let invisible = self
            .invisible
            .as_mut()
            .expect("Invisible state remains present");
        invisible.active_value = holder.active_value;
        invisible.activation_value = holder.activation_value.cast_signed();
        invisible.parent_mana = caster.mana;
        invisible.parent_status_flags = caster.control_flags;
        if holder.active_value != 0 {
            invisible.action = INVISIBLE_ACTIVE_ACTION;
            invisible.cleanup_requested = false;
        }
        self.sync_invisible_projection();
    }

    pub(in crate::native_world) fn apply_invisible_cleanup(&mut self) {
        let Some(invisible) = self.invisible else {
            return;
        };
        let queued_spell = self
            .pickup(invisible.holder_entity_index)
            .map(|holder| {
                u16::from_le_bytes(
                    holder.record[48..50]
                        .try_into()
                        .expect("queued Invisible SetSpell word extent"),
                )
            })
            .unwrap_or_default();
        if queued_spell != 0 {
            let tier = queued_spell.saturating_sub(1).min(2) as u8;
            if let Some(profile) = self.physical_spell_profile(11, tier, invisible.parent_entity_index, None) {
                if let Some(holder) = self.pickup_mut(invisible.holder_entity_index) {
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
                    holder.record[74] = tier.cast_signed().cast_unsigned();
                    holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
                    holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
                    holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
                }
                if let Some(invisible) = self.invisible.as_mut() {
                    invisible.tier = tier;
                    invisible.activation_value = profile.word_0x30.cast_signed();
                    invisible.mana_cost = profile.max_mana;
                    invisible.mana_regen_requirement = profile.mana_regen;
                }
            } else if let Some(holder) = self.pickup_mut(invisible.holder_entity_index) {
                holder.record[48..50].fill(0);
            }
        }
        if let Some(invisible) = self.invisible.as_mut() {
            invisible.cleanup_requested = false;
        }
    }

    pub(in crate::native_world) fn step_invisible_source_slot(
        &mut self,
        source_slot: u16,
        parent_castle_mana: Option<i32>,
    ) {
        if self
            .invisible
            .is_none_or(|invisible| invisible.holder_entity_index != source_slot)
        {
            return;
        }
        if let Some((parent, step)) = self.invisible.as_mut().map(|invisible| {
            (
                invisible.parent_entity_index,
                invisible.step(parent_castle_mana),
            )
        }) {
            if let Some(write) = step.special_state_write {
                if write.clear_protection {
                    self.global_special_state.protection_ticks = 0;
                }
                self.global_special_state.visibility_mode = write.visibility_mode;
            }
            if step.experience_awarded != 0 {
                self.award_spell_experience(parent, 11, step.experience_awarded);
            }
        }
        self.sync_invisible_projection();
        if self
            .invisible
            .is_some_and(|invisible| invisible.cleanup_requested)
        {
            self.apply_invisible_cleanup();
            self.sync_invisible_projection();
        }
    }

    #[must_use]
    pub fn beyond_sight_state(&self) -> Option<BeyondSightState> {
        self.beyond_sight
    }

    pub(in crate::native_world) fn activate_current_beyond_sight(
        &mut self,
        mut state: BeyondSightState,
        parent: &mut EntitySnapshot,
        player: &PlayerSnapshot,
        direction_mask: u16,
        help_enabled: bool,
    ) -> bool {
        let mut caster = SpellCasterState {
            entity_index: parent.index,
            model: parent.model,
            mana: parent.mana,
            control_flags: parent.control_flags,
            player_color_index: player.player_color_index(),
            control_mode: player.visibility_mode,
        };
        let mut holder = SpellActivationHolder {
            entity_index: state.holder_entity_index,
            model: BEYOND_SIGHT_FAMILY,
            level_gate: state.tier.cast_signed(),
            active_value: state.active_value,
            activation_value: state.activation_value.cast_unsigned(),
            mana_cost: state.mana_cost,
            ..SpellActivationHolder::default()
        };
        self.events.clear();
        let accepted = crate::spell_activation::activate_spell(
            &mut caster, Some(&mut holder), direction_mask, help_enabled, &mut self.events,
        );
        state.active_value = holder.active_value;
        state.parent_mana = caster.mana;
        if accepted {
            state.action = BEYOND_SIGHT_ACTIVE_ACTION;
            state.cleanup_requested = false;
        }
        self.beyond_sight = Some(state);
        self.capture_activation_effects(0);
        self.sync_beyond_sight_projection();
        // sub_5F660/sub_5F7E0 publish direction and the pointer-action clear
        // on the actual parent, preserving its unrelated control bits.
        parent.set_control_flags(caster.control_flags);
        self.sync_player_entity_from_authority(parent);
        self.caster = caster;
        accepted
    }

    #[must_use]
    pub const fn beyond_sight_auxiliary(&self) -> PlayerEventAuxiliary {
        self.beyond_sight_auxiliary
    }

    /// Bind the latched player-input words to the same transient fields that
    /// `PlayerEvents_51BB0` writes before the source entity pass.
    pub fn set_beyond_sight_player_input(
        &mut self,
        entity_index: u16,
        next_entity: u16,
        entity_index2: u16,
    ) {
        self.beyond_sight_auxiliary.entity_index = entity_index;
        self.beyond_sight_auxiliary.next_entity = next_entity.cast_signed();
        self.beyond_sight_auxiliary.entity_index2 = entity_index2.cast_signed();
    }

    pub fn activate_beyond_sight(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let Some(beyond_sight) = self.beyond_sight.as_mut() else {
            return false;
        };
        let event_start = self.events.len();
        let activated = beyond_sight.activate(direction_mask, help_enabled, &mut self.events);
        self.capture_activation_effects(event_start);
        self.sync_beyond_sight_projection();
        activated
    }

    pub(in crate::native_world) fn sync_beyond_sight_projection(&mut self) {
        let Some(beyond_sight) = self.beyond_sight else {
            return;
        };

        if let Some(holder) = self.pickup_mut(beyond_sight.holder_entity_index) {
            holder.action = beyond_sight.action;
            holder.active_value = beyond_sight.active_value;
            holder.activation_value = beyond_sight.activation_value.cast_unsigned();
            holder.record[50..52].copy_from_slice(&beyond_sight.active_value.to_le_bytes());
            holder.record[52..54].copy_from_slice(&beyond_sight.activation_value.to_le_bytes());
            holder.record[58..60].copy_from_slice(&beyond_sight.countdown.to_le_bytes());
            holder.record[73] = beyond_sight.action;
        }

        let sync_parent = |entity: &mut EntitySnapshot| {
            if entity.index != beyond_sight.parent_entity_index {
                return;
            }
            entity.life = beyond_sight.parent_life;
            entity.mana = beyond_sight.parent_mana;
            entity.mana_regen = beyond_sight.parent_mana_regen;
            entity.record[12..16].copy_from_slice(&beyond_sight.parent_life.to_le_bytes());
            entity.record[140..144].copy_from_slice(&beyond_sight.parent_mana_regen.to_le_bytes());
            entity.record[148..152].copy_from_slice(&beyond_sight.parent_mana.to_le_bytes());
        };
        sync_parent(&mut self.player_entity);
        for entity in &mut self.player_entities {
            sync_parent(entity);
        }
        if beyond_sight.parent_entity_index == self.player_entity.index {
            self.player_mana = beyond_sight.parent_mana;
        }
    }

    /// Copy the post-upkeep entity-111 values into local typed parent caches
    /// without invoking their projection writers. The next source callback
    /// may legitimately consume the fresh mana/regen, while a projection
    /// here would replay the previous callback's stale cache over the player.
    pub(in crate::native_world) fn sync_typed_spell_parent_caches_from_player_entity(&mut self) {
        let parent_entity_index = self.player_entity.index;
        let parent_life = self.player_entity.life;
        let parent_mana = self.player_entity.mana;
        let parent_mana_regen = self.player_entity.mana_regen;
        let parent_status_flags = self.player_entity.control_flags;
        if let Some(shield) = self
            .shield
            .as_mut()
            .filter(|shield| shield.parent_entity_index == parent_entity_index)
        {
            shield.parent_life = parent_life;
            shield.parent_mana = parent_mana;
            shield.parent_mana_regen = parent_mana_regen;
            shield.parent_status_flags = parent_status_flags;
        }
        if let Some(invisible) = self
            .invisible
            .as_mut()
            .filter(|invisible| invisible.parent_entity_index == parent_entity_index)
        {
            invisible.parent_life = parent_life;
            invisible.parent_mana = parent_mana;
            invisible.parent_mana_regen = parent_mana_regen;
            invisible.parent_status_flags = parent_status_flags;
        }
        if let Some(beyond_sight) = self
            .beyond_sight
            .as_mut()
            .filter(|beyond_sight| beyond_sight.parent_entity_index == parent_entity_index)
        {
            beyond_sight.parent_life = parent_life;
            beyond_sight.parent_mana = parent_mana;
            beyond_sight.parent_mana_regen = parent_mana_regen;
        }
    }

    /// Reconcile the generic `sub_5F660` holder mutation with the modeled
    /// family-12 lifecycle before its following ordinary source pulse. The
    /// typed state remains the authority for the later pulse/effect path.
    pub(in crate::native_world) fn sync_beyond_sight_from_spell_fire(
        &mut self,
        caster: SpellCasterState,
        holders: &[SpellActivationHolder],
    ) {
        let Some(beyond_sight) = self.beyond_sight else {
            return;
        };
        let Some(holder) = Self::matching_typed_spell_fire_holder(
            caster,
            holders,
            beyond_sight.parent_entity_index,
            beyond_sight.holder_entity_index,
            BEYOND_SIGHT_FAMILY,
        ) else {
            return;
        };
        self.sync_typed_spell_profile_from_holder(holder.entity_index);
        let beyond_sight = self
            .beyond_sight
            .as_mut()
            .expect("Beyond Sight state remains present");
        beyond_sight.active_value = holder.active_value;
        beyond_sight.activation_value = holder.activation_value.cast_signed();
        beyond_sight.parent_mana = caster.mana;
        if holder.active_value != 0 {
            beyond_sight.action = BEYOND_SIGHT_ACTIVE_ACTION;
            beyond_sight.cleanup_requested = false;
        }
        self.sync_beyond_sight_projection();
    }

    fn apply_beyond_sight_cleanup(&mut self) {
        let Some(beyond_sight) = self.beyond_sight else {
            return;
        };
        let queued_spell = self
            .pickup(beyond_sight.holder_entity_index)
            .map(|holder| {
                u16::from_le_bytes(
                    holder.record[48..50]
                        .try_into()
                        .expect("queued Beyond Sight SetSpell word extent"),
                )
            })
            .unwrap_or_default();
        if queued_spell != 0 {
            let tier = queued_spell.saturating_sub(1).min(2) as u8;
            if let Some(profile) = self.physical_spell_profile(
                BEYOND_SIGHT_FAMILY,
                tier,
                beyond_sight.parent_entity_index,
                None,
            ) {
                if let Some(holder) = self.pickup_mut(beyond_sight.holder_entity_index) {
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
                    holder.record[74] = tier.cast_signed().cast_unsigned();
                    holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
                    holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
                    holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
                }
                if let Some(beyond_sight) = self.beyond_sight.as_mut() {
                    beyond_sight.tier = tier;
                    beyond_sight.activation_value = profile.word_0x30.cast_signed();
                    beyond_sight.mana_cost = profile.max_mana;
                    beyond_sight.mana_regen_requirement = profile.mana_regen;
                }
            } else if let Some(holder) = self.pickup_mut(beyond_sight.holder_entity_index) {
                holder.record[48..50].fill(0);
            }
        }
        if let Some(beyond_sight) = self.beyond_sight.as_mut() {
            beyond_sight.cleanup_requested = false;
        }
    }

    pub(in crate::native_world) fn step_beyond_sight_source_slot(&mut self, source_slot: u16, parent_castle_mana: Option<i32>) {
        if self
            .beyond_sight
            .is_none_or(|beyond_sight| beyond_sight.holder_entity_index != source_slot)
        {
            return;
        }
        let Some(mut beyond_sight) = self.beyond_sight.take() else {
            return;
        };
        if beyond_sight.holder_entity_index != source_slot {
            self.beyond_sight = Some(beyond_sight);
            return;
        }
        let parent_entity_index = beyond_sight.parent_entity_index;
        let experience_awarded = beyond_sight.award_experience_if_fresh_pulse();
        if experience_awarded != 0 {
            // `sub_6B310` orders sub_6D8B0 before sub_68D50. Publish the
            // owner row and threshold presentation before the predicate
            // can collapse a failed fresh pulse.
            self.award_beyond_sight_experience(parent_entity_index, experience_awarded);
        }
        let _step =
            beyond_sight.step_after_experience_award(parent_castle_mana, experience_awarded);
        self.beyond_sight = Some(beyond_sight);
        // `sub_6B310` ends after its own predicate/charge/countdown and
        // never dispatches the separate class-10/model-74/action-72
        // machinery.
        self.sync_beyond_sight_projection();
        if self
            .beyond_sight
            .is_some_and(|beyond_sight| beyond_sight.cleanup_requested)
        {
            self.apply_beyond_sight_cleanup();
            self.sync_beyond_sight_projection();
        }
    }
}
