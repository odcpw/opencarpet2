use crate::campaign::source_arena::SourceArena;
use crate::native_world::CASTLE_SPELL_FAMILY;
use crate::native_world::{Mc2LiveState, MissionContentSession, PlayerSnapshot};

use crate::native_world::{
    BEYOND_SIGHT_FAMILY, FIREBALL_SPELL_FAMILY, SPELL_TIER_THRESHOLDS,
    CampaignSpellState, MapType, Mc2Simulation, NativeWorldError, PLAYER_SPELL_COUNT,
    Result, SOURCE_SPELL_INDEX_MAP,
};
use std::collections::BTreeSet;

impl Mc2Simulation {
    pub(crate) fn bank_carried_spell_experience(
        &self,
        family: u8,
        persistent: i32,
        runtime: i32,
    ) -> i32 {
        if family == 25 && self.canonical_terrain().map_type() != MapType::Cave {
            return persistent;
        }
        persistent
            .wrapping_add(runtime)
            .min(SPELL_TIER_THRESHOLDS[usize::from(family)][2])
    }

    /// sub_6DB50(1, 0) runs before an objective-complete retry. It visits
    /// every family, banks only source-enabled/known families, and recomputes
    /// levels even for families whose XP is not banked.
    pub(crate) fn retry_completion_spell_progression(&self) -> Vec<CarriedSpellProgress> {
        let player = self.shared_spells().local_player();
        (0..PLAYER_SPELL_COUNT)
            .map(|family| {
                let thresholds = SPELL_TIER_THRESHOLDS[family];
                let base = player.persistent_spell_experience[family];
                let runtime = if family == 2 {
                    player.runtime_spell_experience[family].min(7)
                } else {
                    player.runtime_spell_experience[family]
                };
                let total = base.wrapping_add(runtime);
                let eligible = (player.spell_enabled_flags[family] != 0
                    || player.enabled_spell_holders[family] != 0)
                    && (family != 25 || self.canonical_terrain().map_type() == MapType::Cave);
                CarriedSpellProgress {
                    family: family as u8,
                    persistent_experience: if eligible {
                        self.bank_carried_spell_experience(family as u8, base, runtime)
                    } else {
                        base
                    },
                    runtime_experience: 0,
                    unlocked_tier: thresholds
                        .iter()
                        .rposition(|threshold| total >= *threshold)
                        .unwrap_or(0) as i8,
                    selected_tier: 0,
                }
            })
            .collect()
    }

    /// `sub_6E0D0` writes learned history and threshold+1, then the same
    /// `sub_6DB50(1, 0)` visit recomputes tiers and banks eligible families.
    /// The next `InitialiseSpells` clears the runtime buffer and selection.
    pub(crate) fn final_victory_spell_progression(&self) -> Vec<CarriedSpellProgress> {
        let player = self.shared_spells().local_player();
        (0..PLAYER_SPELL_COUNT)
            .map(|family| {
                let thresholds = SPELL_TIER_THRESHOLDS[family];
                let base = thresholds[2].wrapping_add(1);
                let runtime = if family == 2 {
                    player.runtime_spell_experience[family].min(7)
                } else {
                    player.runtime_spell_experience[family]
                };
                let total = base.wrapping_add(runtime);
                let unlocked_tier = thresholds
                    .iter()
                    .rposition(|threshold| total >= *threshold)
                    .unwrap_or(0) as i8;
                CarriedSpellProgress {
                    family: family as u8,
                    persistent_experience: self.bank_carried_spell_experience(
                        family as u8,
                        base,
                        runtime,
                    ),
                    runtime_experience: 0,
                    unlocked_tier,
                    selected_tier: 0,
                }
            })
            .collect()
    }

