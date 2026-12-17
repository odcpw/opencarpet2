//! Authored holder adapter for the shared self-healing spell callback.
use crate::{
    Position, spell_activation,
    spells::support::{SupportSpellHolder, SupportSpellPlayer, SupportSpellSound, TeleportCastles},
};

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct HealState {
    active: i16,
    presentation_timer: u16,
    /// Source holder writes mana regeneration after the player visit; it is
    /// applied at the beginning of the next turn.
    pending_mana: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queued_tier: Option<u8>,
}

impl HealState {
    pub fn active(&self) -> bool {
        self.active > 0
    }

    pub fn valid(&self, tier: u8, unlocked: u8) -> bool {
        spell_activation::support_spell_profile(crate::spells::support::HEAL_SPELL_FAMILY, tier).is_some_and(|profile| {
            self.active >= 0
                && self.active <= profile.word_0x30 as i16
                && (self.pending_mana == 0
                    || (0..=2).any(|tier| {
                        spell_activation::support_spell_profile(crate::spells::support::HEAL_SPELL_FAMILY, tier)
                            .is_some_and(|rule| self.pending_mana == -rule.max_mana)
                    }))
                && self.queued_tier.is_none_or(|queued| queued <= unlocked)
        })
    }

    pub fn queue_tier(&mut self, tier: u8) {
        self.queued_tier = Some(tier);
    }

    pub fn take_completed_tier(&mut self) -> Option<u8> {
        if self.active == 0 {
            self.queued_tier.take()
        } else {
            None
        }
    }

    pub fn settle(&mut self, mana: &mut i32) {
        *mana = mana.wrapping_add(self.pending_mana).max(0);
        self.pending_mana = 0;
    }

    pub fn visit(
        &mut self,
        tier: u8,
        power: Option<u16>,
        cast: bool,
        life: &mut i32,
        max_life: i32,
        mana: i32,
    ) -> bool {
        let Some(profile) = spell_activation::support_spell_profile(crate::spells::support::HEAL_SPELL_FAMILY, tier) else {
            return false;
        };
        let rule = spell_activation::support_spell_rule(
            crate::spells::support::HEAL_SPELL_FAMILY, tier,
            power.unwrap_or(profile.subspell_index),
        )
            .expect("Heal profile");
        if cast && *life >= 0 && mana >= profile.max_mana && profile.mana_regen == 0 {
            let mut caster = spell_activation::SpellCasterState {
                entity_index: super::PLAYER,
                mana,
                ..Default::default()
            };
            let mut holder = spell_activation::SpellActivationHolder {
                model: crate::spells::support::HEAL_SPELL_FAMILY,
                level_gate: tier as i8,
                active_value: self.active,
                activation_value: profile.word_0x30,
                mana_cost: profile.max_mana,
                ..Default::default()
            };
            if spell_activation::activate_spell(
                &mut caster,
                Some(&mut holder),
                0,
                false,
                &mut Vec::new(),
            ) {
                self.active = holder.active_value;
            }
        }
        let mut holder = SupportSpellHolder {
            active: self.active,
            duration: profile.word_0x30 as i16,
            presentation_timer: self.presentation_timer,
            mana_cost: profile.max_mana,
            castle_mana_required: profile.mana_regen,
            teleport_selector: 0,
            return_position: Position { x: 0, y: 0, z: 0 },
            rng: 0,
        };
        let mut player = SupportSpellPlayer {
            life: *life,
            max_life,
            mana,
            mana_regen: 0,
            flags: 0,
            position: Position { x: 0, y: 0, z: 0 },
            yaw: 0,
            castle_mana: None,
            color: 0,
        };
        let step = holder.step(rule, Some(&mut player), &TeleportCastles::default());
        self.active = holder.active;
        self.presentation_timer = holder.presentation_timer;
        self.pending_mana = player.mana_regen;
        *life = player.life;
        step.sound == Some(SupportSpellSound::Heal)
    }
}
