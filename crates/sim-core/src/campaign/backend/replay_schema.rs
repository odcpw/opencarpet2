use super::{CampaignSnapshot, CampaignBackendError, DefinitionError, GameDefinition, GameCommand, GlobalSpecialState, Mc2GlobalContextChange, Mc2SemanticSpellCarry, RetrySpellBook, SemanticLevelId, hand_flash_is_zero, hex_digest, voxels};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{error::Error, fmt};

// Earlier contracts did not retain ordered animation demands. Replaying them
// cannot reconstruct source animation allocation order; reject instead of
// inventing historical draw inputs.
pub const MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT: &str = "carpet-flight-mc2-campaign-replay-save/v9";
pub(super) const PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT: &str = "carpet-flight-mc2-campaign-replay-save/v8";
pub(super) const PRE_HELP_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT: &str = "carpet-flight-mc2-campaign-replay-save/v7";
pub(super) const LEGACY_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT: &str = "carpet-flight-mc2-campaign-replay-save/v5";
pub const MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_MC2_CAMPAIGN_REPLAY_OPERATIONS: usize = 1_000_000;

pub(super) const fn default_dynamic_lighting() -> bool {
    true
}

const fn dynamic_lighting_is_default(enabled: &bool) -> bool {
    *enabled
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2DynamicLightingChange {
    pub(super) before_operation: usize,
    pub(super) enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2HelpPreferenceChange {
    pub(super) before_operation: usize,
    pub(super) enabled: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2HudAdmissionChange {
    pub(super) before_operation: usize,
    pub(super) top_bar: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2PaletteChange {
    pub(super) before_operation: usize,
    pub(super) brightness: u8,
    pub(super) refade: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mc2PrimaryVisibilityChange {
    pub before_operation: usize,
    pub tick: u64,
    pub identities: Vec<(u16, u32)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animation_demands: Vec<u16>,
}

/// Receipt/decode representation only. Missing historical panel state is
/// resolved against the admitted map after its original receipt verifies;
/// the live authority remains GameRuntime::display_settings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct StoredDisplaySettings {
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) reflections:Option<bool>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) shadows:Option<bool>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) sky:Option<bool>,
    /// Map-only: active saves already carry complete native light history.
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) dynamic_lighting:Option<bool>,
    pub(super) minimap: bool,
    pub(super) top_bar: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) panels_opaque: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) flat_shading: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) viewport_size: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) resolution_mode: Option<u8>,
}

impl Default for StoredDisplaySettings {
    fn default() -> Self { Self { reflections:None,shadows:None,sky:None,dynamic_lighting:None,
        minimap: true, top_bar: true, panels_opaque: None, flat_shading: None, viewport_size: None, resolution_mode: None } }
}

impl StoredDisplaySettings {
    pub(super) fn is_default(&self) -> bool { *self == Self::default() }
    pub(super) fn validate(&self) -> Result<(), Mc2CampaignReplaySaveError> {
        if self.viewport_size.is_some_and(|size| !(16..=40).contains(&size)) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source GAME viewport size is outside 16..40".to_owned(),
            });
        }
        if self.resolution_mode.is_some_and(|mode| mode > 2) {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "source VGA resolution mode is invalid".to_owned(),
            });
        }
        Ok(())
    }
    pub(super) fn resolve(self, map_default: bool) -> crate::game_runtime::DisplaySettings {
        crate::game_runtime::DisplaySettings { minimap: self.minimap, top_bar: self.top_bar,
            reflections:self.reflections.unwrap_or(true),shadows:self.shadows.unwrap_or(true),
            sky:self.sky.unwrap_or(true),dynamic_lighting:self.dynamic_lighting.unwrap_or(true),
            panels_opaque: self.panels_opaque.unwrap_or(map_default), flat_shading: self.flat_shading.unwrap_or(false),
            viewport_size: self.viewport_size.unwrap_or(40), resolution_mode: self.resolution_mode.unwrap_or(0) }
    }
    pub(super) fn toggled(self) -> Self { Self { minimap: !self.minimap, top_bar: !self.top_bar, ..self } }
    pub(super) fn for_map(value: crate::game_runtime::DisplaySettings, map_default: bool) -> Self {
        // Preserve unchanged legacy map bytes only when the omitted value
        // resolves to the same admitted map default.
        Self { minimap: value.minimap, top_bar: value.top_bar,
            reflections:(!value.reflections).then_some(false),shadows:(!value.shadows).then_some(false),
            sky:(!value.sky).then_some(false),dynamic_lighting:(!value.dynamic_lighting).then_some(false),
            panels_opaque: (value.panels_opaque != map_default).then_some(value.panels_opaque),
            flat_shading: value.flat_shading.then_some(true),
            viewport_size: (value.viewport_size != 40).then_some(value.viewport_size),
            resolution_mode: (value.resolution_mode != 0).then_some(value.resolution_mode) }
    }
}