    pub(crate) fn unlock_debug_spell_tiers(&mut self, families: &[u8], free_casting: bool) -> Result<()> {
        let shared = &mut self.session.state.live.shared_spells;
        shared.debug_free_casting |= free_casting;
        let player = shared.local_player();
        // XP awards recalculate tiers. Back the unlock with the real top
        // threshold and keep the current hand selections and earned XP.
        let entries: Vec<_> = families.iter().map(|&family| {
            let i = usize::from(family);
            CarriedSpellProgress {
                family,
                persistent_experience: player.persistent_spell_experience[i].max(SPELL_TIER_THRESHOLDS[i][2]),
                runtime_experience: player.runtime_spell_experience[i],
                unlocked_tier: 2,
                selected_tier: player.family_selected_tiers[i].clamp(0, 2),
            }
        }).collect();
        self.apply_carried_spell_progression(&entries)
    }

    pub(crate) fn apply_carried_spell_progression(
        &mut self,
        entries: &[CarriedSpellProgress],
    ) -> Result<()> {
        let mut seen = BTreeSet::new();
        for entry in entries {
            if usize::from(entry.family) >= PLAYER_SPELL_COUNT
                || !seen.insert(entry.family)
                || !(0..=2).contains(&entry.unlocked_tier)
                || !(0..=entry.unlocked_tier).contains(&entry.selected_tier)
            {
                return Err(NativeWorldError::new("invalid carried spell progression"));
            }
        }
        if entries.is_empty() {
            return Ok(());
        }
        let live = &mut self.session.state.live;
        let mut player = live.shared_spells.local_player.clone();
        for entry in entries {
            let family = usize::from(entry.family);
            player.persistent_spell_experience[family] = entry.persistent_experience;
            player.runtime_spell_experience[family] = entry.runtime_experience;
            player.spell_unlocked_levels[family] = entry.unlocked_tier;
            player.family_selected_tiers[family] = entry.selected_tier;
            player.record[60 + family * 4..64 + family * 4]
                .copy_from_slice(&entry.persistent_experience.to_le_bytes());
            player.record[164 + family * 4..168 + family * 4]
                .copy_from_slice(&entry.runtime_experience.to_le_bytes());
            player.record[502 + family] = entry.unlocked_tier.cast_unsigned();
            player.record[528 + family] = entry.selected_tier.cast_unsigned();
            if player.left_spell_slot_raw == i16::from(entry.family) {
                player.left_subspell_index = entry.selected_tier;
                player.record[558] = entry.selected_tier.cast_unsigned();
            }
            if player.right_spell_slot_raw == i16::from(entry.family) {
                player.right_subspell_index = entry.selected_tier;
                player.record[559] = entry.selected_tier.cast_unsigned();
            }
            if SOURCE_SPELL_INDEX_MAP.get(usize::from(player.selected_spell_ui_index))
                == Some(&entry.family)
            {
                player.selected_subspell_index = entry.selected_tier;
                player.record[562] = entry.selected_tier.cast_unsigned();
            }
            let profile = live
                .source_spell_profile(
                    entry.family,
                    entry.selected_tier.cast_unsigned(),
                    player.entity_index,
                )
                .ok_or_else(|| {
                    NativeWorldError::new("carried progression has no physical profile")
                })?;
            if let Some(holder) = live
                .shared_spells
                .pickup_mut(player.enabled_spell_holders[family])
            {
                holder.apply_nyphur_spell_profile(profile, entry.selected_tier.cast_unsigned());
                let holder = holder.clone();
                live.arena.entities[usize::from(holder.index)].clone_from(&holder);
                if holder.active_value == 0 {
                    live.shared_spells.bind_cold_holder_lifecycle(&holder, &player);
                }
            }
        }
        for target in live
            .shared_spells
            .players
            .iter_mut()
            .chain(live.core.players.iter_mut())
        {
            if target.entity_index == player.entity_index {
                target.left_subspell_index = player.left_subspell_index;
                target.right_subspell_index = player.right_subspell_index;
                target.selected_subspell_index = player.selected_subspell_index;
                target.record[558..560].copy_from_slice(&player.record[558..560]);
                target.record[562] = player.record[562];
                for entry in entries {
                    let family = usize::from(entry.family);
                    target.persistent_spell_experience[family] = entry.persistent_experience;
                    target.record[60 + family * 4..64 + family * 4]
                        .copy_from_slice(&entry.persistent_experience.to_le_bytes());
                    target.sync_spell_progression_family_from(&player, family);
                }
            }
        }
        live.shared_spells.persistent_spell_experience = player.persistent_spell_experience;
        live.shared_spells.spell_experience = player.runtime_spell_experience;
        live.shared_spells.spell_levels = player.spell_unlocked_levels;
        live.shared_spells.local_player = player;
        self.sync_spell_fire_context();
        self.session.rebase();
        Ok(())
    }

