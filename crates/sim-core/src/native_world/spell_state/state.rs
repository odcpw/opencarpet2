//! Retained campaign spell and participant state.
use crate::native_world::*;

/// Campaign spell holders, pickups, player resources, and source progression.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CampaignSpellState {
    pub(in crate::native_world) mission_rewards: crate::campaign::rewards::MissionRewards,
    /// Immutable source isCaveLevel context, bound by ordinary construction.
    pub(in crate::native_world) progression_map_type: MapType,
    pub(in crate::native_world) pickups: Box<[EntitySnapshot]>,

    pub(in crate::native_world) dynamic_pickups: Vec<EntitySnapshot>,

    pub(in crate::native_world) authored_pickup_slots: BTreeMap<u16, u16>,

    pub(in crate::native_world) holders: Box<[EntitySnapshot]>,

    pub(in crate::native_world) player_mana: i32,

    pub(in crate::native_world) player_life_regen: i32,
    /// Source Type_str_164 dword_0x18D_397. The compact owner export omits
    /// this field; the full-player clear in sub_53160 initializes it to zero.
    /// Keep its one local authority beside the player-upkeep rate, never in
    /// compact spell-selector bytes at the unrelated offset 397.
    pub(in crate::native_world) player_life_regen_cooldown: i32,

    /// Source Type_str_164 word_0x24C_588, omitted from the compact player
    /// export. It counts down on living, unpaused player-upkeep visits.
    pub(in crate::native_world) player_hit_effect_cooldown: i16,

    pub(in crate::native_world) player_entity: EntitySnapshot,
    /// All source player records/entities are retained for the generic
    /// `sub_68FF0` linked-list scan.  The previous seam only kept player 0,
    /// which made a pickup silently local-only.
    pub(in crate::native_world) players: Box<[PlayerSnapshot]>,

    pub(in crate::native_world) player_entities: Box<[EntitySnapshot]>,

    pub(in crate::native_world) local_player: PlayerSnapshot,

    pub(in crate::native_world) speed_pickup_state: SpeedPickupState,

    pub(in crate::native_world) caster: SpellCasterState,

    pub(in crate::native_world) fireball: SpellActivationHolder,

    pub(in crate::native_world) possession: SpellActivationHolder,

    pub(in crate::native_world) speed: SpellActivationHolder,
    /// Reachable family-6 active lifecycle. Other new active families remain
    /// explicitly outside this bounded slice.
    pub(in crate::native_world) shield: Option<ShieldState>,
    /// Reachable family-11 active lifecycle. AI visibility consumption remains
    /// explicitly outside this bounded slice.
    pub(in crate::native_world) invisible: Option<InvisibleState>,
    pub(in crate::native_world) global_special_state: GlobalSpecialState,
    /// Reachable family-12 active lifecycle. The first-pulse effect allocation
    /// is intentionally not part of class-15/action-36; holder timing and
    /// cleanup are live.
    pub(in crate::native_world) beyond_sight: Option<BeyondSightState>,

    pub(in crate::native_world) shield_damage_mailbox: Option<ShieldDamageMailbox>,
    /// Transient player/event state consumed by the Beyond Sight first-pulse
    /// constructor. This is deliberately separate from the serialized entity
    /// record, matching the source `dword_0xA4_164x` allocation.
    pub(in crate::native_world) beyond_sight_auxiliary: PlayerEventAuxiliary,
    /// Generic source acquisition states for authored Level 2 families 6,
    /// 11, and 12.  Family-specific active lifecycles remain separate.
    pub(in crate::native_world) acquisitions: Box<[SpellHolderAcquisitionState]>,
    /// Source `OptionsSettingFlag_24 & 0x20`. `PlayerEvents_51BB0` toggles
    /// this session-global bit before the entity passes; cold
    /// `SetSpell_6D5E0` projections then force mana regeneration to zero and
    /// the holder's current mana to one. The option is runtime input, not an
    /// owner-package field.
    pub(in crate::native_world) free_spell_usage: bool,

    /// The local All spells cheat waives both personal and Castle mana.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(in crate::native_world) debug_free_casting: bool,

    /// Published v1 local-player Fireball cost, when it differs from the
    /// original package baseline. Other participants keep the source rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::native_world) local_fireball_mana_cost_override: Option<i32>,

    /// Mission publication's explicit local-player tier prices.
    #[serde(default, skip_serializing_if = "crate::level_definition::SpellManaCosts::is_empty")]
    pub(in crate::native_world) published_spell_prices: crate::level_definition::SpellManaCosts,
    /// Mission-wide effect power for ordinary carriers regardless of ownership.
    #[serde(default, skip_serializing_if = "crate::level_definition::SpellPowers::is_empty")]
    pub(in crate::native_world) published_spell_powers: crate::level_definition::SpellPowers,

    pub(in crate::native_world) persistent_spell_experience: [i32; PLAYER_SPELL_COUNT],

    pub(in crate::native_world) spell_experience: [i32; PLAYER_SPELL_COUNT],

    pub(in crate::native_world) spell_levels: [i8; PLAYER_SPELL_COUNT],
    /// Multiple jars or replacements for one family coexist in the arena.
    /// Acquisition of a secondary jar owns its state by the live source slot.
    pub(in crate::native_world) persistent_acquisitions: BTreeMap<u16, SpellHolderAcquisitionState>,
    pub(in crate::native_world) player_entity_sha256: String,
    pub(in crate::native_world) events: Vec<FlightEvent>,
    pub(in crate::native_world) pickup_events: Vec<SpellEvent>,
    /// Ordered producer outbox drained into the canonical campaign journal at
    /// the source-handler boundary. Unlike the two compatibility vectors
    /// above, this preserves cross-domain chronology and is never exposed as
    /// replay authority.
    pub(in crate::native_world) pending_effects: Vec<crate::campaign::journal::CampaignEffect>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(in crate::native_world) pending_audio_cues: BTreeMap<usize, crate::campaign::journal::CampaignAudioCue>,
    #[serde(default, skip_serializing_if = "crate::campaign::state::no_extra_participants")]
    pub(in crate::native_world) participant_spells: [Option<Box<ParticipantSpellState>>; sim_session::PARTICIPANT_SLOT_COUNT],
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::native_world) struct ParticipantSpellState {
    pub(in crate::native_world) player_mana: i32,
    pub(in crate::native_world) player_life_regen: i32,
    pub(in crate::native_world) player_life_regen_cooldown: i32,
    pub(in crate::native_world) player_hit_effect_cooldown: i16,
    pub(in crate::native_world) player_entity: EntitySnapshot,
    pub(in crate::native_world) local_player: PlayerSnapshot,
    pub(in crate::native_world) caster: SpellCasterState,
    pub(in crate::native_world) fireball: SpellActivationHolder,
    pub(in crate::native_world) possession: SpellActivationHolder,
    pub(in crate::native_world) speed: SpellActivationHolder,
    pub(in crate::native_world) shield: Option<ShieldState>,
    pub(in crate::native_world) invisible: Option<InvisibleState>,
    pub(in crate::native_world) beyond_sight: Option<BeyondSightState>,
    pub(in crate::native_world) shield_damage_mailbox: Option<ShieldDamageMailbox>,
    pub(in crate::native_world) beyond_sight_auxiliary: PlayerEventAuxiliary,
    pub(in crate::native_world) persistent_spell_experience: [i32; PLAYER_SPELL_COUNT],
    pub(in crate::native_world) spell_experience: [i32; PLAYER_SPELL_COUNT],
    pub(in crate::native_world) spell_levels: [i8; PLAYER_SPELL_COUNT],
}

