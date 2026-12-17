//! Campaign player state and upkeep.
use crate::native_world::*;

impl CampaignSpellState {
    pub(in crate::native_world) fn increment_player_kill_score(&mut self, entity_index: u16, color: usize) -> bool {
        let mut changed = false;
        for player in &mut self.players {
            if player.entity_index == entity_index {
                changed |= player.increment_kill_score_for_color(color);
                if player.slot == self.local_player.slot {
                    self.local_player = player.clone();
                }
            }
        }
        changed
    }

    pub(in crate::native_world) fn sync_player_entity_from_authority(&mut self, source: &EntitySnapshot) {
        if self.player_entity.index == source.index {
            self.player_entity = source.clone();
        }
        for entity in &mut self.player_entities {
            if entity.index == source.index {
                *entity = source.clone();
            }
        }
        for row in self.participant_spells.iter_mut().flatten() {
            if row.player_entity.index == source.index {
                row.player_entity.clone_from(source);
                row.player_mana = source.mana;
            }
        }
    }

    pub(in crate::native_world) fn clear_local_player_banished_camera_feedback(&mut self) {
        let local_slot = self.local_player.slot;
        self.local_player.clear_banished_camera_feedback();
        for player in &mut self.players {
            if player.slot == local_slot {
                player.clear_banished_camera_feedback();
            }
        }
    }

    #[must_use]
    pub const fn player_mana(&self) -> i32 {
        self.player_mana
    }

    pub(in crate::native_world) fn bind_local_wizard_mana(&mut self, mana: i32) {
        self.player_mana = mana;
        self.caster.mana = mana;
    }

    /// Keep the shared spell projection's local player entity in lockstep
    /// with the Level 2 source damage mailbox.  The raw entity record is
    /// updated because reset/campaign hashes bind the lossless source bytes.
    pub(in crate::native_world) fn set_player_entity_life(&mut self, life: i32) {
        self.player_entity.life = life;
        self.player_entity.record[12..16].copy_from_slice(&life.to_le_bytes());
        for entity in &mut self.player_entities {
            if entity.index == self.player_entity.index {
                entity.life = life;
                entity.record[12..16].copy_from_slice(&life.to_le_bytes());
            }
        }
    }

    /// Execute the source PlayerEvents phase update once for the complete
    /// outer frame.  The source increments Turn and rewrites its colorIndex
    /// array before any speed-index entity pass; the bounded projection keeps
    /// the lossless turn carrier in both local/player views and returns the
    /// two HUD phases consumed by this slice.
    pub(in crate::native_world) fn step_day_hud_player_events(&mut self) -> (u8, u8) {
        let local_player_slot = self.local_player.slot;
        let turn = self.local_player.turn.wrapping_add(1);
        self.local_player.turn = turn;
        self.local_player.record[8..12].copy_from_slice(&turn.to_le_bytes());
        if let Some(player) = self
            .players
            .iter_mut()
            .find(|player| player.slot == local_player_slot)
        {
            player.turn = turn;
            player.record[8..12].copy_from_slice(&turn.to_le_bytes());
        }
        day_color_phases(turn)
    }

    /// Carry the source PlayerHitFrameTime_406 write through every typed
    /// player view.  The value is decremented only by the post-update HUD
    /// phase, never by a snapshot read.
    pub(in crate::native_world) fn set_player_hit_frame_time(&mut self, value: u8) {
        let local_player_slot = self.local_player.slot;
        self.local_player.hit_frame_time = value;
        if let Some(player) = self
            .players
            .iter_mut()
            .find(|player| player.slot == local_player_slot)
        {
            player.hit_frame_time = value;
        }
    }

    /// Keep the shared spell projection's source damage mailbox in lockstep
    /// with the Level 2 player route.  The exported entity record carries a
    /// four-byte header, so the source payload lives at bytes 98..102 and its
    /// owner at bytes 102..104; bytes 104..108 remain untouched.
    pub(in crate::native_world) fn set_player_entity_damage_mailbox(&mut self, damage: i32, attacker: u16) {
        self.player_entity.record[98..102].copy_from_slice(&damage.to_le_bytes());
        self.player_entity.record[102..104].copy_from_slice(&attacker.to_le_bytes());
        for entity in &mut self.player_entities {
            if entity.index == self.player_entity.index {
                entity.record[98..102].copy_from_slice(&damage.to_le_bytes());
                entity.record[102..104].copy_from_slice(&attacker.to_le_bytes());
            }
        }
    }

    /// Mirror `sub_5EFA0`'s attacker/killer words and the following player
    /// death action into the shared source projection.
    pub(in crate::native_world) fn set_player_entity_damage_result(
        &mut self,
        killer: u16,
        attacker: u16,
        dead: bool,
    ) {
        self.player_entity.set_damage_result_words(killer, attacker);
        if dead {
            self.player_entity.set_player_death_state();
        }
        for entity in &mut self.player_entities {
            if entity.index == self.player_entity.index {
                entity.set_damage_result_words(killer, attacker);
                if dead {
                    entity.set_player_death_state();
                }
            }
        }
    }

