//! Save and restore the campaign menu's frontier, selected publication and player carry.

use super::{
    GameDefinition, GlobalSpecialState, MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES, Mc2CampaignBackend,
    Mc2CampaignReplaySaveError, Mc2PendingSpellCarry, Mc2RuntimePackageResolver,
    Mc2SemanticSpellCarry, SemanticLevelId, SourceProcessContext, StoredDisplaySettings,
    hand_flash_is_zero, hex_digest,
};
use crate::game_runtime::{
    CampaignMenuPhase, CampaignSaveState, GameRuntime, RuntimeGuard, RuntimeIdentity, RuntimeMode,
    RuntimeTransitionError,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

pub const MC2_CAMPAIGN_MAP_SAVE_CONTRACT: &str = "carpet-flight-mc2-campaign-map-save/v1";
fn source_count_is_zero(value: &u8) -> bool {
    *value == 0
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2CampaignMapSave {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) cheats_used: bool,
    pub(super) save_contract: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) free_play_all_missions: bool,
    pub(super) state: crate::game_runtime::CampaignSaveState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) selected_definition: Option<GameDefinition>,
    pub(super) semantic_spell_carry: Option<Mc2SemanticSpellCarry>,
    pub(super) carry_destination_level: Option<SemanticLevelId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) secret_flow: Option<crate::game_runtime::secret_flow::SecretFlowState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source_context: Option<GlobalSpecialState>,
    #[serde(default, skip_serializing_if = "hand_flash_is_zero")]
    pub(super) source_hand_selection_flash_ticks: [u8; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) played_cutscenes: Option<u8>,
    #[serde(default, skip_serializing_if = "StoredDisplaySettings::is_default")]
    pub(super) display_settings: StoredDisplaySettings,
    #[serde(default, skip_serializing_if = "source_count_is_zero")]
    pub(super) source_secret_announcement_count: u8,
    pub(super) receipt_sha256: String,
}

impl Mc2CampaignMapSave {
    pub(super) fn compute_receipt_sha256(&self) -> String {
        let bytes = serde_json::to_vec(&(
            &self.save_contract,
            &self.state,
            &self.semantic_spell_carry,
            &self.carry_destination_level,
        ))
        .expect("campaign map save payload is serializable");
        let bytes = if let Some(secret_flow) = &self.secret_flow {
            serde_json::to_vec(&(bytes, secret_flow))
                .expect("secret campaign map payload is serializable")
        } else {
            bytes
        };
        let bytes = if let Some(context) = self.source_context {
            serde_json::to_vec(&(bytes, "source-global-context-v1", context))
                .expect("campaign map source context is serializable")
        } else {
            bytes
        };
        let bytes = if let Some(played) = self.played_cutscenes {
            serde_json::to_vec(&(bytes, "cutscene-history-v1", played))
                .expect("cutscene history is serializable")
        } else {
            bytes
        };
        let bytes = if self.display_settings.is_default() {
            bytes
        } else {
            serde_json::to_vec(&(bytes, "source-display-settings-v1", self.display_settings))
                .expect("source display settings are serializable")
        };
        let bytes = if self.source_secret_announcement_count == 0 {
            bytes
        } else {
            serde_json::to_vec(&(
                bytes,
                "source-secret-statistics-byte-v1",
                self.source_secret_announcement_count,
            ))
            .expect("source secret statistics byte is serializable")
        };
        let bytes = if hand_flash_is_zero(&self.source_hand_selection_flash_ticks) {
            bytes
        } else {
            serde_json::to_vec(&(
                bytes,
                "source-hand-selection-flash-v1",
                self.source_hand_selection_flash_ticks,
            ))
            .expect("source hand-selection flash is serializable")
        };
        let bytes = if self.free_play_all_missions {
            serde_json::to_vec(&(bytes, "free-play-all-missions-v1", true))
                .expect("free-play marker is serializable")
        } else {
            bytes
        };
        let mut receipt = Sha256::new();
        receipt.update(bytes);
        if self.cheats_used { receipt.update(b"debug-cheats-used-v1"); }
        if let Some(selected) = &self.selected_definition {
            receipt.update(b"\0selected-definition-v1\0");
            receipt.update(selected.definition_hash().as_bytes());
        }
        hex_digest(receipt.finalize().into())
    }
}