    pub(crate) fn apply_carried_spell_families(
        &mut self,
        families: &[u8],
        selected_family: Option<u8>,
    ) -> Result<()> {
        self.install_learned_spell_families(families, selected_family)?;
        // Mission entry seals the new holders into the reset baseline.
        self.session.rebase();
        Ok(())
    }

    pub(crate) fn install_learned_spell_families(
        &mut self,
        families: &[u8],
        selected_family: Option<u8>,
    ) -> Result<()> {
        let mut seen = BTreeSet::new();
        if families
            .iter()
            .any(|family| usize::from(*family) >= PLAYER_SPELL_COUNT || !seen.insert(*family))
        {
            return Err(NativeWorldError::new(
                "carried spell families are duplicated or out of range",
            ));
        }
        if selected_family.is_some_and(|family| !seen.contains(&family)) {
            return Err(NativeWorldError::new(
                "carried selected spell is not acquired",
            ));
        }

        fn holder_is_valid(
            shared_spells: &CampaignSpellState,
            owner_entity_index: u16,
            family: u8,
            holder_index: u16,
        ) -> bool {
            shared_spells
                .pickups()
                .iter()
                .chain(shared_spells.holders())
                .chain(shared_spells.dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .is_some_and(|holder| {
                    holder.active
                        && holder.class == 15
                        && holder.model == family
                        && holder.source_spell_parent_entity_index() == owner_entity_index
                })
        }

        let local_player = self.session.state.live.shared_spells.local_player.clone();
        let mut missing = Vec::new();
        for &family in families {
            let holder_index = local_player.enabled_spell_holders[usize::from(family)];
            if holder_index == 0 {
                missing.push((family, 0));
            } else if !holder_is_valid(
                &self.session.state.live.shared_spells,
                local_player.entity_index,
                family,
                holder_index,
            ) {
                return Err(NativeWorldError::new(format!(
                    "destination spell family {family} has an invalid local holder relation"
                )));
            }
        }
        {
            let live = &mut self.session.state.live;
            if families.contains(&2) {
                for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints()? {
                    if !live.arena.objects.has_castle_stage_footprint(stage)
                        && !live
                            .arena
                            .objects
                            .set_castle_stage_footprint(stage, footprint)
                    {
                        return Err(NativeWorldError::new(format!(
                            "qualified carried Castle stage-{stage} footprint was rejected"
                        )));
                    }
                }
            }
            let first_new_holder = live.shared_spells.dynamic_pickups.len();
            live.shared_spells
                .materialize_carried_spell_families(&mut live.arena.objects, &missing)?;
            for holder in &live.shared_spells.dynamic_pickups[first_new_holder..] {
                live.arena.entities[usize::from(holder.index)].clone_from(holder);
                crate::world::effects::sync_position(
                    &mut live.arena,
                    &mut live.terrain,
                    holder.index,
                    holder.position,
                    holder.active,
                    holder.drawing_disabled(),
                )
                .map_err(NativeWorldError::new)?;
            }
            if missing
                .iter()
                .any(|(family, _)| *family == BEYOND_SIGHT_FAMILY)
            {
                live.player_visibility
                    .bind_beyond_sight(&live.arena, &live.shared_spells.local_player);
            }
        }

        // InitialiseSpells retains the learned 0x3E9 flags but clears the
        // per-mission 0x403 acquisition flags. Holder identities are rebuilt.
        {
            let shared = &mut self.session.state.live.shared_spells;
            for &family in families {
                let index = usize::from(family);
                shared.local_player.spell_enabled_flags[index] = 1;
                shared.local_player.acquired_spell_flags[index] = 0;
                shared.local_player.record[450 + index] = 1;
                shared.local_player.record[476 + index] = 0;
                for state in shared
                    .acquisitions
                    .iter_mut()
                    .filter(|state| state.family == family)
                {
                    state.learned = 0;
                }
            }
            for player in &mut shared.players {
                if player.entity_index == shared.local_player.entity_index {
                    player.clone_from(&shared.local_player);
                }
            }
        }
        let shared_players = self.session.state.live.shared_spells.players().to_vec();
        for player in &mut self.session.state.live.core.players {
            if let Some(source_player) = shared_players
                .iter()
                .find(|source_player| source_player.entity_index == player.entity_index)
            {
                player.sync_spell_acquisition_from(source_player);
                player.spell_enabled_flags = source_player.spell_enabled_flags;
                player.record[450..476].copy_from_slice(&source_player.record[450..476]);
            }
        }
        if let Some(family) = selected_family {
            let ui_index = SOURCE_SPELL_INDEX_MAP
                .iter()
                .position(|candidate| *candidate == family)
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "carried spell family {family} has no source UI selector"
                    ))
                })?;
            let ui_index = u8::try_from(ui_index)
                .map_err(|_| NativeWorldError::new("carried spell UI selector does not fit u8"))?;
            let local_entity = self
                .session
                .state
                .live
                .shared_spells
                .local_player
                .entity_index;
            let holder_index = self
                .session
                .state
                .live
                .shared_spells
                .local_player
                .enabled_spell_holders[usize::from(family)];
            if holder_index == 0
                || !holder_is_valid(
                    &self.session.state.live.shared_spells,
                    local_entity,
                    family,
                    holder_index,
                )
            {
                return Err(NativeWorldError::new(format!(
                    "carried selected family {family} has no valid local holder"
                )));
            }
            let local_index = self
                .session
                .state
                .live
                .shared_spells
                .players()
                .iter()
                .position(|player| player.entity_index == local_entity)
                .ok_or_else(|| NativeWorldError::new("carried spell local player is absent"))?;
            {
                let player = &mut self.session.state.live.shared_spells.players[local_index];
                player.selected_spell_ui_index = ui_index;
                player.record[561] = ui_index;
                self.session.state.live.shared_spells.local_player = player.clone();
            }
            let player = self
                .session
                .state
                .live
                .core
                .players
                .iter_mut()
                .find(|player| player.entity_index == local_entity)
                .ok_or_else(|| NativeWorldError::new("canonical carried-spell player is absent"))?;
            player.selected_spell_ui_index = ui_index;
            player.record[561] = ui_index;
        }
        self.sync_spell_fire_context();
        Ok(())
    }

    pub(crate) fn bind_published_spell_powers(
        &mut self,
        powers: &crate::level_definition::SpellPowers,
    ) -> Result<()> {
        if powers.is_empty() {
            return Ok(());
        }
        let slots = self.session.state.live.shared_spells.bind_published_spell_powers(powers.clone());
        for slot in slots {
            self.commit_imported_spell_source_projection(slot)?;
        }
        self.sync_spell_fire_context();
        Ok(())
    }

    /// Bind published prices before the first visit, preserving imported timers and powers.
    pub(crate) fn bind_published_spell_prices(
        &mut self,
        prices: &crate::level_definition::SpellManaCosts,
    ) -> Result<()> {
        if prices.is_empty() {
            return Ok(());
        }
        let live = &mut self.session.state.live;
        let local = live.shared_spells.local_player.clone();
        live.shared_spells.bind_published_spell_prices(prices.clone());
        for (family, slot) in local.enabled_spell_holders.into_iter().enumerate() {
            if slot == 0 {
                continue;
            }
            let family = family as u8;
            let kind = crate::campaign::mc2_spell_catalog::mc2_spell_kind_for_family(family)
                .expect("local spell family has a catalog binding");
            let holder = self
                .session
                .state
                .live
                .shared_spells
                .pickup(slot)
                .ok_or_else(|| NativeWorldError::new("published spell holder is missing"))?;
            let Some(tier) = crate::spell_activation::applied_spell_tier(holder.level_gate) else {
                continue;
            };
            if prices.get(kind, tier).is_none() {
                continue;
            }
            if !holder.active || holder.class != 15 || holder.model != family
                || holder.source_spell_parent_entity_index() != local.entity_index
            {
                return Err(NativeWorldError::new("published spell holder lost its local owner"));
            }
            let live = &mut self.session.state.live;
            let profile = live.source_spell_profile(family, tier, local.entity_index)
                .expect("validated local spell tier");
            let holder = live.shared_spells.pickup_mut(slot).expect("validated holder");
            holder.max_mana = profile.max_mana;
            holder.mana_cost = profile.max_mana;
            holder.mana = profile.mana;
            holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
            holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
            live.shared_spells.sync_typed_spell_profile_from_holder(slot);
            self.commit_imported_spell_source_projection(slot)?;
        }
        self.sync_spell_fire_context();
        Ok(())
    }

    /// Bind the immutable definition value to every live carrier used by the
    /// ordinary local-player Fireball activation and first-pulse source
    /// callback. The private holder relation is package-derived; no source
    /// slot is accepted from the semantic definition.
    pub(crate) fn bind_local_player_fireball_mana_cost(&mut self, mana_cost: i32) -> Result<()> {
        if mana_cost < 0 {
            return Err(NativeWorldError::new(
                "local-player Fireball mana cost must be nonnegative",
            ));
        }
        let local_player = self.session.state.live.shared_spells.local_player.clone();
        let holder_index = local_player.enabled_spell_holders[usize::from(FIREBALL_SPELL_FAMILY)];
        if holder_index == 0 {
            return Err(NativeWorldError::new(
                "package declares a Fireball cost without a local-player family-zero holder",
            ));
        }
        let expected_parent = local_player.entity_index;
        let imported = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(holder_index))
            .filter(|row| {
                row.active
                    && row.index == holder_index
                    && row.class == 15
                    && row.model == FIREBALL_SPELL_FAMILY
                    && row.action == 0
                    && row.source_spell_parent_entity_index() == expected_parent
            })
            .cloned()
            .ok_or_else(|| {
                NativeWorldError::new(
                    "local-player Fireball holder lost its imported source identity",
                )
            })?;
        let imported_raw = i32::from_le_bytes(
            imported.record[144..148]
                .try_into()
                .expect("Fireball holder max-mana extent"),
        );
        let holder = self
            .session
            .state
            .live
            .shared_spells
            .pickup(holder_index)
            .filter(|row| {
                row.active
                    && row.class == 15
                    && row.model == FIREBALL_SPELL_FAMILY
                    && row.action == 0
                    && row.source_spell_parent_entity_index() == expected_parent
            })
            .cloned()
            .ok_or_else(|| {
                NativeWorldError::new(
                    "local-player Fireball holder lost its typed source projection",
                )
            })?;
        let holder_raw = i32::from_le_bytes(
            holder.record[144..148]
                .try_into()
                .expect("Fireball holder max-mana extent"),
        );
        let tier = crate::spell_activation::applied_spell_tier(holder.level_gate)
            .ok_or_else(|| NativeWorldError::new("local-player Fireball holder has invalid tier"))?;
        let source_cost = self.session.state.live
            .source_spell_profile(FIREBALL_SPELL_FAMILY, tier, expected_parent)
            .expect("validated Fireball tier")
            .max_mana;
        if [
            imported.max_mana,
            imported.mana_cost,
            imported_raw,
            holder.max_mana,
            holder.mana_cost,
            holder_raw,
            self.session.state.live.shared_spells.fireball.mana_cost,
        ]
        .into_iter()
        .any(|value| value != source_cost)
        {
            return Err(NativeWorldError::new(
                "local-player Fireball holder package-default mirrors diverged from its source tier",
            ));
        }
        let context_cost = self
            .session
            .state
            .live
            .core
            .context
            .spell_fire
            .as_ref()
            .and_then(|fire| {
                fire.holders
                    .iter()
                    .find(|row| row.entity_index == holder_index)
            })
            .map(|row| row.mana_cost)
            .ok_or_else(|| {
                NativeWorldError::new("local-player Fireball command projection is absent")
            })?;
        if context_cost != source_cost {
            return Err(NativeWorldError::new(
                "local-player Fireball command projection diverged from its package default",
            ));
        }

        self.session
            .state
            .live
            .shared_spells
            .bind_local_fireball_mana_cost(Some(mana_cost));
        let profile = self
            .session
            .state
            .live
            .source_spell_profile(FIREBALL_SPELL_FAMILY, tier, expected_parent)
            .expect("validated local Fireball profile");
        let authoritative = self
            .session
            .state
            .live
            .shared_spells
            .pickup_mut(holder_index)
            .expect("validated Fireball holder remains present");
        authoritative.max_mana = profile.max_mana;
        authoritative.mana_cost = profile.max_mana;
        authoritative.mana = profile.mana;
        authoritative.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
        authoritative.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
        self.session.state.live.shared_spells.fireball.mana_cost = profile.max_mana;
        self.commit_imported_spell_source_projection(holder_index)?;
        self.sync_spell_fire_context();
        self.session.rebase();
        Ok(())
    }

    pub(crate) fn bind_fireball_launch_sound(&mut self, source_sound_id: u16) {
        self.session.state.live.fireball_launch_sound_id = source_sound_id;
        self.session.rebase();
    }

    pub(crate) fn apply_speed_multipliers(&mut self, values: [i32; 3]) {
        std::sync::Arc::make_mut(&mut self.session.definition).bind_speed_multipliers(values);
    }

    /// Bind this typed property during construction, before publication of
    /// the session's generation and immutable rule identity.
    pub(crate) fn apply_possession_projectile_speed(&mut self, speed: i16) {
        let mut properties = self.session.definition.possession_properties;
        properties.projectile_speed = speed;
        std::sync::Arc::make_mut(&mut self.session.definition)
            .bind_possession_properties(properties);
    }

    pub(crate) fn apply_fireball_projectile_speed(&mut self, speed: i16) {
        let mut properties = self.session.definition.fireball_properties;
        properties.projectile_speed = speed;
        std::sync::Arc::make_mut(&mut self.session.definition).bind_fireball_properties(properties);
    }

    /// Bind an immutable Morph product table before exposing this session.
    pub(crate) fn apply_morph_properties(
        &mut self,
        properties: crate::level_definition::MorphProperties,
    ) -> Result<()> {
        std::sync::Arc::make_mut(&mut self.session.definition)
            .bind_morph_properties(properties)
            .map_err(NativeWorldError::new)
    }

    /// Bind the immutable compiled Goat policy to the package-decoded
    /// behavior configuration before the session generation is exposed.
    pub(crate) fn bind_enemy_goat_policy(
        &mut self,
        binding: crate::game_definition::DefinitionGoatPolicyBinding,
    ) {
        let package_config = self.session.state.live.goats.behavior_config();
        self.session
            .state
            .live
            .goats
            .replace_behavior_config(binding.apply(package_config));
        self.session.rebase();
    }
}