    /// Execute the qualified local-player portion of remc2's
    /// `AddPlayer03_00_5E010` upkeep. The source adds the previous
    /// `manaRegen` value, clamps mana to the signed `[0,maxMana]` interval,
    /// then selects the Castle/boost or outdoor recharge rate from the
    /// shift-AABB result. The relation alone never selects the Castle rate.
    pub(in crate::native_world) fn step_local_player_unboosted_upkeep(
        &mut self,
        castle_entity_index: u16,
        castle_overlap: bool,
        projected_max_mana: Option<i32>,
    ) -> bool {
        const RECHARGE_BOOST_FLAG: u32 = 0x0000_1000;
        let player_entity_index = self.player_entity.index;
        if self.player_entity.life < 0 {
            return false;
        }

        if let Some(max_mana) = projected_max_mana {
            self.player_entity.max_mana = max_mana;
            self.player_entity.record[144..148].copy_from_slice(&max_mana.to_le_bytes());
            if let Some(entity) = self
                .player_entities
                .iter_mut()
                .find(|entity| entity.index == player_entity_index)
            {
                entity.max_mana = max_mana;
                entity.record[144..148].copy_from_slice(&max_mana.to_le_bytes());
            }
        }

        // The source entity is authoritative for this callback; the caster
        // projection is only the activation gate and is synchronized after
        // the upkeep write.
        let mut life = self.player_entity.life;
        // sub_5EFA0 sets dword_0x18D to 16 before this same source visit's
        // upkeep. Each nonzero visit decrements instead of healing; the
        // visit after the countdown reaches zero applies the old life rate.
        if self.player_life_regen_cooldown != 0 {
            self.player_life_regen_cooldown = self.player_life_regen_cooldown.wrapping_sub(1);
        } else {
            life = life.wrapping_add(self.player_life_regen);
        }
        if self.player_hit_effect_cooldown != 0 {
            self.player_hit_effect_cooldown = self.player_hit_effect_cooldown.wrapping_sub(1);
        }
        life = life.clamp(-1, self.player_entity.max_life);
        let mut mana = self
            .player_entity
            .mana
            .wrapping_add(self.player_entity.mana_regen);
        if mana < 0 {
            mana = 0;
        }
        if mana > self.player_entity.max_mana {
            mana = self.player_entity.max_mana;
        }
        let castle_overlap_active = castle_entity_index != 0 && castle_overlap;
        let recharge_boost_active = self.player_entity.control_flags & RECHARGE_BOOST_FLAG != 0;
        let castle_or_boost = castle_overlap_active || recharge_boost_active;
        let next_mana_regen = crate::campaign::mc2_rules::player::participant_mana_regen(
            self.player_entity.max_mana, castle_or_boost,
        );
        let next_life_regen = if castle_or_boost {
            self.player_entity.max_life / 250
        } else {
            self.player_entity.max_life / 2_000
        };

        self.player_entity.life = life;
        self.player_entity.record[12..16].copy_from_slice(&life.to_le_bytes());
        self.player_entity.mana = mana;
        self.player_entity.mana_regen = next_mana_regen;
        self.player_life_regen = next_life_regen;
        self.player_entity.record[140..144].copy_from_slice(&next_mana_regen.to_le_bytes());
        self.player_entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
        if let Some(entity) = self
            .player_entities
            .iter_mut()
            .find(|entity| entity.index == player_entity_index)
        {
            entity.life = life;
            entity.record[12..16].copy_from_slice(&life.to_le_bytes());
            entity.mana = mana;
            entity.mana_regen = next_mana_regen;
            entity.record[140..144].copy_from_slice(&next_mana_regen.to_le_bytes());
            entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
        }
        if recharge_boost_active {
            self.player_entity.control_flags &= !RECHARGE_BOOST_FLAG;
            self.player_entity.record[16..20]
                .copy_from_slice(&self.player_entity.control_flags.to_le_bytes());
            self.caster.control_flags = self.player_entity.control_flags;
            for entity in &mut self.player_entities {
                if entity.index == player_entity_index {
                    entity.control_flags = self.player_entity.control_flags;
                    entity.record[16..20].copy_from_slice(&entity.control_flags.to_le_bytes());
                }
            }
        }
        // The ordinary local-player source dispatch already owns word159's
        // Castle protection, full-mailbox clear and same-visit countdown.
        // Life/mana upkeep must not decrement that authoritative counter twice.
        // Preserve the existing publication of the other linked-player fields.
        for player in &self.players {
            if player.entity_index == player_entity_index && player.slot == self.local_player.slot {
                self.local_player = player.clone();
            }
        }
        self.caster.mana = mana;
        self.player_mana = mana;
        true
    }
}