impl From<crate::game_runtime::DisplaySettings> for StoredDisplaySettings {
    fn from(value: crate::game_runtime::DisplaySettings) -> Self {
        Self { minimap: value.minimap, top_bar: value.top_bar, panels_opaque: Some(value.panels_opaque),
            reflections:(!value.reflections).then_some(false),shadows:(!value.shadows).then_some(false),
            sky:(!value.sky).then_some(false),dynamic_lighting:None,
            flat_shading: value.flat_shading.then_some(true),
            viewport_size: (value.viewport_size != 40).then_some(value.viewport_size),
            resolution_mode: (value.resolution_mode != 0).then_some(value.resolution_mode) }
    }
}

/// First replay operations using each Castle economy input. A direct package
/// may have had current collector behavior before shared layouts were supplied.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CastleEconomyHistory {
    pub(super) live_targets_from: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) shared_layouts_from: Option<usize>,
}

impl CastleEconomyHistory {
    pub(super) fn fresh(with_layouts: bool) -> Self {
        Self { live_targets_from: 0, shared_layouts_from: with_layouts.then_some(0) }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mc2CampaignReplaySave {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) cheats_used: bool,
    pub(super) save_contract: String,
    pub(super) paused: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) free_play_all_missions: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) initial_mission_retry: bool,
    /// Older recordings omitted published placement rebinds on carried entry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) rebind_carried_placements: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) initial_retry_spell_book: Option<RetrySpellBook>,
    #[serde(default, skip_serializing_if = "StoredDisplaySettings::is_default")]
    pub(super) initial_display_settings: StoredDisplaySettings,
    #[serde(default, skip_serializing_if = "super::super::objective_speech::SecretAnnouncementState::is_default")]
    pub(super) initial_secret_announcement: super::super::objective_speech::SecretAnnouncementState,
    pub(super) definition: GameDefinition,
    pub(super) semantic_spell_carry: Mc2SemanticSpellCarry,
    #[serde(default, skip_serializing_if = "GlobalSpecialState::is_default")]
    pub(super) initial_global_context: GlobalSpecialState,
    #[serde(default, skip_serializing_if = "hand_flash_is_zero")]
    pub(super) initial_hand_selection_flash_ticks: [u8; 2],
    /// Historical v8/v7 operations had no flash producer. New live operations
    /// start at this verified boundary; no historical command is reinterpreted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) hand_selection_flash_start_operation: Option<usize>,
    /// Older recordings omitted Goat sound preparation. Start the new
    /// producer at the first operation recorded with that policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) goat_audio_start_operation: Option<usize>,
    /// The first operation recorded with the Wind sound producer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) wind_audio_start_operation: Option<usize>,
    /// First operation with the source building-distance audio producer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) building_audio_start_operation: Option<usize>,
    /// First operation using current source-owner resolution for area switches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) switch_occupancy_start_operation: Option<usize>,
    /// First operation using corrected health for newly born Worm bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) worm_body_health_start_operation: Option<usize>,
    /// First operation using the complete economy audio bridge and carrier resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) economy_audio_start_operation: Option<usize>,
    /// First operation using source-correct Possession and claim sounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) possession_audio_start_operation: Option<usize>,
    /// First operation using source-correct Results producers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source_results_start_operation: Option<usize>,
    /// First operation using the source-ordered spell pickup callback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) spell_pickup_source_start_operation: Option<usize>,
    /// First operation with the unpaused source objective-result writer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) objective_result_start_operation: Option<usize>,
    /// First operation using the authored spell tier for grouped Meteor and Wind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) authored_effect_tiers_start_operation: Option<usize>,
    /// First operation applying the source action/life gate to recovery input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) recovery_admission_start_operation: Option<usize>,
    /// First operation with the source Castle-revival music reset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) castle_revival_music_start_operation: Option<usize>,
    /// First operation using the corrected cave ceiling and collector speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cave_physics_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cave_flight_clearance_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) actor_collision_height_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) house_demolition_source_order_start_operation: Option<usize>,
    /// Boundaries for supplied Castle layouts and live collector assignments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) castle_economy_history: Option<CastleEconomyHistory>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) global_context_changes: Vec<Mc2GlobalContextChange>,
    #[serde(
        default = "default_dynamic_lighting",
        skip_serializing_if = "dynamic_lighting_is_default"
    )]
    pub(super) initial_dynamic_lighting: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) dynamic_lighting_changes: Vec<Mc2DynamicLightingChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) help_preference_changes: Vec<Mc2HelpPreferenceChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) hud_admission_changes: Vec<Mc2HudAdmissionChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) palette_changes: Vec<Mc2PaletteChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) primary_visibility_changes: Vec<Mc2PrimaryVisibilityChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) voxel_mode_changes: Vec<voxels::VoxelModeChange>,
    // v5 did not retain the campaign frontier. Omission must remain omission
    // when checking its original receipt; it cannot imply earned completions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) completed_levels: Option<Vec<SemanticLevelId>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) level_statistics: Vec<crate::game_runtime::CompletedLevelStatistics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) secret_flow: Option<crate::game_runtime::secret_flow::SecretFlowState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) retained_campaign: Option<crate::game_runtime::CampaignSaveState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) initial_secret_continuation: Option<sim_definition::runtime_flow::RuntimeFlowSecretEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) initial_mission_rewards: Option<super::super::rewards::MissionRewards>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) initial_final_reward: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) played_cutscenes: Option<u8>,
    pub(super) operations: Vec<crate::game_runtime::ReplayOperation<GameCommand>>,
    pub(super) expected_tick: u64,
    pub(super) expected_state_hash: u64,
    pub(super) expected_terrain_hash: u64,
    pub(super) expected_effect_head: u64,
    pub(super) expected_effect_journal_sha256: String,
    pub(super) receipt_sha256: String,
}