pub(crate) struct CarriedSpellProgress {
    pub family: u8,
    pub persistent_experience: i32,
    pub runtime_experience: i32,
    pub unlocked_tier: i8,
    pub selected_tier: i8,
}

/// `sub_574A0` scans the remaining authored spell rows after group zero has
/// been consumed, excluding families already enabled or retained as learned.
pub(super) fn source_spell_census(
    mission: &MissionContentSession,
    player: &PlayerSnapshot,
    consumed: &BTreeSet<u16>,
) -> [bool; 26] {
    let mut available = [false; 26];
    for feature in mission.authored_features() {
        let Ok(family) = usize::try_from(feature.subtype) else {
            continue;
        };
        if feature.index != 0
            && feature.kind == 15
            && feature.activation_group != 0
            && !consumed.contains(&feature.index)
            && family < available.len()
            && player.enabled_spell_holders[family] == 0
            && player.spell_enabled_flags[family] == 0
        {
            available[family] = true;
        }
    }
    available
}

/// sub6D8B0 accepts a human wizard owner. Keep all player projections at
/// the same progression boundary as the source hit award. A counted award
/// adds its signed amount once, then performs one source tier visit.
pub(super) fn award_source_spell_experience(
    live: &mut Mc2LiveState,
    owner: u16,
    family: u8,
    amount: i32,
) {
    if !live.shared_spells.mission_rewards().allows_experience()
        || !live
            .arena
            .entities
            .get(usize::from(owner))
            .is_some_and(|row| row.active && row.class == 3 && row.model == 0)
        || !live
            .shared_spells
            .players
            .iter()
            .any(|player| player.entity_index == owner)
    {
        return;
    }
    if family == CASTLE_SPELL_FAMILY {
        live.refresh_castle_spell_profile(owner, false, None);
    }
    award_family_spell_experience(
        &live.arena,
        &mut live.shared_spells,
        &mut live.core.players,
        live.core.context.spell_fire.as_mut(),
        owner,
        family,
        amount,
    );
}

