//! Campaign spell pickup and holder state.
use crate::native_world::*;

impl CampaignSpellState {
    /// Update actual frame-zero holders and free jars before any spell visits.
    /// Imported action, timer and placement fields keep their captured values.
    pub(crate) fn bind_published_spell_powers(
        &mut self,
        powers: crate::level_definition::SpellPowers,
    ) -> Vec<u16> {
        self.published_spell_powers = powers;
        let mut updated = Vec::new();
        for row in self.pickups.iter_mut().chain(self.holders.iter_mut()).chain(self.dynamic_pickups.iter_mut()) {
            if !row.active || row.class != 15 {
                continue;
            }
            let Some(kind) = crate::campaign::mc2_spell_catalog::mc2_spell_kind_for_family(row.model) else {
                continue;
            };
            let Some(tier) = applied_spell_tier(row.level_gate) else {
                continue;
            };
            let Some(power) = self.published_spell_powers.get(kind, tier) else {
                continue;
            };
            row.set_subspell_index(power);
            if let Some(state) = self.acquisitions.iter_mut()
                .find(|state| state.family == row.model && state.source_slot == row.index)
            {
                state.subspell_index = power;
            }
            updated.push(row.index);
        }
        updated
    }

    /// Materialise one authored class-15 row from `sub_4A1E0`'s group pass.
    /// The source constructor is deliberately explicit: the row is absent at
    /// reset, receives a shared-arena slot/RNG, and only then enters the
    /// generic `sub_68FF0` acquisition scan.
    pub fn materialize_authored_spell_pickup(
        &mut self,
        economy: &mut WorldObjectState,
        authored: AuthoredFeature,
        terrain: &SessionTerrain,
        particles: &[ParticleParameter],
    ) -> Result<Option<u16>> {
        if let Some(&slot) = self.authored_pickup_slots.get(&authored.index)
            && economy.spell_pickups().iter().any(|row| {
                row.active
                    && row.source_entity_index == slot
                    && row.authored_index == authored.index
            })
        {
            return Ok(Some(slot));
        }
        let family = u8::try_from(authored.subtype)
            .ok()
            .filter(|family| {
                crate::campaign::mc2_spell_catalog::mc2_spell_kind_for_family(*family).is_some()
            })
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "unsupported authored spell subtype {} at row {}",
                    authored.subtype, authored.index
                ))
            })?;
        if authored.kind != 15 || !matches!(authored.stage_tag, 1 | 2) {
            return Err(NativeWorldError::new(format!(
                "authored spell row {} is not an ordinary/persistent class-15 source",
                authored.index
            )));
        }
        let ordinary_action =
            physical_spell_action(family, PhysicalSpellActionRole::OrdinaryPickup)
                .expect("validated authored family has an ordinary action");
        let profile = self.callback_spell_profile(family, 0, 0).ok_or_else(|| {
            NativeWorldError::new(format!(
                "authored spell family {family} has no constructor profile"
            ))
        })?;
        // AddSpellXX starts from NewEvent, including when the mission has
        // no initial spell rows. Its presentation comes from particle77.
        let particle = *particles
            .get(usize::from(SPELL_JAR_RENDER_INDEX))
            .ok_or_else(|| NativeWorldError::new("authored spell requires retained particle77"))?;
        let position = authored.world_position(terrain.ground_height(authored.world_position(0)));
        let Some(mut source) =
            economy.allocate_spell_pickup(authored.index, family, ordinary_action, position)
        else {
            // `sub_4A1E0` consumes this authored row and continues when
            // NewEvent returns null; callers distinguish that source result
            // from semantic adapter errors carried by `Err`.
            return Ok(None);
        };
        // sub_4A310 constructs the ordinary row, then source stage 2 adds
        // one to its action. This uses the same NewEvent/RNG/map publication.
        if authored.stage_tag == 2 {
            source.action =
                physical_spell_action(family, PhysicalSpellActionRole::PersistentPickup)
                    .expect("validated family has a persistent action");
            if !economy.sync_spell_pickup_projection(
                source.source_entity_index,
                source.action,
                position,
            ) {
                return Err(NativeWorldError::new(
                    "persistent authored spell lost its allocated row",
                ));
            }
        }
        let mut entity = cave_features::new_event(
            source.source_entity_index,
            source.entity_rng,
            source.position,
        );
        cave_features::bind_particle(&mut entity, SPELL_JAR_RENDER_INDEX, particle).map_err(NativeWorldError::new)?;
        entity.index = source.source_entity_index;
        entity.source_id = source.source_entity_index;
        entity.authority = EntityAuthority::SpellActivationLive;
        entity.active = true;
        entity.max_life = 0;
        entity.life = 0;
        entity.class = 15;
        entity.model = source.family;
        entity.control_flags = 4;
        entity.entity_rng = source.entity_rng;
        entity.action = source.action;
        entity.action_marker = 0;
        entity.level_gate = 0;
        entity.position = source.position;
        entity.yaw = 0;
        entity.pitch = 0;
        entity.fov = 0;
        entity.phase = source.phase;
        entity.subspell_index = profile.subspell_index;
        entity.byte_3b = profile.byte_0x3b;
        entity.byte_3c = 0;
        entity.font_type_index = 0;
        entity.active_value = 0;
        entity.activation_value = profile.word_0x30;
        entity.mana_regen = profile.mana_regen;
        entity.max_mana = profile.max_mana;
        entity.mana_cost = profile.max_mana;
        entity.mana = profile.mana;
        entity.particle_parameter_index = Some(SPELL_JAR_RENDER_INDEX);
        entity.parameter_relation = Some(59);
        entity.next_relation = None;
        entity.special_relation = EntitySpecialRelation::GlobalSpecialState;
        entity.record[0..2].copy_from_slice(&source.source_entity_index.to_le_bytes());
        entity.record[2] = 1;
        entity.record[4..8].fill(0);
        entity.record[8..16].fill(0);
        entity.record[16..20].copy_from_slice(&4_u32.to_le_bytes());
        entity.record[24..26].copy_from_slice(&source.entity_rng.to_le_bytes());
        entity.record[26..30].fill(0);
        entity.record[30..32].copy_from_slice(&source.source_entity_index.to_le_bytes());
        entity.record[32..40].fill(0);
        entity.record[44..46].fill(0);
        entity.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
        entity.record[48..52].fill(0);
        entity.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
        entity.record[58..60].fill(0);
        entity.record[63] = profile.byte_0x3b;
        entity.record[64..66].fill(0);
        entity.record[66] = source.phase;
        entity.record[67] = 15;
        entity.record[68] = source.family;
        entity.record[73] = source.action;
        entity.record[74] = 0;
        entity.record[78..80].fill(0);
        entity.record[80..82].copy_from_slice(&source.position.x.to_le_bytes());
        entity.record[82..84].copy_from_slice(&source.position.y.to_le_bytes());
        entity.record[84..86].copy_from_slice(&source.position.z.to_le_bytes());
        entity.record[88..90].copy_from_slice(&768_i16.to_le_bytes());
        entity.record[90..92].copy_from_slice(&768_i16.to_le_bytes());
        entity.record[92..94].copy_from_slice(&1280_i16.to_le_bytes());
        entity.record[94..96].copy_from_slice(&77_i16.to_le_bytes());
        entity.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
        entity.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
        entity.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
        entity.record[164..168].copy_from_slice(&60_u32.to_le_bytes());
        entity.record[168] = 2;
        entity.record[169..172].fill(0);
        entity.record[172..176].copy_from_slice(&1_u32.to_le_bytes());
        self.publish_dynamic_pickup(&entity);
        self.authored_pickup_slots
            .insert(authored.index, source.source_entity_index);
        let index = if let Some(index) = self
            .acquisitions
            .iter()
            .position(|state| state.family == family)
        {
            index
        } else {
            let family_index = usize::from(family);
            let mut state = SpellHolderAcquisitionState::new(
                family,
                source.source_entity_index,
                self.player_entity.index,
                source.action,
                self.local_player.family_selected_tiers[family_index],
            );
            state.holder_relation = self.local_player.enabled_spell_holders[family_index];
            state.eligibility = self.local_player.spell_hand_eligibility[family_index];
            state.learned = self.local_player.acquired_spell_flags[family_index];
            state.left_spell_slot = self.local_player.left_spell_slot_raw;
            state.right_spell_slot = self.local_player.right_spell_slot_raw;
            state.left_subspell_index = self.local_player.left_subspell_index;
            state.right_subspell_index = self.local_player.right_subspell_index;
            let mut acquisitions = std::mem::take(&mut self.acquisitions).into_vec();
            acquisitions.push(state);
            let index = acquisitions.len() - 1;
            self.acquisitions = acquisitions.into_boxed_slice();
            index
        };
        let state = &mut self.acquisitions[index];
        state.source_slot = source.source_entity_index;
        state.authored_source_index = authored.index;
        state.source_action = source.action;
        state.source_life = entity.life;
        state.source_draw_enabled = true;
        state.subspell_index = entity.subspell_index;
        state.word_0x30 = entity.source_spell_word_30();
        state.byte_0x3b = entity.byte_3b;
        state.byte_0x3c = entity.byte_3c;
        state.font_type_index = entity.font_type_index;
        state.mana_regen = entity.mana_regen;
        state.max_mana = entity.max_mana;
        state.mana = entity.mana;
        state.return_side = entity.source_word_4a();
        Ok(Some(source.source_entity_index))
    }

    /// Publish the source epilogue of an acquired starting spell into its
    /// NewEvent carrier. Its family callback already owns casting and charge.
    pub(crate) fn finish_dynamic_starting_spell_holder(
        &mut self,
        economy: &mut WorldObjectState,
        source_slot: u16,
    ) -> Result<()> {
        let holder = self
            .pickup(source_slot)
            .filter(|holder| {
                holder.active
                    && holder.class == 15
                    && holder.model <= 2
                    && physical_spell_action(holder.model, PhysicalSpellActionRole::Active)
                        == Some(holder.action)
            })
            .ok_or_else(|| {
                NativeWorldError::new("dynamic starting holder lost its current spell")
            })?;
        let (family, action, position, phase) = (
            holder.model,
            holder.action,
            holder.position,
            holder.phase.wrapping_add(1),
        );
        if let Some(source) = economy.spell_pickups.iter_mut().find(|source| {
            source.active && source.source_entity_index == source_slot && source.family == family
        }) {
            source.action = action;
            source.position = position;
            source.phase = phase;
        } else if let Some(source) = economy.spell_replacements.iter_mut().find(|source| {
            source.active && source.source_entity_index == source_slot && source.family == family
        }) {
            source.action = action;
            source.position = position;
            source.phase = phase;
        } else {
            return Err(NativeWorldError::new(
                "dynamic starting holder lost its NewEvent carrier",
            ));
        }
        let holder = self
            .pickup_mut(source_slot)
            .expect("validated current starting holder");
        holder.phase = phase;
        holder.record[66] = phase;
        Ok(())
    }

    /// Bind an economy-owned `sub_69250` replacement to the shared spell
    /// source projection. In remc2 the newly allocated class-15 row is a live
    /// persistent pickup in the same entity arena; keeping an entity record
    /// here lets the normal collision/hand transition inspect its action and
    /// position on the next cursor pass.
    pub(in crate::native_world) fn materialize_spell_replacement_pickup(
        &mut self,
        replacement: SpellReplacement,
    ) -> Result<()> {
        let family_index = self
            .acquisitions
            .iter()
            .position(|state| state.family == replacement.family)
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "unsupported Level 2 persistent spell family {}",
                    replacement.family
                ))
            })?;
        let source = self
            .pickup(self.acquisitions[family_index].source_slot)
            .filter(|source| {
                source.active && source.class == 15 && source.model == replacement.family
            })
            .or_else(|| {
                self.pickups
                    .iter()
                    .chain(self.holders.iter())
                    .chain(self.dynamic_pickups.iter())
                    .find(|source| {
                        source.active && source.class == 15 && source.model == replacement.family
                    })
            })
            .or_else(|| {
                // Every AddSpellXX constructor uses the same owner particle
                // 77. A family's authored pickup may not yet be active, so
                // take that template from another live physical spell rather
                // than copying a reclaimed class-zero source row.
                self.pickups
                    .iter()
                    .chain(self.holders.iter())
                    .chain(self.dynamic_pickups.iter())
                    .find(|source| {
                        source.active
                            && source.class == 15
                            && source.particle_parameter_index == Some(SPELL_JAR_RENDER_INDEX)
                    })
            })
            .ok_or_else(|| NativeWorldError::new("persistent spell source is absent"))?;
        // sub_69250 invokes AddSpellXX again, not a copy of an unrelated
        // reset pickup. Retain only particle77's owner-bound presentation.
        let mut entity = cave_features::new_event(
            replacement.source_entity_index,
            replacement.entity_rng,
            replacement.position,
        );
        entity.particle_parameter_index = source.particle_parameter_index;
        entity.record[86..98].copy_from_slice(&source.record[86..98]);
        // AddSpellXX calls SetEntityShiftRot after binding particle 77; do
        // not inherit a live template's later shift or field of view.
        entity.record[88..90].copy_from_slice(&768_i16.to_le_bytes());
        entity.record[90..92].copy_from_slice(&768_i16.to_le_bytes());
        entity.record[92..94].copy_from_slice(&1280_i16.to_le_bytes());
        entity.index = replacement.source_entity_index;
        entity.source_id = replacement.source_entity_index;
        entity.authority = EntityAuthority::SpellActivationLive;
        entity.active = replacement.active;
        entity.max_life = 0;
        entity.life = 0;
        entity.class = 15;
        entity.model = replacement.family;
        entity.control_flags = replacement.control_flags | 4;
        entity.entity_rng = replacement.entity_rng;
        entity.action = replacement.action;
        entity.action_marker = 0;
        entity.level_gate = 0;
        entity.position = replacement.position;
        entity.phase = replacement.phase;
        entity.subspell_index = 0;
        entity.byte_3b = 0;
        entity.byte_3c = 0;
        entity.font_type_index = 0;
        entity.active_value = 0;
        entity.activation_value = 0;
        entity.mana_regen = 0;
        entity.max_mana = 0;
        entity.mana_cost = 0;
        entity.mana = 0;
        entity.next_relation = None;
        entity.special_relation = EntitySpecialRelation::None;
        entity.record[0..2].copy_from_slice(&replacement.source_entity_index.to_le_bytes());
        entity.record[2] = 1;
        entity.record[4..8].fill(0);
        entity.record[8..16].fill(0);
        entity.record[16..20].copy_from_slice(&entity.control_flags.to_le_bytes());
        entity.record[24..26].copy_from_slice(&replacement.entity_rng.to_le_bytes());
        entity.record[26..30].fill(0);
        entity.record[30..32].copy_from_slice(&replacement.source_entity_index.to_le_bytes());
        entity.record[46..54].fill(0);
        entity.record[58..60].fill(0);
        entity.record[63..66].fill(0);
        entity.record[66] = replacement.phase;
        entity.record[67] = 15;
        entity.record[68] = replacement.family;
        entity.record[73] = replacement.action;
        entity.record[74] = 0;
        entity.record[78..80].fill(0);
        entity.record[80..82].copy_from_slice(&replacement.position.x.to_le_bytes());
        entity.record[82..84].copy_from_slice(&replacement.position.y.to_le_bytes());
        entity.record[84..86].copy_from_slice(&replacement.position.z.to_le_bytes());
        entity.record[140..152].fill(0);
        let profile = self.callback_spell_profile(replacement.family, 0, 0).ok_or_else(|| {
            NativeWorldError::new("persistent spell constructor profile is absent")
        })?;
        entity.apply_nyphur_spell_profile(profile, 0);
        self.publish_dynamic_pickup(&entity);

        let mut state = self.acquisitions[family_index];
        state.source_slot = replacement.source_entity_index;
        state.authored_source_index = 0;
        state.source_action = replacement.action;
        state.source_life = entity.life;
        state.source_draw_enabled = true;
        state.subspell_index = entity.subspell_index;
        state.word_0x30 = entity.source_spell_word_30();
        state.byte_0x3b = entity.byte_3b;
        state.byte_0x3c = entity.byte_3c;
        state.font_type_index = entity.font_type_index;
        state.mana_regen = entity.mana_regen;
        state.max_mana = entity.max_mana;
        state.mana = entity.mana;
        state.return_side = entity.source_word_4a();
        self.persistent_acquisitions
            .insert(replacement.source_entity_index, state);
        Ok(())
    }

    /// A new allocation owns this address, including when the previous spell
    /// was imported or its projection survived as a reclaimed record.
    fn publish_dynamic_pickup(&mut self, source: &EntitySnapshot) {
        let slot = source.index;
        for rows in [&mut self.pickups, &mut self.holders] {
            if rows.iter().any(|row| row.index == slot) {
                let mut previous = std::mem::take(rows).into_vec();
                previous.retain(|row| row.index != slot);
                *rows = previous.into_boxed_slice();
            }
        }
        self.dynamic_pickups.retain(|row| row.index != slot);
        self.authored_pickup_slots.retain(|_, old| *old != slot);
        self.persistent_acquisitions.remove(&slot);
        self.sync_released_holder(source);
        self.dynamic_pickups.push(source.clone());
    }

    #[must_use]
    pub fn holders(&self) -> &[EntitySnapshot] {
        &self.holders
    }

    #[must_use]
    pub(in crate::native_world) const fn enabled_spell_holder_indices(&self) -> [u16; PLAYER_SPELL_COUNT] {
        self.local_player.enabled_spell_holders
    }

    pub(in crate::native_world) fn set_enabled_spell_holder_index(&mut self, family: usize, value: u16) {
        let Some(slot) = self.local_player.enabled_spell_holders.get_mut(family) else {
            return;
        };
        *slot = value;
        let offset = 268 + family * 2;
        self.local_player.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        if let Some(player) = self
            .players
            .iter_mut()
            .find(|player| player.slot == self.local_player.slot)
        {
            player.enabled_spell_holders[family] = value;
            player.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
    }

    /// Replace every shared projection of one imported holder from the
    /// authoritative source-arena row after the player-death release writes.
    pub(in crate::native_world) fn sync_released_holder(&mut self, source: &EntitySnapshot) {
        // sub_5E310 advances a released holder to its ordinary pickup action.
        // Its old typed lifecycle must no longer authorize a C ABI activation
        // that would write the held action/resources back over that source row.
        // Retire only the cache: the source drop flags, A4 and RNG stay intact.
        let remains_held = |family: u8, parent: u16| {
            source.active
                && source.class == 15
                && source.model == family
                && physical_spell_action(family, PhysicalSpellActionRole::Active)
                    == Some(source.action)
                && source.source_spell_parent_entity_index() == parent
                && self.local_player.enabled_spell_holders[usize::from(family)] == source.index
        };
        self.shield = self.shield.filter(|state| {
            state.holder_entity_index != source.index
                || remains_held(SHIELD_FAMILY, state.parent_entity_index)
        });
        self.invisible = self.invisible.filter(|state| {
            state.holder_entity_index != source.index
                || remains_held(INVISIBLE_FAMILY, state.parent_entity_index)
        });
        self.beyond_sight = self.beyond_sight.filter(|state| {
            state.holder_entity_index != source.index
                || remains_held(BEYOND_SIGHT_FAMILY, state.parent_entity_index)
        });
        for entity in self
            .pickups
            .iter_mut()
            .chain(self.dynamic_pickups.iter_mut())
            .chain(self.holders.iter_mut())
            .chain(self.player_entities.iter_mut())
        {
            if entity.index == source.index {
                *entity = source.clone();
            }
        }
        // The ordinary pickup callback consumes this acquisition carrier,
        // including after sub_5E310 turns a held spell back into a pickup.
        // In particular, its source lifetime is assigned only after the
        // release position/RNG writes; preserve each source-ordered update.
        for state in &mut self.acquisitions {
            if state.source_slot != source.index || !source.active
                || source.class != 15 || state.family != source.model
            {
                continue;
            }
            state.source_action = source.action;
            state.source_life = source.life;
            state.source_draw_enabled = !source.drawing_disabled();
            state.subspell_index = source.subspell_index;
            state.word_0x30 = source.source_spell_word_30();
            state.byte_0x3b = source.byte_3b;
            state.byte_0x3c = source.byte_3c;
            state.font_type_index = source.font_type_index;
            state.mana_regen = source.mana_regen;
            state.max_mana = source.max_mana;
            state.mana = source.mana;
            state.return_side = source.source_word_4a();
        }
    }

    /// Refresh the shared spell projection from the one source-arena row
    /// before dispatch. The projection remains a typed convenience view; it
    /// must never become a second independently mutable entity authority.
    pub(in crate::native_world) fn sync_pickup_from_authority(&mut self, source: &EntitySnapshot) {
        self.sync_released_holder(source);
    }
}

#[cfg(test)]
mod authored_spell_family_tests;
