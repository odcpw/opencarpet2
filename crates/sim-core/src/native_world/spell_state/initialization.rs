//! Campaign spell state initialization and revival.
use crate::native_world::*;

impl CampaignSpellState {
    /// sub_32CF0's signed third-tier/512 amount, narrowed through the source
    /// sub_6D8B0 signed-word argument before adding to runtime experience.
    pub(crate) fn source_reward_experience_increment(family: u8) -> Option<i32> {
        let threshold = SPELL_TIER_THRESHOLDS.get(usize::from(family))?[2];
        let sign = threshold >> 31;
        let amount = threshold.wrapping_sub(sign << 9).wrapping_add(sign) >> 9;
        Some(i32::from(amount as i16))
    }

    #[cfg(test)]
    pub(crate) fn source_spell_tier_thresholds_for_test(family: usize) -> Option<[i32; 3]> {
        SPELL_TIER_THRESHOLDS.get(family).copied()
    }

    /// Apply sub_5F890 to the current record named by the owner's SpellEnabled[2].
    /// The source writes this fixed address even after reclaim or replacement;
    /// parent, family and generation checks would change its failure behavior.
    pub(in crate::native_world) fn apply_castle_holder_source_update(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        players: &[PlayerSnapshot],
        _rivals: &creatures::rival_wizards::RivalWizardRoster,
        fire: Option<&mut crate::SpellFireContext>,
        owner: u16,
        busy: bool,
    ) -> std::result::Result<Option<u16>, String> {
        self.apply_castle_holder_record_update(
            &mut arena.objects, &mut arena.entities, players, fire, owner, busy,
        )
    }

    pub(in crate::native_world) fn apply_castle_holder_record_update(
        &mut self,
        economy: &mut WorldObjectState,
        entities: &mut [EntitySnapshot],
        players: &[PlayerSnapshot],
        fire: Option<&mut crate::SpellFireContext>,
        owner: u16,
        busy: bool,
    ) -> std::result::Result<Option<u16>, String> {
        let Some(player) = players.iter().find(|player| player.entity_index == owner) else {
            return Ok(None);
        };
        let holder_slot = player.enabled_spell_holders[usize::from(CASTLE_SPELL_FAMILY)];
        if holder_slot == 0 {
            return Ok(None);
        }
        let raw = entities.get(usize::from(holder_slot))
            .ok_or_else(|| format!("Castle holder relation {holder_slot} is outside the source arena"))?;
        let kind = economy.live_arena_kind(holder_slot);
        let current_selector = economy.live_arena_cursor_row(holder_slot)
            .and_then(|row| economy.live_arena_class_action(holder_slot, row.kind))
            .unwrap_or((raw.class, raw.action));
        let mut current_pickup = self.pickup(holder_slot).filter(|holder|
            current_selector == (holder.class, holder.action) && holder.class == 15
        ).cloned();
        let activation = current_pickup.as_ref().map(|holder| holder.activation_value)
            .or_else(|| (kind == Some(ArenaObjectKind::CastleRoot))
                .then(|| economy.castle_at(holder_slot).map(|root| root.source_word_30))
                .flatten())
            .unwrap_or_else(|| raw.source_word_30());
        let active_value = if busy { activation.wrapping_sub(1).cast_signed() } else { 0 };
        let raw = &mut entities[usize::from(holder_slot)];
        raw.active_value = active_value;
        raw.record[50..52].copy_from_slice(&active_value.to_le_bytes());
        if kind == Some(ArenaObjectKind::CastleRoot)
            && let Some(root) = economy.castle_at_mut(holder_slot)
        {
            root.source_word_2e = active_value.cast_unsigned();
            root.build_state = u8::try_from(active_value.cast_unsigned()).unwrap_or(u8::MAX);
        }
        if matches!(kind, Some(ArenaObjectKind::CastleChild
            | ArenaObjectKind::CastleController | ArenaObjectKind::CastleDefender
            | ArenaObjectKind::CastleAuxiliary))
            && let Some(child) = economy.castle_children.iter_mut()
                .find(|child| child.active && child.source_entity_index == holder_slot)
        {
            child.source_word_2e = active_value;
        }
        if let Some(holder) = current_pickup.as_mut() {
            holder.active_value = active_value;
            holder.record[50..52].copy_from_slice(&active_value.to_le_bytes());
            self.sync_pickup_from_authority(holder);
            if let Some(fire) = fire
                && let Some(projected) = fire.holders.iter_mut()
                    .find(|projected| projected.entity_index == holder_slot)
            {
                projected.active_value = active_value;
            }
        }
        // Source's clear branch calls6D880 on its caller, not this addressed
        // holder. Its queued tier stays pending for the holder's own zero-W visit.
        Ok(Some(holder_slot))
    }

    #[must_use]
    pub(crate) const fn mission_rewards(&self) -> crate::campaign::rewards::MissionRewards {
        self.mission_rewards
    }

    pub(crate) fn set_mission_rewards(&mut self, policy: crate::campaign::rewards::MissionRewards) {
        self.mission_rewards = policy;
    }

    pub(in crate::native_world) fn acquisition_from_source(
        source: &EntitySnapshot,
        player: &PlayerSnapshot,
    ) -> SpellHolderAcquisitionState {
        let family_index = usize::from(source.model);
        let mut state = SpellHolderAcquisitionState::new(
            source.model,
            source.index,
            player.entity_index,
            source.action,
            player.family_selected_tiers[family_index],
        );
        state.holder_relation = player.enabled_spell_holders[family_index];
        state.eligibility = player.spell_hand_eligibility[family_index];
        state.learned = player.acquired_spell_flags[family_index];
        state.left_spell_slot = player.left_spell_slot_raw;
        state.right_spell_slot = player.right_spell_slot_raw;
        state.left_subspell_index = player.left_subspell_index;
        state.right_subspell_index = player.right_subspell_index;
        state.subspell_index = source.subspell_index;
        state.word_0x30 = source.source_spell_word_30();
        state.byte_0x3b = source.byte_3b;
        state.byte_0x3c = source.byte_3c;
        state.font_type_index = source.font_type_index;
        state.mana_regen = source.mana_regen;
        state.max_mana = source.max_mana;
        state.mana = source.mana;
        state.source_life = source.life;
        state.source_draw_enabled = source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
        state.return_side = source.source_word_4a();
        state
    }

