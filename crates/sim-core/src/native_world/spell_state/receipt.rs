//! Campaign spell state receipt and reset hash.
use crate::native_world::*;

impl CampaignSpellState {
    #[must_use]
    pub fn reset_hash(&self) -> String {
        self.reset_hash_without_terrain()
    }

    #[must_use]
    pub(crate) fn reset_hash_with_terrain(&self, terrain: &SessionTerrain) -> String {
        self.reset_hash_with_terrain_hash(terrain.deterministic_hash())
    }

    pub(crate) fn reset_hash_with_terrain_hash(&self, terrain_hash: u64) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        for entity in self.pickups.iter().chain(self.holders.iter()) {
            hasher.update(entity.record_bytes());
        }
        for entity in &self.dynamic_pickups {
            hasher.update(entity.record_bytes());
        }
        hasher.update(self.player_entity.record_bytes());
        for player in &self.players {
            hasher.update(player.record_bytes());
            player.append_omitted_state_hash(&mut hasher);
        }
        for entity in &self.player_entities {
            hasher.update(entity.record_bytes());
        }
        hasher.update(self.local_player.record_bytes());
        self.local_player.append_omitted_state_hash(&mut hasher);
        hasher.update(self.player_entity_sha256.as_bytes());
        hasher.update(terrain_hash.to_le_bytes());
        hasher.update(self.player_mana.to_le_bytes());
        hasher.update(self.player_life_regen.to_le_bytes());
        hasher.update(self.player_life_regen_cooldown.to_le_bytes());
        if self.player_hit_effect_cooldown != 0 {
            hasher.update(b"source-player-hit-effect-cooldown-v1");
            hasher.update(self.player_hit_effect_cooldown.to_le_bytes());
        }
        self.global_special_state.append_hash(&mut hasher);
        self.mission_rewards.append_hash(&mut hasher);
        for experience in self.persistent_spell_experience {
            hasher.update(experience.to_le_bytes());
        }
        for experience in self.spell_experience {
            hasher.update(experience.to_le_bytes());
        }
        for level in self.spell_levels {
            hasher.update(level.to_le_bytes());
        }
        hasher.update(self.speed.entity_index.to_le_bytes());
        hasher.update(self.speed.active_value.to_le_bytes());
        hasher.update(self.speed.activation_value.to_le_bytes());
        hasher.update(self.speed.mana_cost.to_le_bytes());
        if let Some(shield) = self.shield {
            hasher.update([1]);
            hasher.update(shield.holder_entity_index.to_le_bytes());
            hasher.update(shield.parent_entity_index.to_le_bytes());
            hasher.update([shield.tier, shield.action]);
            hasher.update(shield.active_value.to_le_bytes());
            hasher.update(shield.activation_value.to_le_bytes());
            hasher.update(shield.mana_cost.to_le_bytes());
            hasher.update(shield.parent_mana.to_le_bytes());
            hasher.update(shield.parent_life.to_le_bytes());
            hasher.update(shield.parent_mana_regen.to_le_bytes());
            hasher.update(shield.parent_status_flags.to_le_bytes());
            hasher.update(shield.countdown.to_le_bytes());
            hasher.update(shield.experience_awarded.to_le_bytes());
            hasher.update([u8::from(shield.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        if let Some(mailbox) = self.shield_damage_mailbox {
            hasher.update(b"shield-damage-mailbox-v1");
            hasher.update(mailbox.target_entity_index.to_le_bytes());
            hasher.update(mailbox.damage.to_le_bytes());
            hasher.update(mailbox.attacker_entity_index.to_le_bytes());
        }
        if let Some(invisible) = self.invisible {
            hasher.update([1]);
            hasher.update(invisible.holder_entity_index.to_le_bytes());
            hasher.update(invisible.parent_entity_index.to_le_bytes());
            hasher.update([invisible.tier, invisible.action]);
            hasher.update(invisible.active_value.to_le_bytes());
            hasher.update(invisible.activation_value.to_le_bytes());
            hasher.update(invisible.mana_cost.to_le_bytes());
            hasher.update(invisible.mana_regen_requirement.to_le_bytes());
            hasher.update(invisible.parent_mana.to_le_bytes());
            hasher.update(invisible.parent_life.to_le_bytes());
            hasher.update(invisible.parent_mana_regen.to_le_bytes());
            hasher.update(invisible.parent_status_flags.to_le_bytes());
            hasher.update(invisible.spell_status_flags.to_le_bytes());
            hasher.update(invisible.countdown.to_le_bytes());
            hasher.update(invisible.experience_awarded.to_le_bytes());
            hasher.update([u8::from(invisible.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        if let Some(beyond_sight) = self.beyond_sight {
            hasher.update([1]);
            hasher.update(beyond_sight.holder_entity_index.to_le_bytes());
            hasher.update(beyond_sight.parent_entity_index.to_le_bytes());
            hasher.update([beyond_sight.tier, beyond_sight.action]);
            hasher.update(beyond_sight.active_value.to_le_bytes());
            hasher.update(beyond_sight.activation_value.to_le_bytes());
            hasher.update(beyond_sight.mana_cost.to_le_bytes());
            hasher.update(beyond_sight.mana_regen_requirement.to_le_bytes());
            hasher.update(beyond_sight.parent_mana.to_le_bytes());
            hasher.update(beyond_sight.parent_life.to_le_bytes());
            hasher.update(beyond_sight.parent_mana_regen.to_le_bytes());
            hasher.update(beyond_sight.countdown.to_le_bytes());
            hasher.update(beyond_sight.experience_awarded.to_le_bytes());
            hasher.update([u8::from(beyond_sight.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        hasher.update(self.beyond_sight_auxiliary.entity_index.to_le_bytes());
        hasher.update(self.beyond_sight_auxiliary.next_entity.to_le_bytes());
        hasher.update(self.beyond_sight_auxiliary.entity_index2.to_le_bytes());
        hasher.update([self.beyond_sight_auxiliary.effect_parameter]);
        // Preserve the established false-state hash while still binding the
        // newly reachable true state. No prior valid session could carry the
        // source option, so the tagged true branch is collision-free with the
        // old state space without needlessly invalidating existing baselines.
        if self.debug_free_casting {
            hasher.update(b"debug-free-casting-v1");
        }
        if self.free_spell_usage {
            hasher.update(b"level2-free-spell-usage-v1");
            hasher.update([1]);
        }
        if let Some(cost) = self.local_fireball_mana_cost_override {
            hasher.update(b"local-fireball-mana-cost-v1");
            hasher.update(cost.to_le_bytes());
        }
        if !self.published_spell_prices.is_empty() {
            hasher.update(b"local-spell-tier-prices-v1");
            for (spell, tier, price) in self.published_spell_prices.prices() {
                hasher.update(spell.semantic_name().as_bytes());
                hasher.update([tier]);
                hasher.update(price.to_le_bytes());
            }
        }
        if !self.published_spell_powers.is_empty() {
            hasher.update(b"spell-tier-powers-v1");
            for (spell, tier, power) in self.published_spell_powers.powers() {
                hasher.update(spell.semantic_name().as_bytes());
                hasher.update([tier]);
                hasher.update(power.to_le_bytes());
            }
        }
        for state in &self.acquisitions {
            hasher.update([state.family]);
            hasher.update(state.source_slot.to_le_bytes());
            hasher.update(state.authored_source_index.to_le_bytes());
            hasher.update(state.owner_entity_index.to_le_bytes());
            hasher.update([state.source_action, state.holder_action]);
            hasher.update(state.replacement_action.unwrap_or(u8::MAX).to_le_bytes());
            hasher.update(state.parent_entity_index.to_le_bytes());
            hasher.update(state.presentation_timer.to_le_bytes());
            hasher.update(state.holder_relation.to_le_bytes());
            hasher.update([state.eligibility]);
            hasher.update([state.learned]);
            hasher.update(state.left_spell_slot.to_le_bytes());
            hasher.update(state.right_spell_slot.to_le_bytes());
            hasher.update([
                state.left_subspell_index.to_le_bytes()[0],
                state.right_subspell_index.to_le_bytes()[0],
                state.selected_tier.to_le_bytes()[0],
                u8::from(state.source_draw_enabled),
            ]);
            hasher.update(state.subspell_index.to_le_bytes());
            hasher.update(state.word_0x30.to_le_bytes());
            hasher.update([state.byte_0x3b]);
            hasher.update([state.byte_0x3c, state.font_type_index]);
            hasher.update(state.mana_regen.to_le_bytes());
            hasher.update(state.max_mana.to_le_bytes());
            hasher.update(state.mana.to_le_bytes());
            hasher.update(state.source_life.to_le_bytes());
            hasher.update(state.return_side.to_le_bytes());
        }
        for (source_slot, state) in &self.persistent_acquisitions {
            hasher.update([0xfe]);
            hasher.update(source_slot.to_le_bytes());
            hasher.update([state.family, state.source_action, state.holder_action]);
            hasher.update(state.source_slot.to_le_bytes());
            hasher.update(state.holder_relation.to_le_bytes());
            hasher.update([state.eligibility, state.learned]);
            hasher.update(state.source_life.to_le_bytes());
            hasher.update([u8::from(state.source_draw_enabled)]);
        }
        hasher.update(self.speed_pickup_state.owner_entity_index.to_le_bytes());
        hasher.update([u8::from(self.speed_pickup_state.collected)]);
        hasher.update([u8::from(self.speed_pickup_state.visible)]);
        hasher.update([self.speed_pickup_state.state_timer]);
        format!("{:x}", hasher.finalize())
    }

    fn reset_hash_without_terrain(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        for entity in self.pickups.iter().chain(self.holders.iter()) {
            hasher.update(entity.record_bytes());
        }
        for entity in &self.dynamic_pickups {
            hasher.update(entity.record_bytes());
        }
        hasher.update(self.player_entity.record_bytes());
        for player in &self.players {
            hasher.update(player.record_bytes());
            player.append_omitted_state_hash(&mut hasher);
        }
        for entity in &self.player_entities {
            hasher.update(entity.record_bytes());
        }
        hasher.update(self.local_player.record_bytes());
        self.local_player.append_omitted_state_hash(&mut hasher);
        hasher.update(self.player_entity_sha256.as_bytes());
        hasher.update(self.player_mana.to_le_bytes());
        hasher.update(self.player_life_regen.to_le_bytes());
        hasher.update(self.player_life_regen_cooldown.to_le_bytes());
        if self.player_hit_effect_cooldown != 0 {
            hasher.update(b"source-player-hit-effect-cooldown-v1");
            hasher.update(self.player_hit_effect_cooldown.to_le_bytes());
        }
        self.global_special_state.append_hash(&mut hasher);
        self.mission_rewards.append_hash(&mut hasher);
        for experience in self.persistent_spell_experience {
            hasher.update(experience.to_le_bytes());
        }
        for experience in self.spell_experience {
            hasher.update(experience.to_le_bytes());
        }
        for level in self.spell_levels {
            hasher.update(level.to_le_bytes());
        }
        hasher.update(self.speed.entity_index.to_le_bytes());
        hasher.update(self.speed.active_value.to_le_bytes());
        hasher.update(self.speed.activation_value.to_le_bytes());
        hasher.update(self.speed.mana_cost.to_le_bytes());
        if let Some(shield) = self.shield {
            hasher.update([1]);
            hasher.update(shield.holder_entity_index.to_le_bytes());
            hasher.update(shield.parent_entity_index.to_le_bytes());
            hasher.update([shield.tier, shield.action]);
            hasher.update(shield.active_value.to_le_bytes());
            hasher.update(shield.activation_value.to_le_bytes());
            hasher.update(shield.mana_cost.to_le_bytes());
            hasher.update(shield.parent_mana.to_le_bytes());
            hasher.update(shield.parent_life.to_le_bytes());
            hasher.update(shield.parent_mana_regen.to_le_bytes());
            hasher.update(shield.parent_status_flags.to_le_bytes());
            hasher.update(shield.countdown.to_le_bytes());
            hasher.update(shield.experience_awarded.to_le_bytes());
            hasher.update([u8::from(shield.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        if let Some(mailbox) = self.shield_damage_mailbox {
            hasher.update(b"shield-damage-mailbox-v1");
            hasher.update(mailbox.target_entity_index.to_le_bytes());
            hasher.update(mailbox.damage.to_le_bytes());
            hasher.update(mailbox.attacker_entity_index.to_le_bytes());
        }
        if let Some(invisible) = self.invisible {
            hasher.update([1]);
            hasher.update(invisible.holder_entity_index.to_le_bytes());
            hasher.update(invisible.parent_entity_index.to_le_bytes());
            hasher.update([invisible.tier, invisible.action]);
            hasher.update(invisible.active_value.to_le_bytes());
            hasher.update(invisible.activation_value.to_le_bytes());
            hasher.update(invisible.mana_cost.to_le_bytes());
            hasher.update(invisible.mana_regen_requirement.to_le_bytes());
            hasher.update(invisible.parent_mana.to_le_bytes());
            hasher.update(invisible.parent_life.to_le_bytes());
            hasher.update(invisible.parent_mana_regen.to_le_bytes());
            hasher.update(invisible.parent_status_flags.to_le_bytes());
            hasher.update(invisible.spell_status_flags.to_le_bytes());
            hasher.update(invisible.countdown.to_le_bytes());
            hasher.update(invisible.experience_awarded.to_le_bytes());
            hasher.update([u8::from(invisible.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        if let Some(beyond_sight) = self.beyond_sight {
            hasher.update([1]);
            hasher.update(beyond_sight.holder_entity_index.to_le_bytes());
            hasher.update(beyond_sight.parent_entity_index.to_le_bytes());
            hasher.update([beyond_sight.tier, beyond_sight.action]);
            hasher.update(beyond_sight.active_value.to_le_bytes());
            hasher.update(beyond_sight.activation_value.to_le_bytes());
            hasher.update(beyond_sight.mana_cost.to_le_bytes());
            hasher.update(beyond_sight.mana_regen_requirement.to_le_bytes());
            hasher.update(beyond_sight.parent_mana.to_le_bytes());
            hasher.update(beyond_sight.parent_life.to_le_bytes());
            hasher.update(beyond_sight.parent_mana_regen.to_le_bytes());
            hasher.update(beyond_sight.countdown.to_le_bytes());
            hasher.update(beyond_sight.experience_awarded.to_le_bytes());
            hasher.update([u8::from(beyond_sight.cleanup_requested)]);
        } else {
            hasher.update([0]);
        }
        hasher.update(self.beyond_sight_auxiliary.entity_index.to_le_bytes());
        hasher.update(self.beyond_sight_auxiliary.next_entity.to_le_bytes());
        hasher.update(self.beyond_sight_auxiliary.entity_index2.to_le_bytes());
        hasher.update([self.beyond_sight_auxiliary.effect_parameter]);
        if self.debug_free_casting {
            hasher.update(b"debug-free-casting-v1");
        }
        if self.free_spell_usage {
            hasher.update(b"level2-free-spell-usage-v1");
            hasher.update([1]);
        }
        if let Some(cost) = self.local_fireball_mana_cost_override {
            hasher.update(b"local-fireball-mana-cost-v1");
            hasher.update(cost.to_le_bytes());
        }
        if !self.published_spell_prices.is_empty() {
            hasher.update(b"local-spell-tier-prices-v1");
            for (spell, tier, price) in self.published_spell_prices.prices() {
                hasher.update(spell.semantic_name().as_bytes());
                hasher.update([tier]);
                hasher.update(price.to_le_bytes());
            }
        }
        if !self.published_spell_powers.is_empty() {
            hasher.update(b"spell-tier-powers-v1");
            for (spell, tier, power) in self.published_spell_powers.powers() {
                hasher.update(spell.semantic_name().as_bytes());
                hasher.update([tier]);
                hasher.update(power.to_le_bytes());
            }
        }
        for state in &self.acquisitions {
            hasher.update([state.family]);
            hasher.update(state.source_slot.to_le_bytes());
            hasher.update(state.authored_source_index.to_le_bytes());
            hasher.update(state.owner_entity_index.to_le_bytes());
            hasher.update([state.source_action, state.holder_action]);
            hasher.update(state.replacement_action.unwrap_or(u8::MAX).to_le_bytes());
            hasher.update(state.parent_entity_index.to_le_bytes());
            hasher.update(state.presentation_timer.to_le_bytes());
            hasher.update(state.holder_relation.to_le_bytes());
            hasher.update([state.eligibility]);
            hasher.update([state.learned]);
            hasher.update(state.left_spell_slot.to_le_bytes());
            hasher.update(state.right_spell_slot.to_le_bytes());
            hasher.update([
                state.left_subspell_index.to_le_bytes()[0],
                state.right_subspell_index.to_le_bytes()[0],
                state.selected_tier.to_le_bytes()[0],
                u8::from(state.source_draw_enabled),
            ]);
            hasher.update(state.subspell_index.to_le_bytes());
            hasher.update(state.word_0x30.to_le_bytes());
            hasher.update([state.byte_0x3b]);
            hasher.update([state.byte_0x3c, state.font_type_index]);
            hasher.update(state.mana_regen.to_le_bytes());
            hasher.update(state.max_mana.to_le_bytes());
            hasher.update(state.mana.to_le_bytes());
            hasher.update(state.source_life.to_le_bytes());
            hasher.update(state.return_side.to_le_bytes());
        }
        for (source_slot, state) in &self.persistent_acquisitions {
            hasher.update([0xfe]);
            hasher.update(source_slot.to_le_bytes());
            hasher.update([state.family, state.source_action, state.holder_action]);
            hasher.update(state.source_slot.to_le_bytes());
            hasher.update(state.holder_relation.to_le_bytes());
            hasher.update([state.eligibility, state.learned]);
            hasher.update(state.source_life.to_le_bytes());
            hasher.update([u8::from(state.source_draw_enabled)]);
        }
        hasher.update(self.speed_pickup_state.owner_entity_index.to_le_bytes());
        hasher.update([u8::from(self.speed_pickup_state.collected)]);
        hasher.update([u8::from(self.speed_pickup_state.visible)]);
        hasher.update([self.speed_pickup_state.state_timer]);
        format!("{:x}", hasher.finalize())
    }
}