impl CampaignSpellState {
    pub(in crate::native_world) fn admit_human_spells(
        &mut self,
        player: &PlayerSnapshot,
        entity: &EntitySnapshot,
    ) {
        let holder = |family: u8| {
            let slot = player.enabled_spell_holders[usize::from(family)];
            self.pickup(slot).filter(|row| slot != 0 && row.active && row.model == family)
                .map_or_else(SpellActivationHolder::default, |row| SpellActivationHolder {
                    entity_index: slot,
                    model: row.model,
                    level_gate: row.level_gate,
                    active_value: row.active_value,
                    activation_value: row.activation_value,
                    mana_cost: row.mana_cost,
                    action_marker: row.action_marker,
                })
        };
        self.participant_spells[usize::from(player.slot)] = Some(Box::new(ParticipantSpellState {
            player_mana: entity.mana,
            player_life_regen: 0,
            player_life_regen_cooldown: 0,
            player_hit_effect_cooldown: 0,
            player_entity: entity.clone(),
            local_player: player.clone(),
            caster: SpellCasterState {
                entity_index: entity.index,
                model: entity.model,
                mana: entity.mana,
                control_flags: entity.control_flags,
                player_color_index: player.player_color_index(),
                control_mode: player.visibility_mode,
            },
            fireball: holder(FIREBALL_SPELL_FAMILY),
            possession: holder(POSSESSION_SPELL_FAMILY),
            speed: holder(SPEED_SPELL_FAMILY),
            shield: None,
            invisible: None,
            beyond_sight: None,
            shield_damage_mailbox: None,
            beyond_sight_auxiliary: PlayerEventAuxiliary {
                entity_index: entity.index,
                ..Default::default()
            },
            persistent_spell_experience: player.persistent_spell_experience,
            spell_experience: player.runtime_spell_experience,
            spell_levels: player.spell_unlocked_levels,
        }));
    }

