#[path = "replay_history.rs"]
mod replay_history;

use self::replay_history::{ReplayBoundaries, ReplayHistoryPolicy};
use super::map_save::Mc2CampaignMapSave;
use std::cell::Cell;

use super::{
    Arc,
    GameSessionBackend,
    MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS,
    MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES,
    MC2_CAMPAIGN_MAP_SAVE_CONTRACT,
    Mc2CampaignAdapter,
    Mc2CampaignBackend,
    Mc2CampaignReplaySave,
    Mc2CampaignReplaySaveError,
    Mc2RuntimePackageResolver,
    RetrySpellBook,
    SourceProcessContext,
};
#[cfg(test)]
use super::{
    LEGACY_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, SemanticLevelId,
};
#[cfg(test)]
use super::tests;

impl Mc2RuntimePackageResolver {
    /// Serialize one Playing or quiescent Paused runtime as a definition-bound
    /// semantic command replay plus exact authoritative-state receipts.
    pub fn save_replay(
        &self,
        runtime: &crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
    ) -> Result<Vec<u8>, Mc2CampaignReplaySaveError> {
        if runtime.campaign_return_active() {
            return Err(Mc2CampaignReplaySaveError::InvalidMode);
        }
        let mode = runtime.identity().mode;
        if matches!(
            mode,
            crate::game_runtime::RuntimeMode::Campaign | crate::game_runtime::RuntimeMode::Title
        ) {
            return self.save_campaign_map(runtime);
        }
        if !matches!(
            mode,
            crate::game_runtime::RuntimeMode::Playing | crate::game_runtime::RuntimeMode::Paused
        ) {
            return Err(Mc2CampaignReplaySaveError::InvalidMode);
        }
        let session = runtime
            .session()
            .ok_or(Mc2CampaignReplaySaveError::InvalidMode)?;
        if session.backend().restored_world_origin {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "this session started from a world save; an input recording from mission entry is unavailable".into(),
            });
        }
        self.package_for_flight_save(session.definition())?;
        let snapshot = session.backend().snapshot();
        if session.backend().replay_operations.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: format!(
                    "session has {} replay operations, exceeding the {MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS}-operation bound",
                    session.backend().replay_operations.len()
                ),
            });
        }
        let semantic_spell_carry = session
            .backend()
            .initial_semantic_spell_carry()
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        let mut save = Mc2CampaignReplaySave::new(
            mode == crate::game_runtime::RuntimeMode::Paused,
            session.definition().as_ref().clone(),
            semantic_spell_carry,
            runtime.completed_levels().to_vec(),
            session.backend().replay_operations.clone(),
            &snapshot,
        );
        save.free_play_all_missions = runtime.free_play_all_missions();
        save.cheats_used = runtime.cheats_used();
        save.level_statistics = runtime.completed_level_statistics().to_vec();
        save.initial_display_settings = runtime.identity().display_settings.into();
        // Reverse the recorded source XORs to retain their exact entry state.
        for operation in &save.operations {
            if matches!(operation, crate::game_runtime::ReplayOperation::ToggleIconsMap) {
                save.initial_display_settings = save.initial_display_settings.toggled();
            }
            if matches!(operation, crate::game_runtime::ReplayOperation::TogglePanelTransparency) {
                save.initial_display_settings.panels_opaque = save.initial_display_settings.panels_opaque.map(|value| !value);
            }
            if matches!(operation, crate::game_runtime::ReplayOperation::ToggleFlatShading) {
                save.initial_display_settings.flat_shading = Some(!save.initial_display_settings.flat_shading.unwrap_or(false));
            }
        }
        if save.initial_display_settings.flat_shading == Some(false) {
            save.initial_display_settings.flat_shading = None;
        }
        save.initial_final_reward = session.backend().initial_final_reward.then_some(true);
        save.played_cutscenes = (runtime.played_cutscenes() != 0).then(|| runtime.played_cutscenes());
        save.secret_flow = (!runtime.secret_flow_state().discovered_secret_levels().is_empty()
            || runtime.secret_flow_state().return_frame().is_some())
        .then(|| runtime.secret_flow_state().clone());
        save.retained_campaign = runtime.retained_campaign().cloned();
        let initial_rewards = session
            .backend()
            .package_campaign
            .simulation()
            .mission_rewards();
        if initial_rewards == super::super::rewards::MissionRewards::Suppressed {
            save.initial_mission_rewards = Some(initial_rewards);
        }
        let exit_route = session
            .backend()
            .package_campaign
            .simulation()
            .level_exit_sequence()
            .ordinary_exit_route;
        if exit_route != crate::world::portals::OrdinaryExitRoute::CampaignMap {
            let (_, entry) = self
                .retained_exit_continuation(session.definition(), runtime.secret_flow_state())
                .map_err(Mc2CampaignReplaySaveError::Runtime)?
                .filter(|(route, _)| *route == exit_route)
                .ok_or_else(|| Mc2CampaignReplaySaveError::InvalidSave {
                    message: "initial secret continuation no longer matches campaign progress"
                        .to_owned(),
                })?;
            save.initial_secret_continuation = Some(entry);
        }
        save.initial_global_context = session.backend().package_campaign.source_global_context();
        save.initial_hand_selection_flash_ticks = session.backend().package_campaign.simulation().hand_selection_flash_ticks();
        save.hand_selection_flash_start_operation = session.backend().hand_selection_flash_start_operation;
        save.goat_audio_start_operation = Some(session.backend().goat_audio_start_operation);
        save.wind_audio_start_operation = Some(session.backend().wind_audio_start_operation);
        save.building_audio_start_operation = Some(session.backend().building_audio_start_operation);
        save.switch_occupancy_start_operation = session.backend().switch_occupancy_start_operation;
        save.worm_body_health_start_operation = session.backend().worm_body_health_start_operation;
        save.economy_audio_start_operation = Some(session.backend().economy_audio_start_operation);
        save.possession_audio_start_operation = Some(session.backend().possession_audio_start_operation);
        save.source_results_start_operation = Some(session.backend().source_results_start_operation);
        save.spell_pickup_source_start_operation = Some(session.backend().spell_pickup_source_start_operation);
        save.objective_result_start_operation = Some(session.backend().objective_result_start_operation);
        save.authored_effect_tiers_start_operation = Some(session.backend().authored_effect_tiers_start_operation);
        save.recovery_admission_start_operation = Some(session.backend().recovery_admission_start_operation);
        save.castle_revival_music_start_operation = Some(session.backend().castle_revival_music_start_operation);
        save.cave_physics_start_operation = Some(session.backend().cave_physics_start_operation);
        save.cave_flight_clearance_start_operation = Some(session.backend().cave_flight_clearance_start_operation);
        save.actor_collision_height_start_operation = Some(session.backend().actor_collision_height_start_operation);
        save.house_demolition_source_order_start_operation = Some(session.backend().house_demolition_source_order_start_operation);
        save.castle_economy_history = Some(session.backend().castle_economy_history);
        save.initial_secret_announcement = session.backend().package_campaign.simulation().secret_announcement();
        save.initial_mission_retry = session.backend().package_campaign.simulation().source_exit_result_byte() == 4;
        save.rebind_carried_placements = session.backend().rebind_carried_placements;
        if save.initial_mission_retry {
            save.initial_retry_spell_book = Some(RetrySpellBook::from_campaign(&session.backend().package_campaign));
        }
        save.global_context_changes = session.backend().global_context_changes.clone();
        save.initial_dynamic_lighting = session
            .backend()
            .package_campaign
            .simulation()
            .source_arena()
            .dynamic_lighting_enabled;
        save.dynamic_lighting_changes = session.backend().dynamic_lighting_changes.clone();
        save.help_preference_changes = session.backend().help_preference_changes.clone();
        save.hud_admission_changes = session.backend().hud_admission_changes.clone();
        save.palette_changes = session.backend().palette_changes.clone();
        save.primary_visibility_changes = session.backend().primary_visibility_changes.clone();
        save.voxel_mode_changes = session.backend().voxel_mode_changes.clone();
        save.receipt_sha256 = save.compute_receipt_sha256();
        let bytes =
            serde_json::to_vec(&save).map_err(|error| Mc2CampaignReplaySaveError::InvalidSave {
                message: format!("cannot serialize replay save: {error}"),
            })?;
        if bytes.len() > MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: format!(
                    "save has {} bytes, exceeding the {MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES}-byte bound",
                    bytes.len()
                ),
            });
        }
        // Only a quiescent writer can be used as a checkpoint. Pending
        // presentation/profile inputs are not part of the serialized replay.
        let backend = session.backend();
        if backend.permits_replay_checkpoint()
            && !backend.fresh_help_profile_pending
            && backend.pending_palette_brightness.is_none()
            && backend.pending_hud_top_bar.is_none()
            && self.should_capture_replay_checkpoint(&bytes)
        {
            self.remember_replay_checkpoint(&bytes, backend.clone(), runtime.identity().display_settings);
        }
        Ok(bytes)
    }

    /// Restore one replay save directly from Title into Playing or quiescent
    /// Paused. The candidate is published only when every retained receipt
    /// matches exactly.
    pub fn load_replay(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<crate::game_runtime::RuntimeIdentity, Mc2CampaignReplaySaveError> {
        let context = self.detached_source_contexts.lock()
            .map_err(|_| Mc2CampaignReplaySaveError::InvalidSave {
                message: "source context owner is unavailable".to_owned(),
            })?.get(&guard.runtime_id).copied();
        self.load_replay_with_economy_audio_fallback(runtime, guard, session_id, bytes, context)
    }

    /// Execute an input recording under the current gameplay rules. The
    /// recording's digest, package identity and input bounds still apply.
    /// The boolean reports whether execution happened to match its old final
    /// receipts. Saving and normal loading continue to use strict verification.
    pub fn rerun_replay_current(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<(crate::game_runtime::RuntimeIdentity, bool), Mc2CampaignReplaySaveError> {
        let receipts_match = Cell::new(false);
        let identity = self.load_replay_observed_with_context(
            runtime, guard, session_id, bytes, None, |_| {},
            ReplayHistoryPolicy::observed(), false, None, Some(&receipts_match),
        )?;
        Ok((identity, receipts_match.get()))
    }

    /// SLEV-style warm load: verify the saved replay under its own context,
    /// then retain the receiving game's current nonserialized source global.
    pub fn load_replay_with_source_context(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        context: SourceProcessContext,
    ) -> Result<crate::game_runtime::RuntimeIdentity, Mc2CampaignReplaySaveError> {
        self.load_replay_with_economy_audio_fallback(runtime, guard, session_id, bytes, Some(context))
    }

    /// Unmarked envelopes can span multiple sound and switch policies. Try
    /// each applicable history only after the preceding candidate fails its
    /// complete receipt.
    /// No candidate is published unless state, terrain and journal all match.
    fn load_replay_with_economy_audio_fallback(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        context: Option<SourceProcessContext>,
    ) -> Result<crate::game_runtime::RuntimeIdentity, Mc2CampaignReplaySaveError> {
        let attempts = ReplayHistoryPolicy::candidates(bytes, MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES);
        for (index, &policy) in attempts.iter().enumerate() {
            let checkpoint = self.replay_checkpoint(bytes);
            let had_checkpoint = checkpoint.is_some();
            let mut result = self.load_replay_observed_with_context(
                runtime, guard, session_id, bytes, context, |_| {}, policy, true, checkpoint, None,
            );
            let receipt_mismatch = |result: &Result<_, _>| matches!(result,
                Err(Mc2CampaignReplaySaveError::Restore(
                    crate::game_runtime::RestorePlayingError::Transition(
                        crate::game_runtime::RuntimeTransitionError::InvalidReplay { message }
                    )
                )) if message.starts_with("replayed campaign state does not match the saved receipts:"));
            if had_checkpoint && receipt_mismatch(&result) {
                // A process-local copy is only an optimization. If its final
                // receipts fail, discard it and validate the complete history.
                self.forget_replay_checkpoint(bytes);
                result = self.load_replay_observed_with_context(
                    runtime, guard, session_id, bytes, context, |_| {}, policy, false, None, None,
                );
            }
            if !receipt_mismatch(&result) || index + 1 == attempts.len() { return result; }
        }
        unreachable!("at least the current sound policy is attempted")
    }

    pub(super) fn load_replay_observed(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        observe: impl FnMut(&crate::game_session::GameSession<Mc2CampaignBackend>),
    ) -> Result<crate::game_runtime::RuntimeIdentity, Mc2CampaignReplaySaveError> {
        let context = self
            .detached_source_contexts
            .lock()
            .map_err(|_| Mc2CampaignReplaySaveError::InvalidSave {
                message: "source context owner is unavailable".to_owned(),
            })?
            .get(&guard.runtime_id)
            .copied();
        self.load_replay_observed_with_context(runtime, guard, session_id, bytes, context, observe, ReplayHistoryPolicy::observed(), false, None, None)
    }

    fn load_replay_observed_with_context(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        warm_context: Option<SourceProcessContext>,
        observe: impl FnMut(&crate::game_session::GameSession<Mc2CampaignBackend>),
        history_policy: ReplayHistoryPolicy,
        allow_checkpoint: bool,
        checkpoint: Option<Arc<super::replay_checkpoint::ReplayCheckpoint>>,
        current_code_receipts_match: Option<&Cell<bool>>,
    ) -> Result<crate::game_runtime::RuntimeIdentity, Mc2CampaignReplaySaveError> {
        runtime
            .preflight_title_transition(guard)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        // SLEV preserves the receiver's process globals only after the saved
        // authority verifies. Capture them now, before replacing any owner.
        let warm_process_context = warm_context;
        if warm_process_context.is_some_and(|context| context.source_speed_index > 2 || context.hand_selection_flash_ticks.iter().any(|value| *value > 8)) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "receiving source hand-selection flash is invalid".to_owned(),
            });
        }
        if bytes.len() > MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: format!(
                    "save has {} bytes, exceeding the {MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES}-byte bound",
                    bytes.len()
                ),
            });
        }
        let envelope: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: error.to_string(),
            }
        })?;
        if envelope
            .get("save_contract")
            .and_then(serde_json::Value::as_str)
            == Some(MC2_CAMPAIGN_MAP_SAVE_CONTRACT)
        {
            if current_code_receipts_match.is_some() {
                return Err(Mc2CampaignReplaySaveError::InvalidSave {
                    message: "current-code rerun requires an input recording, not a map save".to_owned(),
                });
            }
            let save: Mc2CampaignMapSave = serde_json::from_value(envelope).map_err(|error| {
                Mc2CampaignReplaySaveError::InvalidSave {
                    message: error.to_string(),
                }
            })?;
            return self.restore_campaign_map(runtime, guard, save, warm_process_context);
        }
        let save: Mc2CampaignReplaySave = serde_json::from_slice(bytes).map_err(|error| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: format!("save JSON is invalid: {error}"),
            }
        })?;
        if !save.verify() {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "save contract or receipt digest does not verify".to_owned(),
            });
        }
        if save.initial_hand_selection_flash_ticks.iter().any(|value| *value > 8)
            || save.hand_selection_flash_start_operation.is_some_and(|start|
                start > save.operations.len() || save.initial_hand_selection_flash_ticks != [0; 2])
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source hand-selection flash has an invalid replay boundary".to_owned(),
            });
        }
        if save.goat_audio_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source Goat audio has an invalid replay boundary".to_owned(),
            });
        }
        if save.wind_audio_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source Wind audio has an invalid replay boundary".to_owned(),
            });
        }
        if save.building_audio_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source building audio has an invalid replay boundary".to_owned(),
            });
        }
        if save.switch_occupancy_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source switch occupancy has an invalid replay boundary".to_owned(),
            });
        }
        if save.worm_body_health_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source Worm body health has an invalid replay boundary".to_owned(),
            });
        }
        if save.economy_audio_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source economy audio has an invalid replay boundary".to_owned(),
            });
        }
        if save.possession_audio_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source possession audio has an invalid replay boundary".to_owned(),
            });
        }
        if save.source_results_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source Results have an invalid replay boundary".to_owned(),
            });
        }
        if save.spell_pickup_source_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source spell pickup has an invalid replay boundary".to_owned(),
            });
        }
        if save.objective_result_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source objective result has an invalid replay boundary".to_owned(),
            });
        }
        if save.authored_effect_tiers_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "authored spell tiers have an invalid replay boundary".to_owned(),
            });
        }
        if save.recovery_admission_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "recovery admission has an invalid replay boundary".to_owned(),
            });
        }
        if save.castle_revival_music_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "Castle revival music has an invalid replay boundary".to_owned(),
            });
        }
        if save.cave_flight_clearance_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "cave flight clearance has an invalid replay boundary".to_owned(),
            });
        }
        if save.actor_collision_height_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "actor collision height has an invalid replay boundary".to_owned(),
            });
        }
        if save.house_demolition_source_order_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "House demolition source order has an invalid replay boundary".to_owned(),
            });
        }
        if save.cave_physics_start_operation.is_some_and(|start| start > save.operations.len()) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "cave physics has an invalid replay boundary".to_owned(),
            });
        }
        if save.castle_economy_history.is_some_and(|history| {
            history.live_targets_from > save.operations.len()
                || history.shared_layouts_from.is_some_and(|start| start > save.operations.len())
        }) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "Castle economy has an invalid replay boundary".to_owned(),
            });
        }
        if save.played_cutscenes.unwrap_or(0) & !0x3f != 0 || save.initial_final_reward == Some(false) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave { message: "invalid campaign return state".to_owned() });
        }
        if save.operations.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: format!(
                    "save has {} replay operations, exceeding the {MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS}-operation bound",
                    save.operations.len()
                ),
            });
        }
        if save.palette_changes.len() > 2 * MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS + 1
            || save.palette_changes.iter().any(|change| change.before_operation > save.operations.len() || change.brightness > 4)
            || save.palette_changes.windows(2).any(|pair| pair[0].before_operation > pair[1].before_operation)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave { message: "source palette has an invalid replay boundary".into() });
        }
        if save.hud_admission_changes.len() > save.operations.len()
            || save.hud_admission_changes.iter().any(|change| !matches!(save.operations.get(change.before_operation),
                Some(crate::game_runtime::ReplayOperation::Step { .. } | crate::game_runtime::ReplayOperation::PausedFrame { .. })))
            || save.hud_admission_changes.windows(2).any(|pair|
                pair[0].before_operation >= pair[1].before_operation || pair[0].top_bar == pair[1].top_bar)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source HUD admission has an invalid accepted-frame boundary".to_owned(),
            });
        }
        if save.global_context_changes.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS + 1
            || save
                .global_context_changes
                .iter()
                .any(|change| change.before_operation > save.operations.len()
                    || change.hand_selection_flash_ticks.is_some_and(|ticks| ticks.iter().any(|value| *value > 8))
                    || change.source_speed_index.is_some_and(|value| value > 2)
                    || (change.speed_action.is_some() && (change.source_speed_index.is_some() || change.hand_selection_flash_ticks.is_some())))
            || save
                .global_context_changes
                .windows(2)
                .any(|pair| pair[0].before_operation > pair[1].before_operation
                    || (pair[0].before_operation == pair[1].before_operation
                        && pair[0].speed_action.is_none() && pair[1].speed_action.is_none()))
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source context changes have an invalid replay boundary".to_owned(),
            });
        }
        if save.dynamic_lighting_changes.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS + 1
            || save
                .dynamic_lighting_changes
                .iter()
                .any(|change| change.before_operation > save.operations.len())
            || save
                .dynamic_lighting_changes
                .windows(2)
                .any(|pair| pair[0].before_operation > pair[1].before_operation)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "dynamic-light changes have an invalid replay boundary".to_owned(),
            });
        }
        // One fresh-entry initial policy and one late profile hydration may
        // precede operation zero; guarded gameplay binds at most once per
        // accepted operation thereafter.
        if save.help_preference_changes.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS + 2
            || save.help_preference_changes.len() > save.operations.len() + 2
            || save.help_preference_changes.iter().any(|change| change.before_operation > save.operations.len())
            || save.help_preference_changes.windows(2)
                .any(|pair| pair[0].before_operation > pair[1].before_operation)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "help preference changes have an invalid replay boundary".to_owned(),
            });
        }
        if save.primary_visibility_changes.len() > MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS + 1
            || save.primary_visibility_changes.iter().any(|change| {
                change.before_operation > save.operations.len()
                    || (change.identities.is_empty() && change.animation_demands.is_empty())
                    || change.identities.len() > 1000
                    || change.animation_demands.len() > 504
                    || change.animation_demands.iter().any(|&selector| selector >= 504)
                    // Imported reset carriers legitimately have generation0;
                    // the canonical current-handle consumer validates it.
                    || change.identities.iter().any(|&(slot, _)| slot == 0 || slot >= 1000)
            })
            || save.primary_visibility_changes.windows(2)
                .any(|pair| pair[0].before_operation >= pair[1].before_operation)
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "primary sprite changes have an invalid replay boundary or identity".to_owned(),
            });
        }
        if save.voxel_mode_changes.len() > 1
            || save.voxel_mode_changes.iter().any(|change| change.before_operation > save.operations.len())
        {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "voxel configuration has an invalid replay boundary".to_owned(),
            });
        }
        save.definition
            .verify_identity()
            .map_err(Mc2CampaignReplaySaveError::Definition)?;
        let flow = save.definition.runtime_flow().ok_or_else(|| {
            Mc2CampaignReplaySaveError::InvalidSave {
                message: "saved definition has no semantic runtime flow".to_owned(),
            }
        })?;
        let package = self.package_for_flight_save(&save.definition)?;
        if save.initial_final_reward == Some(true) && package.selection.internal_level != 24 {
            return Err(Mc2CampaignReplaySaveError::InvalidSave { message: "final reward source does not bind final mission".to_owned() });
        }

        let boundaries = current_code_receipts_match.is_none()
            .then(|| ReplayBoundaries::resolve(&save, history_policy));
        let secret_flow = save.secret_flow.unwrap_or_default();
        let retained_campaign = save.retained_campaign;
        crate::game_runtime::GameRuntime::<Mc2CampaignBackend>::validate_secret_restore_fields(
            &save.definition,
            &secret_flow,
            retained_campaign.as_ref(),
            save.completed_levels.as_deref().unwrap_or_default(),
            &save.level_statistics,
            save.free_play_all_missions,
        )
        .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        if let Some(parent) = retained_campaign.as_ref() {
            self.exact_package_for_definition(&parent.definition)
                .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        }
        let initial_rewards = save.initial_mission_rewards.unwrap_or_default();
        let initial_final_reward = save.initial_final_reward.unwrap_or(false);
        let played_cutscenes = save.played_cutscenes.unwrap_or(0);
        if let Some(recorded) = save.initial_mission_rewards {
            let level = flow.bound_level_id();
            let completed = save
                .completed_levels
                .as_deref()
                .unwrap_or_default()
                .contains(level)
                || secret_flow.completed_secret_levels().contains(level);
            let inherited = secret_flow.return_frame().is_some_and(|frame| {
                frame.secret_level_id() == level
                    && frame.parent_campaign().selected_level_id.as_ref()
                        == Some(frame.origin_level_id())
                    && frame
                        .parent_campaign()
                        .completed_levels
                        .contains(frame.origin_level_id())
                    && secret_flow.discovered_secret_levels().contains(level)
                    && !secret_flow.completed_secret_levels().contains(level)
            });
            if recorded != super::super::rewards::MissionRewards::Suppressed || !(completed || inherited) {
                return Err(Mc2CampaignReplaySaveError::InvalidSave {
                    message: "saved mission reward policy does not match completed portal context"
                        .to_owned(),
                });
            }
        }
        let initial_exit_route = if let Some(recorded) = &save.initial_secret_continuation {
            let (route, _) = self
                .retained_exit_continuation(&save.definition, &secret_flow)
                .map_err(Mc2CampaignReplaySaveError::Runtime)?
                .filter(|(_, expected)| expected == recorded)
                .ok_or_else(|| Mc2CampaignReplaySaveError::InvalidSave {
                    message: "saved secret continuation does not match the retained campaign"
                        .to_owned(),
                })?;
            route
        } else {
            crate::world::portals::OrdinaryExitRoute::CampaignMap
        };
        let definition = Arc::new(save.definition);
        let semantic_spell_carry = save.semantic_spell_carry;
        let initial_global_context = save.initial_global_context;
        let initial_hand_selection_flash_ticks = save.initial_hand_selection_flash_ticks;
        let initial_secret_announcement = save.initial_secret_announcement;
        let initial_mission_retry = save.initial_mission_retry;
        let rebind_carried_placements = save.rebind_carried_placements;
        let initial_retry_spell_book = save.initial_retry_spell_book;
        let mut global_context_changes = save.global_context_changes.into_iter().peekable();
        let initial_dynamic_lighting = save.initial_dynamic_lighting;
        let mut dynamic_lighting_changes = save.dynamic_lighting_changes.into_iter().peekable();
        let mut help_preference_changes = save.help_preference_changes.into_iter().peekable();
        let mut hud_admission_changes = save.hud_admission_changes.into_iter().peekable();
        let mut palette_changes = save.palette_changes.into_iter().peekable();
        let mut primary_visibility_changes = save.primary_visibility_changes.into_iter().peekable();
        let mut voxel_mode_changes = save.voxel_mode_changes.into_iter().peekable();
        let completed_levels = save.completed_levels.unwrap_or_default();
        let level_statistics = save.level_statistics;
        let used_checkpoint = checkpoint.is_some();
        let operations = if used_checkpoint { Vec::new() } else { save.operations };
        let expected_tick = save.expected_tick;
        let expected_state_hash = save.expected_state_hash;
        let expected_terrain_hash = save.expected_terrain_hash;
        let expected_effect_head = save.expected_effect_head;
        let expected_effect_journal_sha256 = save.expected_effect_journal_sha256;
        let paused = save.paused;
        let free_play_all_missions = save.free_play_all_missions;
        save.initial_display_settings.validate()?;
        if save.initial_display_settings.dynamic_lighting.is_some() {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {message:
                "active GAME lighting must use its canonical policy history, not a duplicate map header".into()});
        }
        let initial_display_settings = save.initial_display_settings.resolve(package.selection.map_type_id == 2);
        if initial_display_settings.panels_opaque != (package.selection.map_type_id == 2) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "initial panel transparency does not match source LevelInit".to_owned(),
            });
        }
        let restored_display_settings = checkpoint.as_ref().map_or(initial_display_settings, |value| value.display);
        let checkpoint_capture = std::cell::RefCell::new(None);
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
            .restore_playing_resolved(
                guard,
                definition,
                &Mc2CampaignAdapter,
                session_id,
                operations,
                paused,
                restored_display_settings,
                completed_levels,
                level_statistics,
                |_| {
                    Ok(package
                        .inputs
                        .clone()
                        .with_dynamic_lighting(initial_dynamic_lighting))
                },
                move |candidate| {
                    if let Some(checkpoint) = checkpoint {
                        let rebound = checkpoint.rebound_backend(candidate.backend());
                        *candidate.backend_mut() = rebound;
                        return Ok(());
                    }
                    candidate.backend_mut().initial_final_reward = initial_final_reward;
                    candidate
                        .backend_mut()
                        .apply_semantic_spell_carry_at_entry(&semantic_spell_carry, rebind_carried_placements)?;
                    if let Some(book) = &initial_retry_spell_book {
                        if !initial_mission_retry {
                            return Err(crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow {
                                message: "retry spell book requires a retry entry".into(),
                            });
                        }
                        candidate.backend_mut().install_retry_spell_book(book)?;
                    }
                    candidate
                        .backend_mut()
                        .install_initial_source_context(initial_global_context)?;
                    candidate.backend_mut().install_initial_hand_selection_flash(initial_hand_selection_flash_ticks)?;
                    if let Some(boundaries) = boundaries {
                        boundaries.install(candidate.backend_mut());
                    }
                    candidate.backend_mut().hud_admission = None;
                    candidate.backend_mut().pending_hud_top_bar = None;
                    candidate.backend_mut().install_initial_secret_announcement(initial_secret_announcement)?;
                    if initial_mission_retry {
                        candidate.backend_mut().mark_mission_retry_entry();
                    }
                    candidate
                        .backend_mut()
                        .install_initial_exit_route(initial_exit_route)?;
                    candidate
                        .backend_mut()
                        .install_initial_mission_rewards(initial_rewards)
                },
                move |candidate, operation_index| {
                    if used_checkpoint { return Ok(()); }
                    while palette_changes.peek().is_some_and(|change| change.before_operation == operation_index) {
                        let change = palette_changes.next().expect("matched source palette boundary");
                        candidate.backend_mut().apply_palette_change(change)?;
                    }
                    if hud_admission_changes.peek().is_some_and(|change| change.before_operation == operation_index) {
                        let change = hud_admission_changes.next().expect("matched HUD admission boundary");
                        candidate.backend_mut().record_hud_admission(change.top_bar);
                    }
                    if let Some(boundaries) = boundaries {
                        boundaries.advance(candidate.backend_mut(), operation_index);
                    }
                    if voxel_mode_changes.peek().is_some_and(|change| change.before_operation == operation_index) {
                        let change = voxel_mode_changes.next().expect("matched voxel replay boundary");
                        let generation = candidate.identity().generation;
                        candidate.backend_mut().apply_voxel_mode_change(change, generation)
                            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
                    }
                    if primary_visibility_changes.peek()
                        .is_some_and(|change| change.before_operation == operation_index)
                    {
                        let change = primary_visibility_changes.next().expect("matched source primary boundary");
                        candidate.backend_mut().apply_primary_visibility_change(change.tick, &change.identities, &change.animation_demands)
                            .map_err(|message| crate::game_runtime::RuntimeTransitionError::InvalidRuntimeFlow { message })?;
                    }
                    while dynamic_lighting_changes
                        .peek()
                        .is_some_and(|change| change.before_operation == operation_index)
                    {
                        let change = dynamic_lighting_changes
                            .next()
                            .expect("matched replay lighting boundary");
                        candidate
                            .backend_mut()
                            .set_dynamic_lighting_enabled(change.enabled);
                    }
                    while help_preference_changes.peek()
                        .is_some_and(|change| change.before_operation == operation_index)
                    {
                        let change = help_preference_changes.next().expect("matched help preference boundary");
                        candidate.backend_mut().set_help_enabled(change.enabled);
                    }
                    while global_context_changes
                        .peek()
                        .is_some_and(|change| change.before_operation == operation_index)
                    {
                        let change = global_context_changes
                            .next()
                            .expect("matched replay context boundary");
                        let backend = candidate.backend_mut();
                        if let Some(secondary) = change.speed_action {
                            if backend.campaign.source_global_context() != change.context || !backend.source_speed_action(secondary)? {
                                return Err(crate::game_runtime::RuntimeTransitionError::InvalidReplay { message: "source speed action was not admitted at its recorded boundary".into() });
                            }
                        } else {
                            backend.apply_process_context_change(change.context, change.hand_selection_flash_ticks, change.source_speed_index);
                        }
                    }
                    Ok(())
                },
                |candidate| {
                    let actual = candidate.backend().snapshot();
                    let receipts_match = actual.tick == expected_tick
                        && actual.state_hash == expected_state_hash
                        && actual.terrain_hash == expected_terrain_hash
                        && actual.effect_head == expected_effect_head
                        && actual.effect_journal_sha256 == expected_effect_journal_sha256;
                    if let Some(observed) = current_code_receipts_match {
                        observed.set(receipts_match);
                    } else if !receipts_match {
                        return Err(crate::game_runtime::RuntimeTransitionError::InvalidReplay {
                            message: format!(
                                "replayed campaign state does not match the saved receipts: tick expected={expected_tick} actual={}, state_hash expected={expected_state_hash} actual={}, terrain_hash expected={expected_terrain_hash} actual={}, effect_head expected={expected_effect_head} actual={}, effect_journal_sha256 expected={expected_effect_journal_sha256} actual={}",
                                actual.tick, actual.state_hash, actual.terrain_hash,
                                actual.effect_head, actual.effect_journal_sha256,
                            ),
                        });
                    }
                    if allow_checkpoint && !used_checkpoint && candidate.backend().permits_replay_checkpoint()
                        && self.should_capture_replay_checkpoint(bytes) {
                        *checkpoint_capture.borrow_mut() = Some(candidate.backend().clone());
                    }
                    if let Some(boundaries) = boundaries {
                        boundaries.finish_verified(candidate.backend_mut());
                    }
                    // SLEV retains the receiver's nonserialized globals only
                    // after the saved receipts verify. Apply them to the
                    // private candidate before publishing either Playing or
                    // Paused; the public mutable session gate remains closed
                    // while paused.
                    if let Some(context) = warm_process_context {
                        candidate.backend_mut().apply_process_context_change(context.shared, Some(context.hand_selection_flash_ticks), Some(context.source_speed_index));
                    } else {
                        let context = candidate.backend().campaign.source_global_context();
                        candidate.backend_mut().apply_process_context_change(context, None, Some(0));
                    }
                    Ok(())
                },
                |candidate, enabled, show_foreign_text| {
                    candidate
                        .backend_mut()
                        .set_objective_presentation_preferences(enabled, show_foreign_text)
                },
                |candidate, notice| match notice {
                    crate::game_runtime::DisplayNotice::IconsMap(visible) => candidate.backend_mut().publish_display_notice(visible),
                    crate::game_runtime::DisplayNotice::PanelTransparency(opaque) => candidate.backend_mut().publish_panel_transparency_notice(opaque),
                    crate::game_runtime::DisplayNotice::FlatShading(enabled) => candidate.backend_mut().publish_flat_shading_notice(enabled),
                    crate::game_runtime::DisplayNotice::PlayerNames(visible) => candidate.backend_mut().publish_player_names_notice(visible),
                    crate::game_runtime::DisplayNotice::SourceAudio(action, enabled) => candidate.backend_mut().publish_source_audio_notice(action, enabled),
                    crate::game_runtime::DisplayNotice::FlightAssistance(enabled) => candidate.backend_mut().publish_flight_assistance_notice(enabled),
                    crate::game_runtime::DisplayNotice::HelpMode(enabled) => candidate.backend_mut().publish_help_mode_notice(enabled),
                    crate::game_runtime::DisplayNotice::Graphics(action,enabled)=>candidate.backend_mut().publish_graphics_notice(action,enabled),
                },
                observe,
            )
            .map_err(Mc2CampaignReplaySaveError::Restore)?;
        runtime
            .restore_secret_flow_state(secret_flow, retained_campaign, free_play_all_missions)
            .map_err(Mc2CampaignReplaySaveError::Runtime)?;
        runtime.restore_free_play_all_missions(free_play_all_missions);
        runtime.restore_cheats_used(save.cheats_used);
        runtime.restore_played_cutscenes(played_cutscenes).map_err(Mc2CampaignReplaySaveError::Runtime)?;
        runtime.restore_player_names_visibility(warm_process_context.map_or(true, |context| context.source_player_names_visible));
        // Active GAME light authority was already replayed and verified in
        // its native policy history. Never infer it from a receiving profile
        // or introduce a redundant header that changes old resave bytes.
        let lighting=runtime.session().expect("verified active replay owns its session").backend().dynamic_lighting_enabled();
        runtime.restore_display_settings(crate::game_runtime::DisplaySettings {dynamic_lighting:lighting,..runtime.identity().display_settings});
        pending.remove(&guard.runtime_id);
        contexts.remove(&guard.runtime_id);
        if let Some(backend) = checkpoint_capture.into_inner() {
            self.remember_replay_checkpoint(bytes, backend, runtime.identity().display_settings);
        }
        Ok(runtime.identity())
    }

    /// Test-route history is returned only after the authoritative loader has
    /// verified every final receipt and atomically published the candidate.
    #[cfg(test)]
    pub(crate) fn load_replay_observing_guardians_for_test(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<
        (
            crate::game_runtime::RuntimeIdentity,
            tests::VerifiedGuardianReplayHistoryForTest,
        ),
        Mc2CampaignReplaySaveError,
    > {
        let mut observations = tests::GuardianReplayObservationsForTest::default();
        let identity =
            self.load_replay_observed(runtime, guard, session_id, bytes, |candidate| {
                observations.observe(candidate)
            })?;
        let history = tests::VerifiedGuardianReplayHistoryForTest {
            frontier: runtime
                .session()
                .expect("verified replay publishes a session")
                .backend()
                .snapshot(),
            observations,
        };
        Ok((identity, history))
    }

    /// Retain actual Bee source receipts during the same normal replay execution.
    /// Historical observations escape only after every saved receipt verifies.
    #[cfg(test)]
    pub(crate) fn load_replay_observing_level_two_bees_for_test(
        &self,
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
        guard: crate::game_runtime::RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
    ) -> Result<
        (
            crate::game_runtime::RuntimeIdentity,
            tests::VerifiedLevelTwoBeeReplayHistoryForTest,
        ),
        Mc2CampaignReplaySaveError,
    > {
        let mut observations = tests::LevelTwoBeeReplayObservationsForTest::default();
        let identity =
            self.load_replay_observed(runtime, guard, session_id, bytes, |candidate| {
                observations.observe(candidate)
            })?;
        Ok((
            identity,
            tests::VerifiedLevelTwoBeeReplayHistoryForTest {
                frontier: runtime
                    .session()
                    .expect("verified replay publishes a session")
                    .backend()
                    .snapshot(),
                observations,
            },
        ))
    }

    /// Reseal a save with one deliberately wrong expected state for the
    /// replay-verification negative. Gameplay commands and definitions remain
    /// untouched, so only a loader that actually replays can reject it.
    #[cfg(test)]
    pub(crate) fn corrupt_save_expected_state_for_test(bytes: &[u8]) -> Vec<u8> {
        let mut save: Mc2CampaignReplaySave = serde_json::from_slice(bytes).unwrap();
        save.expected_state_hash ^= 1;
        save.receipt_sha256 = save.compute_receipt_sha256();
        serde_json::to_vec(&save).unwrap()
    }

    /// Construct receipt-valid progress negatives and an old-schema save for
    /// focused loader checks, never for a retained route capture.
    #[cfg(test)]
    pub(crate) fn save_with_progress_for_test(
        bytes: &[u8],
        completed_levels: Option<Vec<SemanticLevelId>>,
    ) -> Vec<u8> {
        let mut save: Mc2CampaignReplaySave = serde_json::from_slice(bytes).unwrap();
        save.save_contract = if completed_levels.is_some() {
            MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
        } else {
            LEGACY_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
        }
        .to_owned();
        save.completed_levels = completed_levels;
        if save.completed_levels.is_none() {
            save.goat_audio_start_operation = None;
            save.wind_audio_start_operation = None;
            save.building_audio_start_operation = None;
            save.switch_occupancy_start_operation = None;
            save.worm_body_health_start_operation = None;
            save.economy_audio_start_operation = None;
            save.possession_audio_start_operation = None;
            save.source_results_start_operation = None;
            save.objective_result_start_operation = None;
            save.authored_effect_tiers_start_operation = None;
            save.recovery_admission_start_operation = None;
            save.castle_revival_music_start_operation = None;
            save.cave_physics_start_operation = None;
            save.cave_flight_clearance_start_operation = None;
            save.actor_collision_height_start_operation = None;
            save.house_demolition_source_order_start_operation = None;
            save.castle_economy_history = None;
        }
        save.receipt_sha256 = save.compute_receipt_sha256();
        let bytes = serde_json::to_vec(&save).unwrap();
        if save.completed_levels.is_none() {
            let encoded: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(encoded.receipt_sha256, encoded.compute_receipt_sha256());
            assert!(!encoded.verify(), "the correctly sealed v5 contract is retired");
        }
        bytes
    }

    /// Run a controlled fixture under the historical v8 producer policy.
    #[cfg(test)]
    pub(crate) fn use_v8_producer_policy_for_test(
        runtime: &mut crate::game_runtime::GameRuntime<Mc2CampaignBackend>,
    ) {
        let backend = runtime.session_mut().unwrap().backend_mut();
        backend.hud_admission = None;
        let simulation = backend.campaign.simulation_mut();
        simulation.set_historical_hand_selection_flash(true);
        simulation.set_replay_legacy_goat_audio(true);
        simulation.set_replay_legacy_wind_audio(true);
        simulation.set_replay_legacy_building_audio(true);
        simulation.set_replay_legacy_economy_audio(true);
        simulation.set_replay_legacy_possession_audio(true);
        simulation.set_replay_legacy_spell_pickup(true);
    }

    /// Encode a fixture produced under that policy with a valid v8 receipt.
    #[cfg(test)]
    pub(crate) fn save_as_v8_for_test(bytes: &[u8]) -> Vec<u8> {
        let mut save: Mc2CampaignReplaySave = serde_json::from_slice(bytes).unwrap();
        save.save_contract = super::PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT.to_owned();
        save.goat_audio_start_operation = None;
        save.wind_audio_start_operation = None;
        save.building_audio_start_operation = None;
        save.switch_occupancy_start_operation = None;
        save.worm_body_health_start_operation = None;
        save.economy_audio_start_operation = None;
        save.possession_audio_start_operation = None;
        save.source_results_start_operation = None;
        save.spell_pickup_source_start_operation = None;
        save.objective_result_start_operation = None;
        save.authored_effect_tiers_start_operation = None;
        save.recovery_admission_start_operation = None;
        save.castle_revival_music_start_operation = None;
        save.cave_physics_start_operation = None;
        save.cave_flight_clearance_start_operation = None;
        save.actor_collision_height_start_operation = None;
        save.house_demolition_source_order_start_operation = None;
        save.castle_economy_history = None;
        save.receipt_sha256 = save.compute_receipt_sha256();
        assert!(save.verify(), "the controlled v8 envelope must verify");
        serde_json::to_vec(&save).unwrap()
    }

}