    pub(in crate::native_world) fn register_starting_acquisition(&mut self, source: &EntitySnapshot, player: &PlayerSnapshot) {
        self.bind_cold_holder_lifecycle(source, player);
        if self
            .acquisitions
            .iter()
            .any(|state| state.family == source.model)
        {
            return;
        }
        // A carried or direct-start holder can become an ordinary pickup on
        // death even when this mission has no authored pickup for its family.
        // Preserve an existing reset source (notably Speed slot 75).
        let mut acquisitions = std::mem::take(&mut self.acquisitions).into_vec();
        acquisitions.push(Self::acquisition_from_source(source, player));
        self.acquisitions = acquisitions.into_boxed_slice();
    }

    /// A direct-start rival holder can later return to ordinary acquisition.
    /// Register that real source's lifecycle without selecting its owner as
    /// the local player or manufacturing an authored pickup identity.
    pub(in crate::native_world) fn prepare_source_acquisition(&mut self, source_slot: u16) -> Result<()> {
        let source = self.pickup(source_slot).cloned().ok_or_else(|| {
            NativeWorldError::new(format!("acquisition source {source_slot} is absent"))
        })?;
        if source.class != 15 || source.model >= 26 {
            return Err(NativeWorldError::new(format!(
                "source {source_slot} is not a spell pickup"
            )));
        }
        if self
            .acquisitions
            .iter()
            .any(|state| state.family == source.model)
        {
            return Ok(());
        }
        if ![
            PhysicalSpellActionRole::OrdinaryPickup,
            PhysicalSpellActionRole::PersistentPickup,
        ]
        .into_iter()
        .any(|role| physical_spell_action(source.model, role) == Some(source.action))
        {
            return Err(NativeWorldError::new(format!(
                "source {source_slot} is not an ordinary or persistent spell pickup"
            )));
        }
        let owner = self
            .players
            .iter()
            .find(|player| player.entity_index == source.source_spell_parent_entity_index())
            .unwrap_or(&self.local_player);
        let state = Self::acquisition_from_source(&source, owner);
        let mut rows = std::mem::take(&mut self.acquisitions).into_vec();
        rows.push(state);
        self.acquisitions = rows.into_boxed_slice();
        Ok(())
    }

    /// Starting/carry holders never visit sub_68FF0, but their active callbacks
    /// need the same cold lifecycle that ordinary acquisition installs.
    pub(crate) fn bind_cold_holder_lifecycle(
        &mut self,
        source: &EntitySnapshot,
        player: &PlayerSnapshot,
    ) {
        if player.entity_index != self.player_entity.index {
            return;
        }
        let parent = &self.player_entity;
        let tier = source.level_gate.cast_unsigned();
        match source.model {
            6 => {
                let mut state = ShieldState::new(
                    tier,
                    source.index,
                    player.entity_index,
                    parent.mana,
                    parent.life,
                )
                .expect("validated starting Shield tier");
                state.parent_mana_regen = parent.mana_regen;
                state.parent_status_flags = parent.control_flags;
                self.shield = Some(state);
            }
            11 => {
                let mut state = InvisibleState::new(
                    tier,
                    source.index,
                    player.entity_index,
                    parent.mana,
                    parent.life,
                )
                .expect("validated starting Invisible tier");
                state.parent_mana_regen = parent.mana_regen;
                state.parent_status_flags = parent.control_flags;
                self.invisible = Some(state);
            }
            12 => {
                let mut state = BeyondSightState::new(
                    tier,
                    source.index,
                    player.entity_index,
                    parent.mana,
                    parent.life,
                )
                .expect("validated starting Beyond Sight tier");
                state.parent_mana_regen = parent.mana_regen;
                Self::copy_beyond_sight_holder(&mut state, source);
                self.beyond_sight = Some(state);
            }
            _ => {}
        }
    }

    /// Bind the lifecycle to the physical holder's current payload. An active
    /// SetSpell may have queued a different tier, so the physical tier remains
    /// authoritative until cleanup applies that queue.
    pub(in crate::native_world) fn copy_beyond_sight_holder(state: &mut BeyondSightState, holder: &EntitySnapshot) {
        let Ok(tier @ 0..=2) = u8::try_from(holder.level_gate) else {
            return;
        };
        state.tier = tier;
        state.active_value = i16::from_le_bytes([holder.record[50], holder.record[51]]);
        state.activation_value = holder.activation_value.cast_signed();
        state.mana_cost = holder.max_mana;
        state.mana_regen_requirement = holder.mana_regen;
        state.countdown = i16::from_le_bytes([holder.record[58], holder.record[59]]);
    }

    #[cfg(test)]
    pub(crate) fn player_life_regen_for_test(&self) -> i32 {
        self.player_life_regen
    }

    #[cfg(test)]
    pub(crate) fn set_local_player_mana_for_test(&mut self, mana: i32) {
        self.player_mana = mana;
        self.caster.mana = mana;
        self.player_entity.mana = mana;
        self.player_entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
        for entity in &mut self.player_entities {
            if entity.index == self.player_entity.index {
                entity.mana = mana;
                entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
            }
        }
        if let Some(state) = self.beyond_sight.as_mut() {
            state.parent_mana = mana;
        }
    }