    pub(in crate::native_world) fn swap_participant_spells(&mut self, slot: usize) {
        let row = self.participant_spells[slot].as_deref_mut().expect("admitted human spell row");
        std::mem::swap(&mut self.player_mana, &mut row.player_mana);
        std::mem::swap(&mut self.player_life_regen, &mut row.player_life_regen);
        std::mem::swap(&mut self.player_life_regen_cooldown, &mut row.player_life_regen_cooldown);
        std::mem::swap(&mut self.player_hit_effect_cooldown, &mut row.player_hit_effect_cooldown);
        std::mem::swap(&mut self.player_entity, &mut row.player_entity);
        std::mem::swap(&mut self.local_player, &mut row.local_player);
        std::mem::swap(&mut self.caster, &mut row.caster);
        std::mem::swap(&mut self.fireball, &mut row.fireball);
        std::mem::swap(&mut self.possession, &mut row.possession);
        std::mem::swap(&mut self.speed, &mut row.speed);
        std::mem::swap(&mut self.shield, &mut row.shield);
        std::mem::swap(&mut self.invisible, &mut row.invisible);
        std::mem::swap(&mut self.beyond_sight, &mut row.beyond_sight);
        std::mem::swap(&mut self.shield_damage_mailbox, &mut row.shield_damage_mailbox);
        std::mem::swap(&mut self.beyond_sight_auxiliary, &mut row.beyond_sight_auxiliary);
        std::mem::swap(&mut self.persistent_spell_experience, &mut row.persistent_spell_experience);
        std::mem::swap(&mut self.spell_experience, &mut row.spell_experience);
        std::mem::swap(&mut self.spell_levels, &mut row.spell_levels);
    }

    /// Read the spell selection and resources for an admitted human slot.
    pub fn participant_spells(&self, slot: usize) -> Option<(&PlayerSnapshot, &EntitySnapshot, i32)> {
        if slot == usize::from(self.local_player.slot) {
            return Some((&self.local_player, &self.player_entity, self.player_mana));
        }
        let row = self.participant_spells.get(slot)?.as_deref()?;
        Some((&row.local_player, &row.player_entity, row.player_mana))
    }
}