#[derive(Serialize)]
pub(super) struct Mc2CampaignReplaySavePayload<'a> {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) cheats_used: bool,
    pub(super) save_contract: &'a str,
    pub(super) paused: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) free_play_all_missions: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) initial_mission_retry: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) rebind_carried_placements: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) initial_retry_spell_book: &'a Option<RetrySpellBook>,
    #[serde(skip_serializing_if = "StoredDisplaySettings::is_default")]
    pub(super) initial_display_settings: StoredDisplaySettings,
    #[serde(skip_serializing_if = "super::super::objective_speech::SecretAnnouncementState::is_default")]
    pub(super) initial_secret_announcement: super::super::objective_speech::SecretAnnouncementState,
    pub(super) definition: &'a GameDefinition,
    pub(super) semantic_spell_carry: &'a Mc2SemanticSpellCarry,
    #[serde(skip_serializing_if = "GlobalSpecialState::is_default")]
    pub(super) initial_global_context: &'a GlobalSpecialState,
    #[serde(skip_serializing_if = "hand_flash_is_zero")]
    pub(super) initial_hand_selection_flash_ticks: [u8; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) hand_selection_flash_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) goat_audio_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) wind_audio_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) building_audio_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) switch_occupancy_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) worm_body_health_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) economy_audio_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) possession_audio_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) source_results_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) spell_pickup_source_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) objective_result_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) authored_effect_tiers_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) recovery_admission_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) castle_revival_music_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cave_physics_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cave_flight_clearance_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) actor_collision_height_start_operation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) house_demolition_source_order_start_operation: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) castle_economy_history: Option<CastleEconomyHistory>,
    #[serde(skip_serializing_if = "<[Mc2GlobalContextChange]>::is_empty")]
    pub(super) global_context_changes: &'a [Mc2GlobalContextChange],
    #[serde(skip_serializing_if = "dynamic_lighting_is_default")]
    pub(super) initial_dynamic_lighting: bool,
    #[serde(skip_serializing_if = "<[Mc2DynamicLightingChange]>::is_empty")]
    pub(super) dynamic_lighting_changes: &'a [Mc2DynamicLightingChange],
    #[serde(skip_serializing_if = "<[Mc2HelpPreferenceChange]>::is_empty")]
    pub(super) help_preference_changes: &'a [Mc2HelpPreferenceChange],
    #[serde(skip_serializing_if = "<[Mc2HudAdmissionChange]>::is_empty")]
    pub(super) hud_admission_changes: &'a [Mc2HudAdmissionChange],
    #[serde(skip_serializing_if = "<[Mc2PaletteChange]>::is_empty")]
    pub(super) palette_changes: &'a [Mc2PaletteChange],
    #[serde(skip_serializing_if = "<[Mc2PrimaryVisibilityChange]>::is_empty")]
    pub(super) primary_visibility_changes: &'a [Mc2PrimaryVisibilityChange],
    #[serde(skip_serializing_if = "<[voxels::VoxelModeChange]>::is_empty")]
    pub(super) voxel_mode_changes: &'a [voxels::VoxelModeChange],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) completed_levels: Option<&'a [SemanticLevelId]>,
    #[serde(skip_serializing_if = "<[crate::game_runtime::CompletedLevelStatistics]>::is_empty")]
    pub(super) level_statistics: &'a [crate::game_runtime::CompletedLevelStatistics],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) secret_flow: Option<&'a crate::game_runtime::secret_flow::SecretFlowState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) retained_campaign: Option<&'a crate::game_runtime::CampaignSaveState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) initial_secret_continuation: Option<&'a sim_definition::runtime_flow::RuntimeFlowSecretEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) initial_mission_rewards: Option<super::super::rewards::MissionRewards>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) initial_final_reward: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) played_cutscenes: Option<u8>,
    pub(super) operations: &'a [crate::game_runtime::ReplayOperation<GameCommand>],
    pub(super) expected_tick: u64,
    pub(super) expected_state_hash: u64,
    pub(super) expected_terrain_hash: u64,
    pub(super) expected_effect_head: u64,
    pub(super) expected_effect_journal_sha256: &'a str,
}