    /// Rehydrate the source class-15/player carriers selected by a campaign
    /// descriptor. Missing holder relations remain source nulls (index zero);
    /// no fixed Level-2 slot, allocator, presentation row or RNG draw is used.
    pub(in crate::native_world) fn from_campaign_parts(
        entities: &[EntitySnapshot],
        players: &[PlayerSnapshot],
        runtime: &RuntimeSnapshot,
        map_type: MapType,
    ) -> Result<Self> {
        let local_player = players
            .get(usize::from(runtime.local_player_slot))
            .ok_or_else(|| NativeWorldError::new("campaign local player row is absent"))?
            .clone();
        let player_entity = entities
            .get(usize::from(local_player.entity_index))
            .filter(|row| row.active && row.class == 3)
            .ok_or_else(|| NativeWorldError::new("campaign local player entity is absent"))?
            .clone();
        let player_entities = players
            .iter()
            .take(usize::from(runtime.player_count))
            .map(|player| {
                entities
                    .get(usize::from(player.entity_index))
                    .filter(|row| row.active)
                    .cloned()
                    .ok_or_else(|| {
                        NativeWorldError::new(format!(
                            "campaign player entity {} is absent",
                            player.entity_index
                        ))
                    })
            })
            .collect::<Result<Vec<_>>>()?
            .into_boxed_slice();
        let class15 = entities
            .iter()
            .filter(|row| row.active && row.class == 15)
            .cloned()
            .collect::<Vec<_>>();
        let pickups = class15
            .iter()
            .filter(|row| {
                matches!(
                    row.action,
                    10 | 11
                        | 13
                        | 14
                        | 16
                        | 17
                        | 19
                        | 20
                        | 25
                        | 26
                        | 28
                        | 29
                        | 31
                        | 32
                        | 34
                        | 35
                        | 37
                        | 38
                        | 76
                        | 77
                )
            })
            .cloned()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let holders = class15
            .iter()
            .filter(|row| {
                !matches!(
                    row.action,
                    10 | 11
                        | 13
                        | 14
                        | 16
                        | 17
                        | 19
                        | 20
                        | 25
                        | 26
                        | 28
                        | 29
                        | 31
                        | 32
                        | 34
                        | 35
                        | 37
                        | 38
                        | 76
                        | 77
                )
            })
            .cloned()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let to_holder = |row: &EntitySnapshot| SpellActivationHolder {
            entity_index: row.index,
            model: row.model,
            level_gate: row.level_gate,
            active_value: row.active_value,
            activation_value: row.activation_value,
            mana_cost: row.mana_cost,
            action_marker: row.action_marker,
        };
        let null_holder = |family: u8| SpellActivationHolder {
            entity_index: local_player.enabled_spell_holders[usize::from(family)],
            model: family,
            level_gate: 0,
            active_value: 0,
            activation_value: 0,
            mana_cost: 0,
            action_marker: 0,
        };
        let family_holder = |family: u8| {
            holders
                .iter()
                .find(|row| row.model == family)
                .map_or_else(|| null_holder(family), to_holder)
        };
        let acquisitions = pickups
            .iter()
            .chain(holders.iter().filter(|source| {
                matches!(source.model, 3 | 4 | 6 | 7 | 9 | 11..=24)
                    && source.source_spell_parent_entity_index() == local_player.entity_index
                    && !pickups.iter().any(|pickup| pickup.model == source.model)
            }))
            .map(|source| {
                let family = source.model;
                let family_index = usize::from(family);
                let mut state = SpellHolderAcquisitionState::new(
                    family,
                    source.index,
                    player_entity.index,
                    source.action,
                    local_player.family_selected_tiers[family_index],
                );
                state.holder_relation = local_player.enabled_spell_holders[family_index];
                state.eligibility = local_player.spell_hand_eligibility[family_index];
                state.learned = local_player.acquired_spell_flags[family_index];
                state.left_spell_slot = local_player.left_spell_slot_raw;
                state.right_spell_slot = local_player.right_spell_slot_raw;
                state.left_subspell_index = local_player.left_subspell_index;
                state.right_subspell_index = local_player.right_subspell_index;
                state.subspell_index = source.subspell_index;
                state.word_0x30 = source.source_spell_word_30();
                state.byte_0x3b = source.byte_3b;
                state.byte_0x3c = source.byte_3c;
                state.font_type_index = source.font_type_index;
                state.mana_regen = source.mana_regen;
                state.max_mana = source.max_mana;
                state.mana = source.mana;
                state.source_life = source.life;
                state.source_draw_enabled = source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
                state.return_side = source.source_word_4a();
                state
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let fireball = family_holder(FIREBALL_SPELL_FAMILY);
        let possession = family_holder(POSSESSION_SPELL_FAMILY);
        let speed = family_holder(SPEED_SPELL_FAMILY);
        let caster = SpellCasterState {
            entity_index: player_entity.index,
            model: player_entity.model,
            mana: player_entity.mana,
            control_flags: player_entity.control_flags,
            player_color_index: local_player.player_color_index(),
            control_mode: 0,
        };
        Ok(Self {
            mission_rewards: crate::campaign::rewards::MissionRewards::Enabled,
            progression_map_type: map_type,
            pickups,
            dynamic_pickups: Vec::new(),
            authored_pickup_slots: BTreeMap::new(),
            holders,
            player_mana: player_entity.mana,
            player_life_regen: 0,
            player_life_regen_cooldown: 0,
            player_hit_effect_cooldown: 0,
            player_entity: player_entity.clone(),
            players: players.to_vec().into_boxed_slice(),
            player_entities,
            local_player: local_player.clone(),
            speed_pickup_state: SpeedPickupState::default(),
            caster,
            fireball,
            possession,
            speed,
            shield: None,
            invisible: None,
            global_special_state: GlobalSpecialState::default(),
            beyond_sight: None,
            shield_damage_mailbox: None,
            beyond_sight_auxiliary: PlayerEventAuxiliary {
                entity_index: player_entity.index,
                ..PlayerEventAuxiliary::default()
            },
            acquisitions,
            free_spell_usage: false,
            debug_free_casting: false,
            local_fireball_mana_cost_override: None,
            published_spell_prices: Default::default(),
            published_spell_powers: Default::default(),
            persistent_spell_experience: local_player.persistent_spell_experience,
            spell_experience: local_player.runtime_spell_experience,
            spell_levels: local_player.spell_unlocked_levels,
            persistent_acquisitions: BTreeMap::new(),
            player_entity_sha256: sha256_hex(player_entity.record_bytes()),
            events: Vec::new(),
            pickup_events: Vec::new(),
            pending_effects: Vec::new(),
            pending_audio_cues: BTreeMap::new(),
            participant_spells: Default::default(),
        })
    }

    pub(in crate::native_world) fn from_parts_with_starting_spells(
        terrain: SessionTerrain,
        entities: &[EntitySnapshot],
        players: &[PlayerSnapshot],
        presentation: &PresentationSelectors,
        starting_spells: Option<(&mut WorldObjectState, &MissionWizardMapSettings)>,
    ) -> Result<Self> {
        const PARAMETER_60: [u8; ENTITY_PARAMETER_BYTES] = [
            1, 0, 22, 0, 5, 0, 22, 0, 5, 0, 0, 7, 0, 0, 252, 255, 0, 1, 0, 2, 255, 255, 255, 255,
            0, 9, 40, 0, 0, 16, 0, 2, 0, 0,
        ];
        const PARTICLE_77: ParticleParameter = ParticleParameter {
            base_tmap: 59,
            word_2: 8492,
            word_4: 42,
            speed: 184,
            rotation_speed: 150,
            byte_10: 0,
            byte_11: -1,
            render_mode: 1,
            byte_13: 0,
        };
        if presentation.entity_parameters.get(60) != Some(&PARAMETER_60)
            || presentation.particles.get(77) != Some(&PARTICLE_77)
            || presentation.level_sprite_selectors.get(59) != Some(&255)
        {
            return Err(NativeWorldError::new(
                "Level 2 shared spell parameter or presentation row changed",
            ));
        }
        let mut rows = Vec::with_capacity(4);
        for (ordinal, slot) in LEVEL2_SHARED_SPELL_PICKUP_SLOTS
            .into_iter()
            .chain(LEVEL2_SHARED_SPELL_HOLDER_SLOTS)
            .enumerate()
        {
            let entity = entities.get(usize::from(slot)).ok_or_else(|| {
                NativeWorldError::new(format!("missing Level 2 shared spell slot {slot}"))
            })?;
            let expected = if ordinal < 2 {
                (
                    15,
                    if slot == 38 { 12 } else { 3 },
                    if slot == 38 { 37 } else { 10 },
                    0x4,
                    (0, 0),
                )
            } else if slot == 113 {
                (15, 0, 0, 0x5, (112, 114))
            } else {
                (15, 1, 3, 0x5, (113, 0))
            };
            if !entity.active
                || (
                    entity.class,
                    entity.model,
                    entity.action,
                    entity.control_flags,
                    (entity.old_map_entity(), entity.next_entity()),
                ) != expected
                || entity.particle_parameter_index != Some(77)
                || entity.parameter_relation != Some(59)
                || sha256_hex(entity.record_bytes()) != LEVEL2_SHARED_SPELL_ENTITY_SHA256[ordinal]
            {
                return Err(NativeWorldError::new(format!(
                    "Level 2 shared spell census row {slot} changed"
                )));
            }
            rows.push(entity.clone());
        }
        let local_player = players
            .first()
            .ok_or_else(|| NativeWorldError::new("Level 2 shared spell local player is absent"))?;
        let baseline_local_player = local_player.clone();
        let player_entity = entities
            .get(usize::from(local_player.entity_index))
            .ok_or_else(|| NativeWorldError::new("Level 2 shared spell player entity is absent"))?;
        if !player_entity.active
            || player_entity.class != 3
            || player_entity.model != 0
            || sha256_hex(player_entity.record_bytes()) != LEVEL2_SHARED_SPELL_PLAYER_ENTITY_SHA256
        {
            return Err(NativeWorldError::new(
                "Level 2 shared spell player entity changed",
            ));
        }
        let player_entities = players
            .iter()
            .map(|player| {
                entities
                    .get(usize::from(player.entity_index))
                    .cloned()
                    .ok_or_else(|| {
                        NativeWorldError::new(format!(
                            "Level 2 spell player entity {} is absent",
                            player.entity_index
                        ))
                    })
            })
            .collect::<Result<Vec<_>>>()?
            .into_boxed_slice();
        let pickups = rows[..2].to_vec().into_boxed_slice();
        let holders = rows[2..].to_vec().into_boxed_slice();
        let caster = SpellCasterState {
            entity_index: local_player.entity_index,
            model: player_entity.model,
            mana: player_entity.mana,
            control_flags: player_entity.control_flags,
            player_color_index: 0,
            control_mode: 0,
        };
        let spell_holder = |entity: &EntitySnapshot| SpellActivationHolder {
            entity_index: entity.index,
            model: entity.model,
            level_gate: entity.level_gate,
            active_value: entity.active_value,
            activation_value: entity.activation_value,
            mana_cost: entity.mana_cost,
            action_marker: entity.action_marker,
        };
        let fireball = spell_holder(&holders[0]);
        let possession = spell_holder(&holders[1]);
        let speed = SpellActivationHolder {
            entity_index: 75,
            model: SPEED_SPELL_FAMILY,
            level_gate: 0,
            active_value: 0,
            activation_value: SPEED_SPELL_ACTIVATION_TICKS,
            mana_cost: SPEED_SPELL_MANA_COST,
            action_marker: 0,
        };
        let acquisitions = LEVEL2_GENERIC_SPELL_PICKUPS
            .into_iter()
            .chain(std::iter::once((SPEED_SPELL_FAMILY, 75, 10)))
            .map(|(family, source_slot, source_action)| {
                let family_index = usize::from(family);
                let mut state = SpellHolderAcquisitionState::new(
                    family,
                    source_slot,
                    player_entity.index,
                    source_action,
                    local_player.family_selected_tiers[family_index],
                );
                state.holder_relation = local_player.enabled_spell_holders[family_index];
                state.eligibility = local_player.spell_hand_eligibility[family_index];
                state.learned = local_player.acquired_spell_flags[family_index];
                state.left_spell_slot = local_player.left_spell_slot_raw;
                state.right_spell_slot = local_player.right_spell_slot_raw;
                state.left_subspell_index = local_player.left_subspell_index;
                state.right_subspell_index = local_player.right_subspell_index;
                if let Some(source) = entities.get(usize::from(source_slot)) {
                    state.subspell_index = source.subspell_index;
                    state.word_0x30 = source.source_spell_word_30();
                    state.byte_0x3b = source.byte_3b;
                    state.byte_0x3c = source.byte_3c;
                    state.font_type_index = source.font_type_index;
                    state.mana_regen = source.mana_regen;
                    state.max_mana = source.max_mana;
                    state.mana = source.mana;
                    state.source_life = source.life;
                    state.source_draw_enabled =
                        source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
                    state.return_side = source.source_word_4a();
                }
                state
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let mut session = Self {
            mission_rewards: crate::campaign::rewards::MissionRewards::Enabled,
            progression_map_type: terrain.map_type(),
            pickups,

            dynamic_pickups: Vec::new(),

            authored_pickup_slots: BTreeMap::new(),

            holders,

            player_mana: player_entity.mana,

            player_life_regen: 0,
            player_life_regen_cooldown: 0,
            player_hit_effect_cooldown: 0,

            player_entity: player_entity.clone(),

            players: players.to_vec().into_boxed_slice(),

            player_entities,

            local_player: baseline_local_player,

            speed_pickup_state: SpeedPickupState::default(),

            caster,

            fireball,

            possession,

            speed,

            shield: None,

            invisible: None,
            global_special_state: GlobalSpecialState::default(),

            beyond_sight: None,

            shield_damage_mailbox: None,

            beyond_sight_auxiliary: PlayerEventAuxiliary {
                entity_index: player_entity.index,
                ..PlayerEventAuxiliary::default()
            },

            acquisitions,

            free_spell_usage: false,
            debug_free_casting: false,

            local_fireball_mana_cost_override: None,
            published_spell_prices: Default::default(),
            published_spell_powers: Default::default(),

            persistent_spell_experience: local_player.persistent_spell_experience,

            spell_experience: local_player.runtime_spell_experience,

            spell_levels: local_player.spell_unlocked_levels,

            persistent_acquisitions: BTreeMap::new(),
            player_entity_sha256: LEVEL2_SHARED_SPELL_PLAYER_ENTITY_SHA256.to_owned(),
            events: Vec::new(),
            pickup_events: Vec::new(),
            pending_effects: Vec::new(),
            pending_audio_cues: BTreeMap::new(),
            participant_spells: Default::default(),
        };
        if let Some((economy, wizard)) = starting_spells {
            session.materialize_direct_starting_spells(economy, wizard)?;
        }
        Ok(session)
    }

    fn materialize_direct_starting_spells(
        &mut self,
        economy: &mut WorldObjectState,
        wizard: &MissionWizardMapSettings,
    ) -> Result<()> {
        // The direct-entry branch may seed map gifts; ordinary continuation
        // supplies retained ownership instead. Both then run the same source
        // reset/holder constructor, including allocation-null behavior.
        let learned = (0..PLAYER_SPELL_COUNT)
            .filter(|family| {
                self.local_player.spell_enabled_flags[*family] != 0
                    || (wizard.starting_spells[*family] != 0 && wizard.blocked_spells[*family] == 0)
            })
            .map(|family| family as u8)
            .collect::<Vec<_>>();
        self.materialize_continuation_spell_entry(economy, &learned, &wizard.blocked_spells, false)
    }

    pub(crate) fn materialize_carried_spell_families(
        &mut self,
        economy: &mut WorldObjectState,
        families: &[(u8, u8)],
    ) -> Result<()> {
        let economy_before = economy.clone();
        let player_entity_index = self.player_entity.index;
        let local_player_index = self
            .players
            .iter()
            .position(|player| player.entity_index == player_entity_index)
            .ok_or_else(|| NativeWorldError::new("Level 2 local player row is absent"))?;
        let mut rows = Vec::new();
        for &(family, tier) in families {
            let index = usize::from(family);
            if index >= PLAYER_SPELL_COUNT || rows.iter().any(|(seen, _, _)| *seen == family) {
                *economy = economy_before;
                return Err(NativeWorldError::new(format!(
                    "carried spell family {family} is duplicated or out of range"
                )));
            }
            let tier = tier.min(2);
            let stage = Self::castle_stage_for_owner(economy, player_entity_index);
            let Some(profile) =
                self.physical_spell_profile(family, tier, player_entity_index, stage)
            else {
                *economy = economy_before;
                return Err(NativeWorldError::new(format!(
                    "Level 2 direct starting family {family} has no bounded source profile"
                )));
            };
            let Some(source) =
                economy.allocate_starting_spell_holder(family, self.player_entity.position)
            else {
                continue;
            };
            let holder = Self::starting_spell_holder(source, player_entity_index, tier, profile);
            rows.push((family, tier, holder));
        }

        for (_, _, holder) in &mut rows {
            let source_entity_index = holder.index;
            let old_map_entity = economy.map_chains.old_map_entity(source_entity_index);
            let next_entity = economy.map_chains.next_entity(source_entity_index);
            holder.record[26..28].copy_from_slice(&old_map_entity.to_le_bytes());
            holder.record[28..30].copy_from_slice(&next_entity.to_le_bytes());
        }

        let mut player = self.players[local_player_index].clone();
        let mut left = player.left_spell_slot_raw;
        let mut right = player.right_spell_slot_raw;
        for (family, tier, holder) in &rows {
            let index = usize::from(*family);
            player.enabled_spell_holders[index] = holder.index;
            player.acquired_spell_flags[index] = 1;
            player.family_selected_tiers[index] = tier.cast_signed();
            player.spell_unlocked_levels[index] =
                player.spell_unlocked_levels[index].max(tier.cast_signed());
            player.record[268 + index * 2..270 + index * 2]
                .copy_from_slice(&holder.index.to_le_bytes());
            player.record[476 + index] = 1;
            player.record[528 + index] = *tier;
            player.record[502 + index] = player.spell_unlocked_levels[index].cast_unsigned();
            if left == -1 {
                left = i16::from(*family);
                player.left_subspell_index = 0;
            } else if right == -1 {
                right = i16::from(*family);
                player.right_subspell_index = 0;
            }
        }
        player.left_spell_slot_raw = left;
        player.right_spell_slot_raw = right;
        player.left_spell_slot = u8::try_from(left.max(0)).expect("starting left spell fits");
        player.right_spell_slot = u8::try_from(right.max(0)).expect("starting right spell fits");
        player.record[554..556].copy_from_slice(&left.to_le_bytes());
        player.record[556..558].copy_from_slice(&right.to_le_bytes());
        player.record[558] = player.left_subspell_index.cast_unsigned();
        player.record[559] = player.right_subspell_index.cast_unsigned();

        for (_, _, holder) in &rows {
            self.register_starting_acquisition(holder, &player);
        }
        self.dynamic_pickups
            .extend(rows.into_iter().map(|(_, _, holder)| holder));
        self.players[local_player_index] = player.clone();
        self.local_player = player;
        for family in 0..PLAYER_SPELL_COUNT {
            self.spell_levels[family] =
                self.spell_levels[family].max(self.local_player.family_selected_tiers[family]);
        }
        Ok(())
    }

    /// The shared AddSpell constructor used by campaign carry and sub_5CF40.
    /// Start from NewEvent and the allocated slot's RNG, never a dropped
    /// holder's live cooldown, damage or lifecycle state.
    pub(in crate::native_world) fn starting_spell_holder(
        source: StartingSpellHolderSource,
        player_entity_index: u16,
        tier: u8,
        profile: SpellTierProfile,
    ) -> EntitySnapshot {
        let mut holder = cave_features::new_event(
            source.source_entity_index,
            source.entity_rng,
            source.position,
        );
        holder.index = source.source_entity_index;
        holder.source_id = source.source_entity_index;
        holder.authority = EntityAuthority::SpellActivationLive;
        holder.active = source.active;
        holder.max_life = 0;
        holder.life = 0;
        holder.class = 15;
        holder.model = source.family;
        holder.control_flags = 5;
        holder.entity_rng = source.entity_rng;
        holder.action = source.action;
        holder.action_marker = 0;
        holder.level_gate = tier.cast_signed();
        holder.position = source.position;
        holder.yaw = 75;
        holder.pitch = 768;
        holder.fov = 1280;
        holder.phase = source.phase;
        holder.subspell_index = profile.subspell_index;
        holder.byte_3b = profile.byte_0x3b;
        holder.byte_3c = 0;
        holder.font_type_index = 0;
        holder.active_value = 0;
        holder.activation_value = profile.word_0x30;
        holder.mana_regen = profile.mana_regen;
        holder.max_mana = profile.max_mana;
        holder.mana_cost = profile.max_mana;
        holder.mana = profile.mana;
        holder.particle_parameter_index = Some(77);
        holder.parameter_relation = Some(59);
        holder.next_relation = None;
        holder.special_relation = EntitySpecialRelation::GlobalSpecialState;
        holder.record[0..2].copy_from_slice(&source.source_entity_index.to_le_bytes());
        holder.record[2] = u8::from(source.active);
        holder.record[4..8].fill(0);
        holder.record[8..16].fill(0);
        holder.record[16..20].copy_from_slice(&holder.control_flags.to_le_bytes());
        holder.record[24..26].copy_from_slice(&source.entity_rng.to_le_bytes());
        holder.record[26..30].fill(0);
        holder.record[30..32].copy_from_slice(&source.source_entity_index.to_le_bytes());
        holder.record[32..34].copy_from_slice(&75_i16.to_le_bytes());
        holder.record[34..36].copy_from_slice(&768_i16.to_le_bytes());
        holder.record[36..38].copy_from_slice(&768_i16.to_le_bytes());
        holder.record[38..40].copy_from_slice(&1280_i16.to_le_bytes());
        holder.record[44..46].copy_from_slice(&player_entity_index.to_le_bytes());
        holder.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
        holder.record[48..50].fill(0);
        holder.record[50..52].fill(0);
        holder.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
        holder.record[58..60].fill(0);
        holder.record[164..168].copy_from_slice(&60_u32.to_le_bytes());
        holder.record[63] = profile.byte_0x3b;
        holder.record[64] = 0;
        holder.record[65] = 0;
        holder.record[66] = source.phase;
        holder.record[67] = 15;
        holder.record[68] = source.family;
        holder.record[73] = source.action;
        holder.record[74] = tier;
        holder.record[78..80].fill(0);
        holder.record[86..88].copy_from_slice(&75_i16.to_le_bytes());
        holder.record[88..90].copy_from_slice(&768_i16.to_le_bytes());
        holder.record[90..92].copy_from_slice(&768_i16.to_le_bytes());
        holder.record[92..94].copy_from_slice(&1280_i16.to_le_bytes());
        holder.record[94..96].copy_from_slice(&77_i16.to_le_bytes());
        holder.record[96] = 0;
        holder.record[97] = 1; // particle77's source animation limit
        holder.record[80..82].copy_from_slice(&source.position.x.to_le_bytes());
        holder.record[82..84].copy_from_slice(&source.position.y.to_le_bytes());
        holder.record[84..86].copy_from_slice(&source.position.z.to_le_bytes());
        holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
        holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
        holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
        holder
    }

    pub(in crate::native_world) fn revival_castle_stage(
        arena: &crate::campaign::source_arena::SourceArena,
        slot: u16,
    ) -> Result<Option<i32>> {
        if slot == 0 {
            return Ok(None);
        }
        if let Some(castle) = crate::native_world::source_target::current_castle_entry(arena, slot) {
            return Ok(Some(i32::from(castle.level)));
        }
        if arena.objects.live_arena_kind(slot).is_some() {
            return Err(NativeWorldError::new(format!("revival Castle address {slot} has no current stage binding")));
        }
        let raw = arena.entities.get(usize::from(slot))
            .ok_or_else(|| NativeWorldError::new(format!("revival Castle address {slot} is outside the arena")))?;
        Ok(Some(raw.source_dword_10()))
    }

    /// Existing-human-actor branch of sub_5C950/sub_5CF40 (Space action 15).
    /// Source input cases 1/3/15 admit this actor regardless of current life;
    /// the death-only predicate belongs to the separate action-3 AI caller.
    /// The caller validates the linked Castle, runs sub_49F90 and relocates
    /// the actor's map-chain entry BEFORE these holder births, then publishes
    /// the new holders and actor into the source arena. No
    /// mission reset, Castle resource write or dropped-holder reclaim occurs.
    pub(crate) fn revive_local_player_at_castle(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        terrain: &mut SessionTerrain,
        castle_slot: u16,
        castle_position: Position,
        cap_castle_experience: bool,
        rules: crate::level_definition::PlayerLifecycleProperties,
    ) -> Result<Vec<EntitySnapshot>> {
        if !self.player_entity.active
            || self.local_player.is_ai
            || self.local_player.entity_index != self.player_entity.index
        {
            return Err(NativeWorldError::new(
                "revival requires the existing local human actor",
            ));
        }
        let owner_index = self
            .players
            .iter()
            .position(|player| player.entity_index == self.player_entity.index)
            .ok_or_else(|| NativeWorldError::new("Castle revival local player row is absent"))?;

        let mut actor = self.player_entity.clone();
        let (pre_revival_life, pre_revival_mana) = (actor.life, actor.mana);
        actor.set_source_action(0);
        actor.set_control_flags((actor.control_flags & !0x20) | 1);
        actor.set_position(castle_position);
        // Source fills current life/mana after sub_5CF40. No spell constructor
        // consumes them before this point; cold lifecycle caches need the
        // restored parent values rather than the death projection.
        crate::native_world::creatures::player_lifecycle::refill_wizard(&mut actor, rules);
        let mut source_actor = actor.clone();
        source_actor.set_life(pre_revival_life);
        source_actor.set_mana(pre_revival_mana);
        source_actor.set_map_links(arena.objects.map_chains.old_map_entity(actor.index), arena.objects.map_chains.next_entity(actor.index));
        arena.entities[usize::from(actor.index)] = source_actor;
        self.sync_player_entity_from_authority(&actor);
        self.player_mana = actor.mana;
        self.caster.mana = actor.mana;
        self.caster.control_flags = actor.control_flags;

        // These are compact exporter offsets, NOT Type_str_164 raw offsets.
        self.local_player.record[20..24].fill(0); // speed, strafeSpeed
        self.local_player.record[32..38].fill(0); // moveBoost, yaw, fov
        self.local_player.record[565..569].copy_from_slice(&2_048_i32.to_le_bytes());
        self.local_player.record[569..573].copy_from_slice(&2_048_i32.to_le_bytes());
        if let Some(auxiliary) = self.local_player.type_str_164_auxiliary.as_mut() {
            auxiliary.dword_0x16D_365 = 2_000;
            let offset = PLAYER_LEGACY_RECORD_BYTES + 17;
            self.local_player.record[offset..offset + 4].copy_from_slice(&2_000_i32.to_le_bytes());
        }
        self.players[owner_index] = self.local_player.clone();

        // Death leaves a nonzero released sentinel for every surviving
        // family. Allocate ascending families, including sentinel 1. Source
        // allocation failure clears only that relation and continues.
        let mut holders = Vec::new();
        for family in 0..PLAYER_SPELL_COUNT {
            if self.local_player.enabled_spell_holders[family] == 0 {
                continue;
            }
            let family_id = family as u8;
            if spell_tier_profile(family_id, 0).is_none() {
                self.set_enabled_spell_holder_index(family, 0);
                continue;
            }
            let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
                self.set_enabled_spell_holder_index(family, 0);
                continue;
            };
            let Some(source) = arena.objects.initialize_starting_spell_holder_at(slot, family_id, castle_position) else {
                self.set_enabled_spell_holder_index(family, 0);
                continue;
            };
            crate::world::effects::sync_position(arena, terrain, slot, castle_position, true, false)
                .map_err(NativeWorldError::new)?;
            let stage = if family_id == 2 { Self::revival_castle_stage(arena, castle_slot)? } else { None };
            let profile = self
                .physical_spell_profile(family_id, 0, actor.index, stage)
                .expect("the source holder allocator validated its base profile");
            let mut holder = Self::starting_spell_holder(source, actor.index, 0, profile);
            holder.set_map_links(arena.objects.map_chains.old_map_entity(slot), arena.objects.map_chains.next_entity(slot));
            arena.entities[usize::from(slot)] = holder.clone();
            self.set_enabled_spell_holder_index(family, holder.index);
            holders.push(holder);
        }

        // sub_6DB50(0,0): preserve XP except the ordinary Castle cap, refresh
        // unlocked levels and clamp selected tiers without announcing gains.
        if cap_castle_experience && self.local_player.runtime_spell_experience[2] > 7 {
            self.local_player.runtime_spell_experience[2] = 7;
            self.local_player.record[172..176].copy_from_slice(&7_i32.to_le_bytes());
            self.players[owner_index] = self.local_player.clone();
        }
        for family in 0..PLAYER_SPELL_COUNT {
            self.update_spell_experience(actor.index, family as u8, 0, false, cap_castle_experience);
        }
        for (hand, offset) in [
            (self.local_player.left_spell_slot_raw, 558),
            (self.local_player.right_spell_slot_raw, 559),
        ] {
            if let Ok(family) = usize::try_from(hand) {
                if let Some(&tier) = self.local_player.family_selected_tiers.get(family) {
                    self.local_player.record[offset] = tier.cast_unsigned();
                    if offset == 558 {
                        self.local_player.left_subspell_index = tier;
                    } else {
                        self.local_player.right_subspell_index = tier;
                    }
                }
            }
        }
        self.players[owner_index] = self.local_player.clone();
        let player = self.local_player.clone();
        for holder in &mut holders {
            let tier = player.family_selected_tiers[usize::from(holder.model)].cast_unsigned();
            let stage = if holder.model == 2 { Self::revival_castle_stage(arena, castle_slot)? } else { None };
            let profile = self
                .physical_spell_profile(holder.model, tier, actor.index, stage)
                .expect("recomputed selected tier has a source SetSpell profile");
            holder.apply_nyphur_spell_profile(profile, tier);
            holder.set_map_links(
                arena.objects.map_chains.old_map_entity(holder.index),
                arena.objects.map_chains.next_entity(holder.index),
            );
            self.register_starting_acquisition(holder, &player);
            if let Some(existing) = self.pickup_mut(holder.index) {
                *existing = holder.clone();
            } else {
                self.dynamic_pickups.push(holder.clone());
            }
        }
        // sub_5C950 invalidates every other wizard's remembered relationship
        // for this player. It does not change objective banishment flags.
        let relation = 4 + 4 * usize::from(player.player_color_index());
        for other in &mut self.players {
            if self.player_entities.iter().any(|entity| {
                entity.index == other.entity_index
                    && entity.source_id != actor.source_id
                    && matches!(entity.model, 0 | 1)
            }) {
                other.set_type_str_164_array_word(relation, (-24_609_i16).cast_unsigned());
            }
        }
        self.sync_typed_spell_parent_caches_from_player_entity();
        Ok(holders)
    }

    /// Existing AI actor branch of sub_5C950. The caller owns the live
    /// Castle/generation check and publishes these actual constructor rows.
    #[must_use]
    pub fn pickups(&self) -> &[EntitySnapshot] {
        &self.pickups
    }

    #[must_use]
    pub fn dynamic_pickups(&self) -> &[EntitySnapshot] {
        &self.dynamic_pickups
    }

    #[must_use]
    pub fn authored_pickup_slots(&self) -> &BTreeMap<u16, u16> {
        &self.authored_pickup_slots
    }

    /// Borrow the source player rows for read-only campaign verification.
    /// Gameplay mutation remains owned by the shared spell route.
    #[must_use]
    pub fn players(&self) -> &[PlayerSnapshot] {
        &self.players
    }

    /// Borrow the authoritative local player row rather than assuming source
    /// player-array order identifies the command owner.
    #[must_use]
    pub const fn local_player(&self) -> &PlayerSnapshot {
        &self.local_player
    }

    /// Borrow the source local-player entity used by spell activation and
    /// Castle resource upkeep. This is an inspection-only projection.
    #[must_use]
    pub const fn player_entity(&self) -> &EntitySnapshot {
        &self.player_entity
    }

    pub(in crate::native_world) fn pickup(&self, source_slot: u16) -> Option<&EntitySnapshot> {
        // Older world saves can contain several generations at one address.
        // Dynamic allocations were appended in birth order after the import.
        self.dynamic_pickups
            .iter()
            .rev()
            .chain(self.pickups.iter())
            .chain(self.holders.iter())
            .find(|entity| entity.index == source_slot)
    }

    pub(in crate::native_world) fn pickup_mut(
        &mut self,
        source_slot: u16,
    ) -> Option<&mut EntitySnapshot> {
        self.dynamic_pickups
            .iter_mut()
            .rev()
            .chain(self.pickups.iter_mut())
            .chain(self.holders.iter_mut())
            .find(|entity| entity.index == source_slot)
    }
}

#[cfg(test)]
mod castle_revival_tests;