pub(super) fn publish_spell_progression(live: &mut Mc2LiveState, owner: u16, family: u8) {
    publish_family_spell_progression(
        &live.shared_spells,
        &mut live.core.players,
        live.core.context.spell_fire.as_mut(),
        owner,
        family,
    );
}

pub(in crate::native_world) fn award_family_spell_experience(
    arena: &SourceArena,
    shared: &mut CampaignSpellState,
    players: &mut [PlayerSnapshot],
    fire: Option<&mut crate::SpellFireContext>,
    owner: u16,
    family: u8,
    amount: i32,
) {
    // NewEvent marks the raw player active;57F20 clears class with active.
    // A typed replacement cannot inherit that old human packet's reward.
    if owner == 0
        || !shared.mission_rewards().allows_experience()
        || arena.objects.live_arena_cursor_row(owner).is_some()
        || !arena
            .entities
            .get(usize::from(owner))
            .is_some_and(|row| row.active && row.class == 3 && row.model == 0)
        || !shared
            .players
            .iter()
            .any(|player| player.entity_index == owner)
    {
        return;
    }
    // sub_6D8B0 takes a signed source word, even when a producer counts
    // damage hits in an unsigned or wider accumulator.
    shared.award_spell_experience(owner, family, i32::from(amount as i16));
    publish_family_spell_progression(shared, players, fire, owner, family);
}

pub(in crate::native_world) fn publish_family_spell_progression(
    shared: &CampaignSpellState,
    players: &mut [PlayerSnapshot],
    mut fire: Option<&mut crate::SpellFireContext>,
    owner: u16,
    family: u8,
) {
    shared.publish_spell_progression_family(players, fire.as_deref_mut(), owner, family);
    if family != CASTLE_SPELL_FAMILY {
        // sub_6D9C0 also caps Castle experience during every family visit.
        shared.publish_spell_progression_family(players, fire, owner, CASTLE_SPELL_FAMILY);
    }
}