impl Mc2CampaignReplaySave {
    pub(super) fn new(
        paused: bool,
        definition: GameDefinition,
        semantic_spell_carry: Mc2SemanticSpellCarry,
        completed_levels: Vec<SemanticLevelId>,
        operations: Vec<crate::game_runtime::ReplayOperation<GameCommand>>,
        snapshot: &CampaignSnapshot,
    ) -> Self {
        let mut save = Self {
            save_contract: MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT.to_owned(),
            paused,
            free_play_all_missions: false,
            cheats_used: false,
            initial_mission_retry: false,
            rebind_carried_placements: false,
            initial_retry_spell_book: None,
            initial_display_settings: StoredDisplaySettings::default(),
            initial_secret_announcement: super::super::objective_speech::SecretAnnouncementState::default(),
            definition,
            semantic_spell_carry,
            initial_global_context: GlobalSpecialState::default(),
            initial_hand_selection_flash_ticks: [0; 2],
            hand_selection_flash_start_operation: None,
            goat_audio_start_operation: Some(0),
            wind_audio_start_operation: Some(0),
            building_audio_start_operation: Some(0),
            switch_occupancy_start_operation: Some(0),
            worm_body_health_start_operation: Some(0),
            economy_audio_start_operation: Some(0),
            possession_audio_start_operation: Some(0),
            source_results_start_operation: Some(0),
            spell_pickup_source_start_operation: Some(0),
            objective_result_start_operation: Some(0),
            authored_effect_tiers_start_operation: Some(0),
            recovery_admission_start_operation: Some(0),
            castle_revival_music_start_operation: Some(0),
            cave_physics_start_operation: Some(0),
            cave_flight_clearance_start_operation: Some(0),
            actor_collision_height_start_operation: Some(0),
            house_demolition_source_order_start_operation: Some(0),
            castle_economy_history: Some(CastleEconomyHistory::fresh(false)),
            global_context_changes: Vec::new(),
            initial_dynamic_lighting: true,
            dynamic_lighting_changes: Vec::new(),
            help_preference_changes: Vec::new(),
            hud_admission_changes: Vec::new(),
            palette_changes: Vec::new(),
            primary_visibility_changes: Vec::new(),
            voxel_mode_changes: Vec::new(),
            completed_levels: Some(completed_levels),
            level_statistics: Vec::new(),
            secret_flow: None,
            retained_campaign: None,
            initial_secret_continuation: None,
            initial_mission_rewards: None,
            initial_final_reward: None,
            played_cutscenes: None,
            operations,
            expected_tick: snapshot.tick,
            expected_state_hash: snapshot.state_hash,
            expected_terrain_hash: snapshot.terrain_hash,
            expected_effect_head: snapshot.effect_head,
            expected_effect_journal_sha256: snapshot.effect_journal_sha256.clone(),
            receipt_sha256: String::new(),
        };
        save.receipt_sha256 = save.compute_receipt_sha256();
        save
    }

