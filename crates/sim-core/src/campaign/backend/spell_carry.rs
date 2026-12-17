use super::{
    Arc,
    CampaignSession,
    Mc2CampaignBackend,
    Mc2SemanticSpellCarry,
    Mc2SemanticSpellProgress,
    mc2_spell_family,
    mc2_spell_kind_for_family,
    spells,
    SOURCE_SPELL_INDEX_MAP,
};
#[cfg(test)]
use super::SpellKind;

impl Mc2CampaignBackend {
    pub(super) fn semantic_spell_carry(
        &self,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        Self::semantic_spell_carry_from_campaign(&self.campaign)
    }

    pub(super) fn transition_spell_carry(
        &self,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        let mut carry = self.semantic_spell_carry()?;
        // Victory calls sub_6DB50(1, 0): bank the earned total, capped at
        // the last source threshold. New player construction clears the
        // mission XP buffer and sub_5CF40 resets selected subspells, not
        // SpellLevels or the learned family flags.
        for progress in &mut carry.progression {
            let family = mc2_spell_family(progress.spell).expect("exported semantic family");
            if carry.acquired.contains(&progress.spell) {
                progress.persistent_experience =
                    self.campaign.simulation().bank_carried_spell_experience(
                        family,
                        progress.persistent_experience,
                        progress.runtime_experience,
                    );
            }
            progress.runtime_experience = 0;
            progress.selected_tier = 0;
        }
        Ok(carry)
    }