impl Mc2RuntimePackageResolver {
    /// Preserve the current results or mission-selection state and its carry.
    pub fn save_campaign_map(
        &self,
        runtime: &GameRuntime<Mc2CampaignBackend>,
    ) -> Result<Vec<u8>, Mc2CampaignReplaySaveError> {
        let mode = runtime.identity().mode;
        if runtime.campaign_return_active()
            || !matches!(mode, RuntimeMode::Campaign | RuntimeMode::Title)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidMode);
        }
        let state = if mode == RuntimeMode::Title {
            // SaveGameDialog on Title writes the retained campaign, not
            // a fabricated gameplay session. Loading it opens the map.
            CampaignSaveState {
                definition: self
                    .package(self.flow.entry_level_id())
                    .expect("closed installed entry")
                    .definition
                    .as_ref()
                    .clone(),
                phase: CampaignMenuPhase::MissionSelect,
                completed_level_id: None,
                selected_level_id: self
                    .flow
                    .entries()
                    .iter()
                    .find(|entry| !runtime.completed_levels().contains(entry.level_id()))
                    .map(|entry| entry.level_id().clone()),
                completed_levels: runtime.completed_levels().to_vec(),
                level_statistics: runtime.completed_level_statistics().to_vec(),
            }
        } else {
            runtime
                .campaign_save_state()
                .ok_or(Mc2CampaignReplaySaveError::InvalidMode)?
        };
        let map_panels_default = self
            .exact_package_for_definition(&state.definition)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?
            .selection
            .map_type_id
            == 2;
        let pending = self.pending_spell_carries.lock().map_err(|_| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let contexts = self.detached_source_contexts.lock().map_err(|_| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        let mut save = Mc2CampaignMapSave {
            save_contract: MC2_CAMPAIGN_MAP_SAVE_CONTRACT.to_owned(),
            free_play_all_missions: runtime.free_play_all_missions(),
            cheats_used: runtime.cheats_used(),
            state,
            selected_definition: runtime
                .campaign_selected_definition()
                .map(|definition| definition.as_ref().clone()),
            semantic_spell_carry: pending
                .get(&runtime.identity().runtime_id)
                .map(|pending| pending.carry.clone()),
            carry_destination_level: pending
                .get(&runtime.identity().runtime_id)
                .map(|pending| pending.destination_level.clone()),
            secret_flow: (!runtime
                .secret_flow_state()
                .discovered_secret_levels()
                .is_empty())
            .then(|| runtime.secret_flow_state().clone()),
            source_context: contexts
                .get(&runtime.identity().runtime_id)
                .map(|value| value.shared),
            source_hand_selection_flash_ticks: contexts
                .get(&runtime.identity().runtime_id)
                .map_or([0; 2], |value| value.hand_selection_flash_ticks),
            played_cutscenes: (runtime.played_cutscenes() != 0).then(|| runtime.played_cutscenes()),
            display_settings: StoredDisplaySettings::for_map(
                runtime.identity().display_settings,
                map_panels_default,
            ),
            source_secret_announcement_count: pending
                .get(&runtime.identity().runtime_id)
                .map_or(0, |handoff| handoff.source_secret_announcement_count),
            receipt_sha256: String::new(),
        };
        if mode == RuntimeMode::Title && save.semantic_spell_carry.is_some() {
            save.carry_destination_level = save
                .state
                .selected_level_id
                .clone()
                .or_else(|| save.state.completed_levels.last().cloned());
        }
        save.receipt_sha256 = save.compute_receipt_sha256();
        let bytes =
            serde_json::to_vec(&save).map_err(|error| Mc2CampaignReplaySaveError::InvalidSave {
                message: error.to_string(),
            })?;
        if bytes.len() > MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "campaign map save exceeds size bound".to_owned(),
            });
        }
        Ok(bytes)
    }

    pub(super) fn restore_campaign_map(
        &self,
        runtime: &mut GameRuntime<Mc2CampaignBackend>,
        guard: RuntimeGuard,
        mut save: Mc2CampaignMapSave,
        warm_process_context: Option<SourceProcessContext>,
    ) -> Result<RuntimeIdentity, Mc2CampaignReplaySaveError> {
        if save.receipt_sha256 != save.compute_receipt_sha256() {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "campaign map receipt does not verify".to_owned(),
            });
        }
        save.display_settings.validate()?;
        if save
            .source_hand_selection_flash_ticks
            .iter()
            .any(|value| *value > 8)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "campaign map hand-selection flash is invalid".to_owned(),
            });
        }
        if save.source_secret_announcement_count != 0 && save.semantic_spell_carry.is_none() {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source player statistics byte requires its retained player carry".into(),
            });
        }
        if save.played_cutscenes.unwrap_or(0) & !0x3f != 0 {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "invalid cutscene history".to_owned(),
            });
        }
        let played_cutscenes = save.played_cutscenes.unwrap_or(0);
        let panels_default = self
            .exact_package_for_definition(&save.state.definition)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?
            .selection
            .map_type_id
            == 2;
        if let Some(selected) = &save.selected_definition {
            if selected.runtime_flow().map(|flow| flow.bound_level_id())
                != save.state.selected_level_id.as_ref()
            {
                return Err(Mc2CampaignReplaySaveError::InvalidSave {
                    message: "campaign map save binds a different selected mission".into(),
                });
            }
            self.exact_package_for_definition(selected)
                .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        }
        let secret_flow = save.secret_flow.unwrap_or_default();
        GameRuntime::<Mc2CampaignBackend>::validate_secret_restore_fields(
            &save.state.definition,
            &secret_flow,
            None,
            &save.state.completed_levels,
            &save.state.level_statistics,
            save.free_play_all_missions,
        )
        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        let mut destination = save.carry_destination_level;
        if save.semantic_spell_carry.is_some() != destination.is_some() {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "campaign carry has no retained destination".to_owned(),
            });
        }
        if let Some(carry) = &save.semantic_spell_carry {
            carry
                .validate()
                .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        }
        if let Some(destination) = destination.as_ref() {
            let expected_destination = save
                .state
                .selected_level_id
                .as_ref()
                .or(save.state.completed_level_id.as_ref())
                .or_else(|| save.state.completed_levels.last());
            if self.package(destination).is_none() || expected_destination != Some(destination) {
                return Err(Mc2CampaignReplaySaveError::InvalidSave {
                    message: "campaign carry destination is not the retained installed selection"
                        .to_owned(),
                });
            }
        }
        // A map saved at the end of a shorter installed catalog has no
        // selected portal. After validating its receipt, open the first
        // newly installed mission without altering its earned history.
        if save.state.phase == CampaignMenuPhase::MissionSelect
            && save.state.selected_level_id.is_none()
            && let Some(retained) = save.state.definition.runtime_flow()
            && retained
                .entries()
                .iter()
                .all(|entry| save.state.completed_levels.contains(entry.level_id()))
            && let Some(next) = self.flow.entries().get(retained.entries().len())
        {
            let installed = self
                .package(retained.bound_level_id())
                .expect("validated saved definition has an installed package");
            save.state.definition = installed.definition.as_ref().clone();
            save.state.selected_level_id = Some(next.level_id().clone());
            if destination.is_some() {
                destination = save.state.selected_level_id.clone();
            }
        }
        let mut pending = self.pending_spell_carries.lock().map_err(|_| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "resolver spell-carry state is unavailable".to_owned(),
            }
        })?;
        let mut contexts = self.detached_source_contexts.lock().map_err(|_| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "source context owner is unavailable".to_owned(),
            }
        })?;
        runtime
            .restore_campaign_resolved(
                guard,
                save.state,
                secret_flow,
                save.free_play_all_missions,
                |_, selected| {
                    if let Some(retained) = save.selected_definition {
                        return Ok(Arc::new(retained));
                    }
                    self.package(selected)
                        .map(|package| Arc::clone(&package.definition))
                        .ok_or_else(|| RuntimeTransitionError::InvalidRuntimeFlow {
                            message: "saved campaign selection is not installed".to_owned(),
                        })
                },
            )
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        runtime.restore_display_settings(save.display_settings.resolve(panels_default));
        if let Some(carry) = save.semantic_spell_carry {
            pending.insert(
                guard.runtime_id,
                Mc2PendingSpellCarry {
                    session_generation: runtime
                        .campaign_session_generation()
                        .expect("restored Campaign owns generation"),
                    destination_level: destination.expect("validated carry destination"),
                    carry,
                    source_secret_announcement_count: save.source_secret_announcement_count,
                },
            );
        } else {
            pending.remove(&guard.runtime_id);
        }
        if let Some(context) = warm_process_context {
            contexts.insert(guard.runtime_id, context);
        } else if let Some(shared) = save.source_context {
            contexts.insert(
                guard.runtime_id,
                SourceProcessContext {
                    shared,
                    hand_selection_flash_ticks: save.source_hand_selection_flash_ticks,
                    source_speed_index: 0,
                    source_player_names_visible: true,
                },
            );
        } else if save.source_hand_selection_flash_ticks != [0; 2] {
            contexts.insert(
                guard.runtime_id,
                SourceProcessContext {
                    shared: GlobalSpecialState::default(),
                    hand_selection_flash_ticks: save.source_hand_selection_flash_ticks,
                    source_speed_index: 0,
                    source_player_names_visible: true,
                },
            );
        } else {
            contexts.remove(&guard.runtime_id);
        }
        runtime.restore_cheats_used(save.cheats_used);
        runtime
            .restore_played_cutscenes(played_cutscenes)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        runtime.restore_player_names_visibility(
            warm_process_context.map_or(true, |context| context.source_player_names_visible),
        );
        Ok(runtime.identity())
    }
}