    pub(super) fn compute_receipt_sha256(&self) -> String {
        let payload = Mc2CampaignReplaySavePayload {
            save_contract: &self.save_contract,
            paused: self.paused,
            free_play_all_missions: self.free_play_all_missions,
            cheats_used: self.cheats_used,
            initial_mission_retry: self.initial_mission_retry,
            rebind_carried_placements: self.rebind_carried_placements,
            initial_retry_spell_book: &self.initial_retry_spell_book,
            initial_display_settings: self.initial_display_settings,
            initial_secret_announcement: self.initial_secret_announcement,
            definition: &self.definition,
            semantic_spell_carry: &self.semantic_spell_carry,
            initial_global_context: &self.initial_global_context,
            initial_hand_selection_flash_ticks: self.initial_hand_selection_flash_ticks,
            hand_selection_flash_start_operation: self.hand_selection_flash_start_operation,
            goat_audio_start_operation: self.goat_audio_start_operation,
            wind_audio_start_operation: self.wind_audio_start_operation,
            building_audio_start_operation: self.building_audio_start_operation,
            switch_occupancy_start_operation: self.switch_occupancy_start_operation,
            worm_body_health_start_operation: self.worm_body_health_start_operation,
            economy_audio_start_operation: self.economy_audio_start_operation,
            possession_audio_start_operation: self.possession_audio_start_operation,
            source_results_start_operation: self.source_results_start_operation,
            spell_pickup_source_start_operation: self.spell_pickup_source_start_operation,
            objective_result_start_operation: self.objective_result_start_operation,
            authored_effect_tiers_start_operation: self.authored_effect_tiers_start_operation,
            recovery_admission_start_operation: self.recovery_admission_start_operation,
            castle_revival_music_start_operation: self.castle_revival_music_start_operation,
            cave_physics_start_operation: self.cave_physics_start_operation,
            cave_flight_clearance_start_operation: self.cave_flight_clearance_start_operation,
            actor_collision_height_start_operation: self.actor_collision_height_start_operation,
            house_demolition_source_order_start_operation: self.house_demolition_source_order_start_operation,
            castle_economy_history: self.castle_economy_history,
            global_context_changes: &self.global_context_changes,
            initial_dynamic_lighting: self.initial_dynamic_lighting,
            dynamic_lighting_changes: &self.dynamic_lighting_changes,
            help_preference_changes: &self.help_preference_changes,
            hud_admission_changes: &self.hud_admission_changes,
            palette_changes: &self.palette_changes,
            primary_visibility_changes: &self.primary_visibility_changes,
            voxel_mode_changes: &self.voxel_mode_changes,
            completed_levels: self.completed_levels.as_deref(),
            level_statistics: &self.level_statistics,
            secret_flow: self.secret_flow.as_ref(),
            retained_campaign: self.retained_campaign.as_ref(),
            initial_secret_continuation: self.initial_secret_continuation.as_ref(),
            initial_mission_rewards: self.initial_mission_rewards,
            initial_final_reward: self.initial_final_reward,
            played_cutscenes: self.played_cutscenes,
            operations: &self.operations,
            expected_tick: self.expected_tick,
            expected_state_hash: self.expected_state_hash,
            expected_terrain_hash: self.expected_terrain_hash,
            expected_effect_head: self.expected_effect_head,
            expected_effect_journal_sha256: &self.expected_effect_journal_sha256,
        };
        let bytes =
            serde_json::to_vec(&payload).expect("MC2 replay-save receipt payload is serializable");
        hex_digest(Sha256::digest(bytes).into())
    }