    pub(super) fn final_victory_spell_carry(
        &self,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        let mut carry = self.semantic_spell_carry()?;
        let progression = self.campaign.simulation().final_victory_spell_progression();
        carry.acquired.clear();
        carry.progression.clear();
        for row in progression {
            let spell = mc2_spell_kind_for_family(row.family).ok_or_else(|| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: format!("final reward family {} has no semantic spell", row.family),
                }
            })?;
            carry.acquired.push(spell);
            carry.progression.push(Mc2SemanticSpellProgress {
                spell,
                persistent_experience: row.persistent_experience,
                runtime_experience: row.runtime_experience,
                unlocked_tier: row.unlocked_tier,
                selected_tier: row.selected_tier,
            });
        }
        Ok(carry)
    }

    pub(super) fn initial_semantic_spell_carry(
        &self,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        // The loader installs this carrier before replaying the first command.
        // Selection and acquisitions made by those commands belong only to the
        // live campaign. Saving them here changes the replay's reset baseline.
        Self::semantic_spell_carry_from_campaign(&self.package_campaign)
    }

    /// sub_53160 preserves live hand marks through the next player reset even
    /// when the abandoned level does not bank its acquisitions or experience.
    pub(super) fn abandoned_spell_carry(
        &self,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        let mut carry = self.initial_semantic_spell_carry()?;
        carry.hand_marks = self.campaign.simulation()
            .shared_spells().local_player().spell_hand_eligibility;
        Ok(carry)
    }

    pub(super) fn semantic_spell_carry_from_campaign(
        campaign: &CampaignSession,
    ) -> Result<Mc2SemanticSpellCarry, crate::game_runtime::RuntimeTransitionError> {
        let shared = campaign.simulation().shared_spells();
        let player = shared.local_player();
        let mut acquired = Vec::new();
        let mut progression = Vec::new();
        for (family, holder_index) in player.enabled_spell_holders.iter().copied().enumerate() {
            let index = family;
            if holder_index == 0
                && player.spell_enabled_flags[index] == 0
                && player.acquired_spell_flags[index] == 0
            {
                continue;
            }
            let family = u8::try_from(family).expect("player spell family index fits u8");
            let kind = mc2_spell_kind_for_family(family).ok_or_else(|| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: format!(
                        "local acquired holder family {family} has no closed semantic spell kind"
                    ),
                }
            })?;
            // CollectLevelStats_5C530 unions the persistent flag, mission
            // acquisition and nonzero A4 value without dereferencing A4.
            // Grounded death leaves the source sentinel 1 after releasing
            // the physical holder. InitialiseSpells recreates learned spells
            // on the next entry; casting/selection still require a live holder.
            acquired.push(kind);
        }
        for family in 0..player.enabled_spell_holders.len() {
            if player.persistent_spell_experience[family] == 0
                && player.runtime_spell_experience[family] == 0
                && player.spell_unlocked_levels[family] == 0
                && player.family_selected_tiers[family] == 0
            {
                continue;
            }
            let spell = mc2_spell_kind_for_family(family as u8).ok_or_else(|| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: format!("spell progression family {family} has no semantic binding"),
                }
            })?;
            progression.push(Mc2SemanticSpellProgress {
                spell,
                persistent_experience: player.persistent_spell_experience[family],
                runtime_experience: player.runtime_spell_experience[family],
                unlocked_tier: player.spell_unlocked_levels[family],
                selected_tier: player.family_selected_tiers[family],
            });
        }
        let selected = SOURCE_SPELL_INDEX_MAP
            .get(usize::from(player.selected_spell_ui_index))
            .filter(|family| spells::acquired_holder(shared, **family).is_some())
            .and_then(|family| mc2_spell_kind_for_family(*family))
            .filter(|kind| acquired.contains(kind));
        Ok(Mc2SemanticSpellCarry {
            acquired,
            selected,
            progression,
            hand_marks: player.spell_hand_eligibility,
        })
    }

    pub(super) fn apply_semantic_spell_carry(
        &mut self,
        carry: &Mc2SemanticSpellCarry,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        self.apply_semantic_spell_carry_at_entry(carry, true)
    }

    pub(super) fn apply_semantic_spell_carry_at_entry(
        &mut self,
        carry: &Mc2SemanticSpellCarry,
        rebind_placements: bool,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        carry.validate()?;
        // Replay saves retain the semantic entry spell state, while a
        // freshly opened bound package may already contain that exact state.
        // Treat an equivalent installation as observationally inert: the
        // materializer seals a new reset baseline, which is correct for real
        // cross-level additions but would otherwise change an unchanged
        // package's canonical state receipt before replay begins.
        let current = self.semantic_spell_carry()?;
        let rebind_placements = rebind_placements
            && self.campaign.definition().level_definition()
                != self.package_campaign.definition().level_definition();
        if current.acquired == carry.acquired
            && current.selected == carry.selected
            && (carry.progression.is_empty() || current.progression == carry.progression)
            && current.hand_marks == carry.hand_marks
        {
            self.rebind_carried_placements = rebind_placements;
            return Ok(());
        }
        let mut families = carry
            .acquired
            .iter()
            .map(|kind| {
                mc2_spell_family(*kind).ok_or_else(|| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: format!(
                            "carried semantic spell {} has no closed MC2 family",
                            kind.as_str()
                        ),
                    }
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        // sub_5CF40 allocates in family-number order, independent of the
        // serialized semantic vector's ordering. Preserve replay slot/RNG identity.
        families.sort_unstable();
        if families.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "carried spell families are duplicated".to_owned(),
                },
            );
        }
        let selected_family = carry
            .selected
            .map(|kind| {
                mc2_spell_family(kind).ok_or_else(|| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: format!(
                            "carried selected spell {} has no closed MC2 family",
                            kind.as_str()
                        ),
                    }
                })
            })
            .transpose()?;
        let apply = |campaign: &mut CampaignSession, entry_definition| {
            let progression = carry
                .progression
                .iter()
                .map(|entry| {
                    Ok(crate::native_world::CarriedSpellProgress {
                        family: mc2_spell_family(entry.spell).ok_or_else(|| {
                            crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                                message: "carried progression has no MC2 spell family".to_owned(),
                            }
                        })?,
                        persistent_experience: entry.persistent_experience,
                        runtime_experience: entry.runtime_experience,
                        unlocked_tier: entry.unlocked_tier,
                        selected_tier: entry.selected_tier,
                    })
                })
                .collect::<Result<Vec<_>, crate::game_runtime::RuntimeTransitionError>>()?;
            // InitialiseSpells admits learned families before any map-start
            // allocation. Rebuild that unpublished entry rather than keeping
            // the destination's direct-entry StartingSpells or their RNG use.
            let selected = campaign
                .rebuild_for_spell_carry_from(entry_definition, &families, selected_family)
                .and_then(|selected| {
                    campaign
                        .simulation_mut()
                        .apply_carried_spell_progression(&progression)?;
                    campaign.simulation_mut().install_retry_hand_marks(carry.hand_marks)?;
                    Ok(selected)
                })
                .map_err(|error| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: format!("cannot apply semantic spell carry: {error}"),
                    }
                })?;
            Ok::<_, crate::game_runtime::RuntimeTransitionError>(selected)
        };
        let mut campaign = self.campaign.clone();
        let mut package_campaign = self.package_campaign.clone();
        let package_definition = Arc::clone(&package_campaign.definition);
        // The continuation rebuilds frame zero from owner records. Compare
        // against those same records when applying the published placements.
        let entry_definition = if rebind_placements {
            Arc::clone(&package_definition)
        } else {
            Arc::clone(&campaign.definition)
        };
        let selected_family = apply(&mut campaign, entry_definition)?;
        apply(&mut package_campaign, package_definition)?;
        if let Some(binding) = self.goat_policy_binding {
            campaign.apply_enemy_goat_policy(binding);
        }
        if let Some(binding) = self.fireball_binding
            && let Some(binding) = binding.changed_from(&self.package_base).map_err(|error| {
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message: error.to_string() }
            })?
        {
            campaign
                .apply_local_player_fireball_mana_cost(binding.mana_cost())
                .map_err(|error| {
                    crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                        message: format!("cannot reapply carried Fireball binding: {error}"),
                    }
                })?;
        }
        if let Some(binding) = self.speed_binding {
            campaign.apply_speed_multipliers(binding.multipliers());
        }
        campaign.apply_fireball_launch_sound(self.campaign.simulation().fireball_launch_sound_id);
        let installed = Self::semantic_spell_carry_from_campaign(&campaign)?;
        if installed.acquired.len() != carry.acquired.len()
            || !carry
                .acquired
                .iter()
                .all(|kind| installed.acquired.contains(kind))
            || installed.selected != selected_family.and_then(mc2_spell_kind_for_family)
            || installed.hand_marks != carry.hand_marks
            || carry.progression.iter().any(|entry| {
                let family =
                    usize::from(mc2_spell_family(entry.spell).expect("validated carry family"));
                let player = campaign.simulation().shared_spells().local_player();
                player.persistent_spell_experience[family] != entry.persistent_experience
                    || player.runtime_spell_experience[family] != entry.runtime_experience
                    || player.spell_unlocked_levels[family] != entry.unlocked_tier
                    || player.family_selected_tiers[family] != entry.selected_tier
            })
        {
            return Err(
                crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                    message: "semantic spell carry did not survive candidate installation"
                        .to_owned(),
                },
            );
        }
        self.campaign = campaign;
        self.package_campaign = package_campaign;
        self.rebind_carried_placements = rebind_placements;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn install_semantic_spell_carry_for_test(
        &mut self,
        acquired: Vec<SpellKind>,
        selected: Option<SpellKind>,
    ) -> Result<(), crate::game_runtime::RuntimeTransitionError> {
        self.apply_semantic_spell_carry(&Mc2SemanticSpellCarry {
            acquired,
            selected,
            progression: Vec::new(),
            hand_marks: [0; 26],
        })
    }

    #[cfg(test)]
    pub(crate) fn semantic_spell_state_for_test(
        &self,
    ) -> Result<(Vec<SpellKind>, Option<SpellKind>), crate::game_runtime::RuntimeTransitionError>
    {
        let carry = self.semantic_spell_carry()?;
        Ok((carry.acquired, carry.selected))
    }

}