    pub(super) fn verify(&self) -> bool {
        let historical_fields_absent = !self.free_play_all_missions && !self.initial_mission_retry && !self.rebind_carried_placements && self.initial_retry_spell_book.is_none() && self.initial_hand_selection_flash_ticks == [0; 2]
            && self.hand_selection_flash_start_operation.is_none()
            && self.goat_audio_start_operation.is_none()
            && self.wind_audio_start_operation.is_none()
            && self.building_audio_start_operation.is_none()
            && self.switch_occupancy_start_operation.is_none()
            && self.worm_body_health_start_operation.is_none()
            && self.economy_audio_start_operation.is_none()
            && self.possession_audio_start_operation.is_none()
            && self.source_results_start_operation.is_none()
            && self.spell_pickup_source_start_operation.is_none()
            && self.objective_result_start_operation.is_none()
            && self.authored_effect_tiers_start_operation.is_none()
            && self.recovery_admission_start_operation.is_none()
            && self.castle_revival_music_start_operation.is_none()
            && self.cave_physics_start_operation.is_none()
            && self.cave_flight_clearance_start_operation.is_none()
            && self.actor_collision_height_start_operation.is_none()
            && self.house_demolition_source_order_start_operation.is_none()
            && self.castle_economy_history.is_none()
            && self.hud_admission_changes.is_empty()
            && self.palette_changes.is_empty()
            && self.global_context_changes.iter().all(|change| change.hand_selection_flash_ticks.is_none()
                && change.source_speed_index.is_none() && change.speed_action.is_none());
        ((self.save_contract == MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
            || (self.save_contract == PRE_HAND_FLASH_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
                && historical_fields_absent)
            || (self.save_contract == PRE_HELP_MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT
                && self.help_preference_changes.is_empty()
                && historical_fields_absent))
            && self.completed_levels.is_some())
            && self.receipt_sha256 == self.compute_receipt_sha256()
    }
}

#[derive(Debug)]
pub enum Mc2CampaignReplaySaveError {
    InvalidMode,
    InvalidSave { message: String },
    Definition(DefinitionError),
    Runtime(crate::game_runtime::RuntimeTransitionError),
    Restore(crate::game_runtime::RestorePlayingError<CampaignBackendError>),
}

impl fmt::Display for Mc2CampaignReplaySaveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMode => formatter.write_str(
                "MC2 campaign replay saves require a Playing or quiescent Paused runtime",
            ),
            Self::InvalidSave { message } => {
                write!(formatter, "invalid MC2 replay save: {message}")
            }
            Self::Definition(error) => error.fmt(formatter),
            Self::Runtime(error) => error.fmt(formatter),
            Self::Restore(error) => error.fmt(formatter),
        }
    }
}

impl Error for Mc2CampaignReplaySaveError {}
