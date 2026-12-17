#![allow(dead_code)]
//! Direct Rust bridge to `sim-capi` (`mc_game_runtime_*`, `mc_native_campaign_*`).
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
#[cfg(test)]
use std::path::Path;
use std::sync::Arc;

pub use sim_core::game_runtime::preferences::PlayerPreferences;

mod play_report;
use play_report::PlayReport;
use crate::audio::PcmClip;

use sim_capi::MC_CAMPAIGN_FIREBALL_LAUNCH_ASSET_REF;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FrameInfo {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub width: u16,
    pub height: u16,
    pub stride: u16,
    pub reserved_0: u16,
    pub index_bytes: u32,
    pub palette_bytes: u32,
    pub index_hash: u64,
    pub palette_hash: u64,
    pub terrain_input_hash: u64,
    pub terrain_command_hash: u64,
    pub package_sha256: [u8; 32],
    pub cache_content_sha256: [u8; 32],
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PresentationFrameQuery {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub presentation_revision: u64,
    pub viewport_width: u16,
    pub viewport_height: u16,
    pub screen_stride: u16,
    pub reserved_0: u16,
    pub configured_blur_mode: u8,
    pub blur_capability: u8,
    pub high_speed_system: u8,
    pub scratch_present: u8,
    pub vga_resolution: u8,
    pub spatial_smoothing: u8,
    pub minimap_enabled: u8,
    pub top_bar_enabled: u8,
    pub menu_overlay: u8,
    pub game_paused: u8,
    pub level_end: u8,
    pub objective_selector: u8,
    pub objective_textbox: u8,
    pub tutorial_or_briefing: u8,
    pub help_popup: u8,
    pub debug_text: u8,
    pub reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PresentationFrameInfo {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub presentation_revision: u64,
    pub immutable_input_hash: u64,
    pub width: u16,
    pub height: u16,
    pub stride: u16,
    pub viewport_width: u16,
    pub index_bytes: u32,
    pub provenance_bytes: u32,
    pub flags: u32,
    pub effective_postprocess_mode: u8,
    pub history_state: u8,
    pub newly_committed: u8,
    pub reserved_0: u8,
    pub index_hash: u64,
    pub provenance_hash: u64,
    pub lighting_hash: u64,
    pub source_arena_hash: u64,
    pub overlay_pixels_written: u32,
    pub overlay_stage_count: u16,
    pub reserved_1: u16,
    pub reserved: [u32; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MinimapState {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub local_player_entity_index: u16,
    pub reserved_0: u16,
    pub entity_count: u32,
    pub mark_count: u32,
    pub entity_hash: u64,
    pub mark_hash: u64,
    pub visibility_flags: u32,
    pub reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MinimapEntity {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub source_order: u16,
    pub subject_entity_index: u16,
    pub x: i16,
    pub y: i16,
    pub selector: u16,
    pub palette_index: u8,
    pub kind: u8,
    pub size: u8,
    pub anchor: u8,
    pub help_selector: u8,
    pub visible: u8,
    pub reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MinimapMark {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub source_order: u16,
    pub subject_entity_index: u16,
    pub x: i16,
    pub y: i16,
    pub palette_index: u8,
    pub kind: u8,
    pub help_selector: u8,
    pub visible: u8,
    pub reserved: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EventQuery {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub cursor: u64,
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EventBatch {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub next_cursor: u64,
    pub head: u64,
    pub written: u32,
    pub has_more: u8,
    pub reserved_0: [u8; 3],
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CampaignEffect {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub sequence: u64,
    pub state_hash: u64,
    pub kind: u32,
    pub code: u32,
    pub entity_index: u16,
    pub player_index: i16,
    pub value_0: i32,
    pub value_1: i32,
    pub asset_ref_index: u32,
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ObjectiveStageState {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub objective_slot: u8,
    pub stage_slot: u8,
    pub is_level_end: u8,
    pub done: u8,
    pub text_selector: u8,
    pub stage_state: u8,
    pub stage_kind: i8,
    pub stage_flags: i8,
    pub axis_x: i16,
    pub axis_y: i16,
    pub relation_domain: u8,
    pub reserved_0: u8,
    pub relation_value: u16,
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct AudioCommand {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub event_sequence: u64,
    pub state_hash: u64,
    pub asset_ref_index: u32,
    pub relative_x: i32,
    pub relative_y: i32,
    pub relative_z: i32,
    pub playback_rate_hz: u32,
    pub sound_id: u16,
    pub entity_index: u16,
    pub player_index: i16,
    pub sound_flags: i16,
    pub volume_q15: u16,
    pub pan_q16: u16,
    pub rate_delta_percent: i16,
    pub voice_index: u16,
    pub play_type: u8,
    pub loop_count: i8,
    pub action: u8,
    pub pooled_flush_rank: u8,
    pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HudSpellSlot {
    pub holder_entity_index: u16,
    pub parent_entity_index: u16,
    pub raw_spell_selector: i16,
    pub color_index: u8,
    pub model: u8,
    pub tier: i8,
    pub action: u8,
    pub action_marker: i8,
    pub active_value: i16,
    pub activation_value: u16,
    pub control_flags: u32,
    pub max_mana: i32,
    pub mana_regen: i32,
    pub caster_mana: i32,
    pub frame_selector: u16,
    pub icon_selector: u16,
    pub level_text_selector: u8,
    pub draw_admitted: u8,
    pub help_unavailable: u8,
    pub reserved_padding: u8,
    pub reserved: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HudSnapshot {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub local_player_slot: u8,
    pub local_player_active: u8,
    pub local_player_color_index: u8,
    pub hit_frame_time_pre_draw: u8,
    pub local_player_entity_index: u16,
    pub color_phase_1: u8,
    pub color_phase_2: u8,
    pub local_player_control_flags: u32,
    pub local_player_life: i32,
    pub local_player_max_life: i32,
    pub local_player_mana: i32,
    pub local_player_max_mana: i32,
    pub global_mana_denominator: i32,
    pub minimap_panel_selector: u16,
    pub castle_panel_selector: u16,
    pub balloon_panel_selector: u16,
    pub player_panel_selector: u16,
    pub player_icon_selector: u16,
    pub life_mana_icon_selector: u16,
    pub life_palette_index: u8,
    pub mana_palette_index: u8,
    pub mana_max_palette_index: u8,
    pub reserved_0: u8,
    pub nyphur: [u64; 13],
    pub left: HudSpellSlot,
    pub right: HudSpellSlot,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MusicSnapshot {
    pub abi_version: u32,
    pub struct_size: u32,
    pub generation: u64,
    pub tick: u64,
    pub asset_slot: u32,
    pub start_count: u32,
    pub update_count: u32,
    pub fade_callback_count: u32,
    pub stop_count: u32,
    pub end_count: u32,
    pub initialized: u8,
    pub loaded: u8,
    pub active: u8,
    pub playing: u8,
    pub track: u8,
    pub volume: u8,
    pub updates_enabled: u8,
    pub timer_active: u8,
    pub target_mode: u8,
    pub direction: i8,
    pub current_units: u8,
    pub timer_multiplier: u8,
    pub timer_hz: u16,
    pub reserved_0: u16,
    pub state_hash: u64,
    pub reserved: [u32; 2],
}

unsafe extern "C" {
    fn mc_game_runtime_create_v1(out_handle: *mut u64) -> i32;
    fn mc_game_runtime_destroy_v1(handle: u64) -> i32;
    fn mc_game_runtime_identity_json_v1(handle: u64, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    fn mc_game_runtime_bootstrap_package_set_json_v1(handle: u64, outer_gen: u64, json: *const u8, len: u32) -> i32;
    fn mc_game_runtime_cancel_loading_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_open_level_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_restart_new_game_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_show_new_game_map_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_close_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_game_runtime_pause_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_resume_v1(handle: u64, outer_gen: u64) -> i32;
    fn mc_game_runtime_player_menu_state_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, out_state: *mut u8) -> i32;
    fn mc_game_runtime_campaign_menu_command_json_v1(handle: u64, outer_gen: u64, json: *const u8, len: u32) -> i32;
    fn mc_game_runtime_media_command_json_v1(handle: u64, outer_gen: u64, json: *const u8, len: u32) -> i32;
    fn mc_game_runtime_preferences_command_json_v1(handle: u64, outer_gen: u64, json: *const u8, len: u32) -> i32;
    fn mc_game_runtime_finish_mission_if_ready_result_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, out_changed: *mut u8) -> i32;
    fn mc_game_session_step_json_v1(handle: u64, sess_gen: u64, expected_tick: u64, json: *const u8, len: u32) -> i32;
    fn mc_game_session_events_json_v1(handle: u64, sess_gen: u64, expected_tick: u64, cursor: u64, limit: u32, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    fn mc_native_campaign_day_indexed_frame_render(handle: u64, sess_gen: u64, tick: u64, out_info: *mut FrameInfo, info_size: u32) -> i32;
    fn mc_native_campaign_day_indexed_frame_copy(handle: u64, sess_gen: u64, tick: u64, idx: *mut u8, idx_cap: u32, pal: *mut u8, pal_cap: u32, out_idx: *mut u32, out_pal: *mut u32) -> i32;
    fn mc_native_campaign_scene_frame_copy(handle: u64, sess_gen: u64, tick: u64, idx: *mut u8, cap: u32, out_written: *mut u32, out_rev: *mut u64, out_blur: *mut u8, out_exit: *mut u8, out_sprites: *mut u8) -> i32;
    fn mc_native_campaign_presentation_frame_copy(handle: u64, query: *const PresentationFrameQuery, idx: *mut u8, idx_cap: u32, prov: *mut u8, prov_cap: u32, out_info: *mut PresentationFrameInfo, info_size: u32) -> i32;
    fn mc_native_campaign_minimap_state(handle: u64, sess_gen: u64, tick: u64, out: *mut MinimapState, size: u32) -> i32;
    fn mc_native_campaign_minimap_terrain_coverage_copy(handle: u64, sess_gen: u64, tick: u64, buf: *mut u8, cap: u32, out_written: *mut u32) -> i32;
    fn mc_native_campaign_minimap_entities_copy(handle: u64, sess_gen: u64, tick: u64, start: u32, out: *mut MinimapEntity, cap: u32, elem_size: u32, out_written: *mut u32) -> i32;
    fn mc_native_campaign_minimap_marks_copy(handle: u64, sess_gen: u64, tick: u64, start: u32, out: *mut MinimapMark, cap: u32, elem_size: u32, out_written: *mut u32) -> i32;
    fn mc_native_campaign_world_map_copy(handle: u64, sess_gen: u64, tick: u64, idx: *mut u8, idx_cap: u32, pal: *mut u8, pal_cap: u32, ents: *mut MinimapEntity, ents_cap: u32, marks: *mut MinimapMark, marks_cap: u32, out_state: *mut MinimapState, state_size: u32) -> i32;
    fn mc_native_campaign_presentation_events_copy_since_v1(handle: u64, query: *const EventQuery, rows: *mut CampaignEffect, cap: u32, elem_size: u32, out_batch: *mut EventBatch, batch_size: u32) -> i32;
    fn mc_native_campaign_objective_stage_state(handle: u64, sess_gen: u64, obj_slot: u8, stage_slot: u8, out: *mut ObjectiveStageState, size: u32) -> i32;
    fn mc_native_campaign_day_hud_state(handle: u64, sess_gen: u64, tick: u64, out: *mut HudSnapshot, size: u32) -> i32;
    fn mc_native_campaign_day_music_state(handle: u64, sess_gen: u64, tick: u64, out: *mut MusicSnapshot, size: u32) -> i32;
    fn mc_native_campaign_day_music_advance(handle: u64, sess_gen: u64, tick: u64, callbacks: u32, out: *mut MusicSnapshot, size: u32) -> i32;
    fn mc_game_runtime_audio_sample_copy_v1(
        handle: u64, session_gen: u64, asset_ref_index: u32,
        out: *mut u8, cap: u32, len: *mut u32,
    ) -> i32;
    fn mc_game_runtime_audio_command_for_event_v1(handle: u64, sess_gen: u64, seq: u64, out: *mut AudioCommand, size: u32) -> i32;
    fn mc_game_runtime_audio_command_release_v1(handle: u64, sess_gen: u64, seq: u64) -> i32;
    fn mc_game_runtime_audio_command_discard_v1(handle: u64, sess_gen: u64, seq: u64) -> i32;
    fn mc_game_runtime_audio_voice_complete_v1(handle: u64, sess_gen: u64, voice_idx: u16, seq: u64) -> i32;
    fn mc_game_runtime_toggle_icons_map_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_game_runtime_toggle_panel_transparency_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_game_runtime_toggle_flat_shading_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_game_runtime_toggle_player_names_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_game_runtime_paused_frame_timed_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, elapsed_centiseconds: u32, show_objective: u8) -> i32;
    fn mc_game_runtime_source_speed_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, secondary: u8) -> i32;
    fn mc_game_runtime_source_resolution_toggle_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64) -> i32;
    fn mc_native_campaign_prepare_world_frame_v1(handle: u64, generation: u64, tick: u64) -> i32;
    fn mc_native_campaign_low_frame_copy_v1(handle: u64, sess_gen: u64, tick: u64, indices: *mut u8, indices_cap: u32, palette: *mut u8, palette_cap: u32, out_indices: *mut u32, out_palette: *mut u32) -> i32;
    fn mc_native_campaign_high_frame_copy_v1(handle: u64, sess_gen: u64, tick: u64, map_viewport: u8, indices: *mut u8, indices_cap: u32, palette: *mut u8, palette_cap: u32, out_indices: *mut u32, out_palette: *mut u32) -> i32;
    fn mc_game_runtime_source_viewport_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, action: u8) -> i32;
    #[cfg(test)]
    fn mc_game_session_snapshot_json_v1(handle: u64, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    #[cfg(test)]
    fn mc_game_runtime_save_replay_json_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    fn mc_game_runtime_save_world_json_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    fn mc_game_runtime_load_replay_with_retained_packages_json_v1(handle: u64, outer_gen: u64, source_handle: u64, source_gen: u64, inherit_source_context: u8, packages_json: *const u8, packages_len: u32, replay_json: *const u8, replay_len: u32) -> i32;
    fn mc_game_runtime_load_world_with_retained_packages_json_v1(handle: u64, outer_gen: u64, source_handle: u64, source_gen: u64, inherit_source_context: u8, packages_json: *const u8, packages_len: u32, replay_json: *const u8, replay_len: u32) -> i32;
    fn mc_game_runtime_render_observation_copy_v1(handle: u64, outer_gen: u64, sess_gen: u64, tick: u64, buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
    fn mc_native_last_error_length(out_len: *mut u32) -> i32;
    fn mc_native_last_error_copy(buf: *mut u8, cap: u32, out_len: *mut u32) -> i32;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackageInput {
    pub package_dir: String,
    pub owner_cache_path: String,
    pub presentation_cache_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gameplay_cache_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authored_workspace_path: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MediaAction {
    pub op: String,
    pub value: i32,
    pub asset_path: Option<String>,
    pub volume_units: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CreditsSnapshot {
    pub cursor: usize,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CampaignReturnSnapshot {
    pub phase: String,
    pub blocking: bool,
    pub credits: Option<CreditsSnapshot>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MediaSnapshot {
    pub epoch: u32,
    pub active: bool,
    pub clip_id: String,
    pub frame_index: i32,
    pub fade_in_level: u32,
    pub fade_out_level: u32,
    pub frames_path: String,
    pub width: u32,
    pub height: u32,
    pub subtitle: Option<String>,
    #[serde(default)]
    pub subtitle_index: Option<u32>,
    pub subtitle_viewport_offset: usize,
    pub actions: Vec<MediaAction>,
    pub error: Option<String>,
    pub clear_input: bool,
    pub campaign_return: Option<CampaignReturnSnapshot>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CampaignSpeechSegment {
    pub track: u32,
    pub segment: u32,
    pub start_ms: u32,
    pub length_ms: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CampaignMenuSnapshot {
    pub phase: String,
    pub completed_level_id: Option<String>,
    pub completed_levels: Vec<String>,
    pub available_levels: Vec<String>,
    pub selected_level_id: Option<String>,
    pub briefing_level_id: Option<String>,
    pub briefing_text_level_id: Option<String>,
    #[serde(default)]
    pub briefing_speech: Option<CampaignSpeechSegment>,
    pub completion_statistics: Option<Value>,
    #[serde(default)]
    pub level_statistics: Vec<CompletedLevelStatistics>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CompletedLevelStatistics {
    pub level_id: String,
    pub statistics: Value,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SecretCampaignSnapshot {
    #[serde(default)]
    pub discovered_levels: Vec<String>,
    #[serde(default)]
    pub completed_levels: Vec<String>,
    #[serde(default)]
    pub level_statistics: Vec<CompletedLevelStatistics>,
}

fn campaign_statistics_for_level(
    menu: &CampaignMenuSnapshot,
    secret: Option<&SecretCampaignSnapshot>,
    level: &str,
) -> Option<Value> {
    if menu.completed_level_id.as_deref() == Some(level) {
        if let Some(stats) = &menu.completion_statistics { return Some(stats.clone()); }
    }
    if let Some(row) = menu.level_statistics.iter().find(|row| row.level_id == level) {
        return Some(row.statistics.clone());
    }
    let secret = secret?;
    if !secret.completed_levels.iter().any(|id| id == level) { return None; } // ubs:ignore — semantic mission IDs are public identifiers.
    secret.level_statistics.iter().find(|row| row.level_id == level).map(|row| row.statistics.clone()) // ubs:ignore — semantic mission IDs are public identifiers.
}

#[cfg(test)]
mod campaign_statistics_tests {
    use super::{CampaignMenuSnapshot, SecretCampaignSnapshot, campaign_statistics_for_level};
    use serde_json::json;

    #[test]
    fn ordinary_and_all_secret_statistics_survive_the_runtime_projection() {
        let menu: CampaignMenuSnapshot = serde_json::from_value(json!({
            "phase":"mission_select", "completed_level_id":null,
            "completed_levels":["ordinary"], "available_levels":["ordinary"],
            "selected_level_id":"ordinary", "briefing_level_id":"ordinary",
            "completion_statistics":null,
            "level_statistics":[{"level_id":"ordinary", "statistics":{"spells_found_percent":37}}]
        })).unwrap();
        let rows: Vec<_> = (30..35).map(|index| json!({
            "level_id": format!("secret{index}"), "statistics":{"spells_found_percent":index}
        })).collect();
        let secret: SecretCampaignSnapshot = serde_json::from_value(json!({
            "discovered_levels": (30..35).map(|i| format!("secret{i}")).collect::<Vec<_>>(),
            "completed_levels": (30..35).map(|i| format!("secret{i}")).collect::<Vec<_>>(),
            "level_statistics":rows
        })).unwrap();
        assert_eq!(campaign_statistics_for_level(&menu, Some(&secret), "ordinary").unwrap()["spells_found_percent"], 37);
        for index in 30..35 {
            assert_eq!(campaign_statistics_for_level(&menu, Some(&secret), &format!("secret{index}")).unwrap()["spells_found_percent"], index);
        }
        assert!(campaign_statistics_for_level(&menu, Some(&secret), "undiscovered").is_none());
    }
}

#[derive(Clone, Debug, Default)]
pub struct SourceCastleStatus {
    pub stage: u8,
    pub panel_selector: u16,
    pub icon_selector: u16,
    pub life: i32,
    pub max_life: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub owner_mana_aggregate: i32,
}

#[derive(Clone, Debug, Default)]
pub struct SourceBalloonStatus {
    pub present: bool,
    pub life: i32,
    pub max_life: i32,
    pub mana: i32,
    pub max_mana: i32,
}

#[derive(Clone, Debug, Default)]
pub struct SourceTopStatus {
    pub castle: Option<SourceCastleStatus>,
    pub balloon_panel_selector: u16,
    pub balloon_icon_selector: u16,
    pub balloons: [SourceBalloonStatus; 3],
    pub mana_goal_percent: i16,
    pub goal_palette_index: u8,
}

#[derive(Clone, Debug)]
pub struct SpellMenuArtwork {
    pub grid_icon: u16,
    pub tier_icons: [u16; 3],
}

#[derive(Clone, Debug)]
pub struct SpellMenuHelp {
    pub is_standard: bool,
    pub selected_tier: i8,
    pub castle_blocked: [bool; 3],
    pub definition_enabled: bool,
    pub blink_hidden: bool,
    pub discovered: bool,
    pub tier_mana_costs: [i32; 3],
    pub experience: i32,
    pub experience_thresholds: [i32; 3],
}

#[derive(Clone, Debug)]
pub struct PlayerSpellRow {
    pub id: String,
    pub display_name: String,
    pub acquired: bool,
    pub holder_actor: Option<u64>,
    pub selected: bool,
    pub tier: i8,
    pub unlocked_tier: u8,
    pub menu_slot: u8,
    pub menu_artwork: Option<SpellMenuArtwork>,
    pub menu_help: Option<SpellMenuHelp>,
    pub marked_hand: u8, // 0=none, 1=left, 2=right
}

#[derive(Clone, Debug)]
pub struct ScoreboardPlayer {
    pub source_slot: u8,
    pub display_name: String,
    pub outline_palette_index: u8,
    pub text_palette_index: u8,
    pub max_mana: i32,
    pub kills8: [i16; 8],
}

#[derive(Clone, Debug)]
pub struct ParticipantNotification {
    pub is_local: bool,
    pub display_name: String,
    pub kind: String,
    pub remaining_frames: i16,
}

#[derive(Clone, Debug, Default)]
pub struct RenderObservation {
    pub session_generation: u64,
    pub tick: u64,
    pub effect_head: u64,
    pub player_x: i32,
    pub player_y: i32,
    pub player_life: i32,
    pub player_mana: i32,
    pub map_open: bool,
    pub spells_open: bool,
    pub player_information_open: bool,
    pub return_to_title_requested: bool,
    pub panels_opaque: bool,
    pub wizard_colors: [u8; 2],
    pub scoreboard: Vec<ScoreboardPlayer>,
    pub participant_notifications: Vec<ParticipantNotification>,
    pub player_spells: Vec<PlayerSpellRow>,
    pub objective_total_count: u32,
    pub objective_textbox_ticks: u8,
    pub objective_secret_announcement_record: Option<u16>,
    pub exit_sequence_active: bool,
    pub entity_positions: Vec<(u16, i32, i32)>,
    pub hand_flash_ticks: [u8; 2],
    pub top_status: SourceTopStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceDisplayState {
    pub minimap: bool,
    pub top_bar: bool,
    pub panels_opaque: bool,
    pub flat_shading: bool,
    pub player_names: bool,
    pub reflections: bool,
    pub sky: bool,
    pub shadows: bool,
    pub dynamic_lighting: bool,
    pub viewport_size: u8,
    pub resolution_mode: u8,
}

#[derive(Clone, Debug)]
pub struct WorldMapSnapshot {
    pub indices: Vec<u8>,
    pub palette_rgb8: Vec<u8>,
    pub entities: Vec<MinimapEntity>,
    pub marks: Vec<MinimapMark>,
}

#[derive(Clone, Debug)]
pub struct MinimapSnapshot {
    pub terrain: Vec<u8>,
    pub coverage: Vec<u8>,
    pub entities: Vec<MinimapEntity>,
    pub marks: Vec<MinimapMark>,
}

#[derive(Clone)]
pub struct GameplayAudioJournal {
    pub session_gen: u64,
    pub cursor: u64,
    waiting: BTreeSet<u64>,
    pub voices: HashMap<u16, u64>,
    authored_spell_samples: HashMap<u32, Result<Arc<PcmClip>, String>>,
}

impl GameplayAudioJournal {
    pub fn new() -> Self {
        Self {
            session_gen: 0,
            cursor: 0,
            waiting: BTreeSet::new(),
            voices: HashMap::new(),
            authored_spell_samples: HashMap::new(),
        }
    }

    pub fn reset(&mut self) {
        self.session_gen = 0;
        self.cursor = 0;
        self.waiting.clear();
        self.voices.clear();
        self.authored_spell_samples.clear();
    }

    pub fn sample<'a>(
        &'a self,
        command: &AudioCommand,
        source_bank: &'a HashMap<u16, Arc<PcmClip>>,
    ) -> Option<&'a Arc<PcmClip>> {
        if command.asset_ref_index >= MC_CAMPAIGN_FIREBALL_LAUNCH_ASSET_REF {
            self.authored_spell_samples.get(&command.asset_ref_index)?.as_ref().ok()
        } else {
            source_bank.get(&command.sound_id)
        }
    }
}

struct BinReader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> BinReader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, at: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.at + n > self.buf.len() {
            return None;
        }
        let s = &self.buf[self.at..self.at + n];
        self.at += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    fn i8(&mut self) -> Option<i8> { Some(self.take(1)?[0] as i8) }
    fn bool(&mut self) -> Option<bool> { Some(self.u8()? != 0) }
    fn u16(&mut self) -> Option<u16> { Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?)) }
    fn i16(&mut self) -> Option<i16> { Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?)) }
    fn u32(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
    fn i32(&mut self) -> Option<i32> { Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?)) }
    fn u64(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?)) }
    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
    fn skip_string(&mut self) -> Option<()> {
        let len = self.u32()? as usize;
        self.take(len).map(|_| ())
    }
}

fn decode_mcpo_v5(pkt: &[u8]) -> Option<RenderObservation> {
    let mut r = BinReader::new(pkt);
    if r.take(4)? != b"MCPO" { return None; }
    if r.u32()? != 5 { return None; }
    if r.u32()? as usize != pkt.len() { return None; }
    let _runtime_id = r.u64()?;
    let _runtime_gen = r.u64()?;
    let _runtime_mode = r.u8()?;
    r.skip_string()?; // engine_contract
    r.skip_string()?; // package_graph_hash
    r.skip_string()?; // definition_hash
    let _def_rev = r.u64()?;
    let _session_id = r.u64()?;
    let session_generation = r.u64()?;
    let id_tick = r.u64()?;
    let _terrain_mut_seq = r.u64()?;
    let tick = r.u64()?;
    let effect_head = r.u64()?;
    if tick != id_tick { return None; }
    // player_pose: x(u16), y(u16), z(i16), yaw(i16), display_pitch(i16), eff_pitch(i16), roll(i16)
    let player_x = i32::from(r.u16()?);
    let player_y = i32::from(r.u16()?);
    r.take(10)?;
    // player_motion: 3x i16 = 6 bytes
    r.take(6)?;
    // player_vitals: life, max_life, mana, max_mana
    let player_life = r.i32()?;
    let _max_life = r.i32()?;
    let player_mana = r.i32()?;
    let _max_mana = r.i32()?;
    // source_menu_admission
    let mut map_open = false;
    let mut spells_open = false;
    let mut player_information_open = false;
    if r.bool()? {
        let _action = r.u8()?;
        let _admitted = r.bool()?;
        map_open = r.bool()?;
        spells_open = r.bool()?;
        player_information_open = r.bool()?;
        let _mtick = r.u64()?;
    }
    let return_to_title_requested = r.bool()?;
    // source_scoreboard
    let player_count = r.u32()? as usize;
    let mut scoreboard = Vec::with_capacity(player_count);
    for _ in 0..player_count {
        let source_slot = r.u8()?;
        let display_name = r.string()?;
        let outline_palette_index = r.u8()?;
        let text_palette_index = r.u8()?;
        let max_mana = r.i32()?;
        let mut kills8 = [0i16; 8];
        for k in &mut kills8 {
            *k = r.i16()?;
        }
        scoreboard.push(ScoreboardPlayer {
            source_slot,
            display_name,
            outline_palette_index,
            text_palette_index,
            max_mana,
            kills8,
        });
    }
    if r.bool()? { r.skip_string()?; }
    // participant_notifications
    let notif_count = r.u32()? as usize;
    let mut participant_notifications = Vec::with_capacity(notif_count);
    for _ in 0..notif_count {
        let _p = r.u64()?;
        let is_local = r.bool()?;
        let display_name = r.string()?;
        let kind = r.string()?;
        let remaining_frames = r.i16()?;
        participant_notifications.push(ParticipantNotification {
            is_local,
            display_name,
            kind,
            remaining_frames,
        });
    }
    // wall_contact(i8) + immobilized(u16) + camera_pose(12) + camera_fov(i16) = 17 bytes
    r.take(17)?;
    let _spell_menu_has_any = r.bool()?;
    let wizard_colors = [r.u8()?, r.u8()?];
    let panels_opaque = r.bool()?;
    let spell_count = r.u32()? as usize;
    let mut player_spells = Vec::with_capacity(spell_count);
    for _ in 0..spell_count {
        let id = r.string()?;
        let display_name = r.string()?;
        let acquired = r.bool()?;
        let holder_actor = if r.bool()? { Some(r.u64()?) } else { None };
        let selected = r.bool()?;
        let tier = r.i8()?;
        let unlocked_tier = r.u8()?;
        let menu_slot = r.u8()?;
        let menu_artwork = if r.bool()? {
            Some(SpellMenuArtwork {
                grid_icon: r.u16()?,
                tier_icons: [r.u16()?, r.u16()?, r.u16()?],
            })
        } else {
            None
        };
        let menu_help = if r.bool()? {
            let is_standard = r.bool()?;
            let selected_tier = r.i8()?;
            let _title_records = [r.u16()?, r.u16()?, r.u16()?];
            let castle_blocked = [r.bool()?, r.bool()?, r.bool()?];
            let _mana_unavailable = r.bool()?;
            let definition_enabled = r.bool()?;
            let blink_hidden = r.bool()?;
            let discovered = r.bool()?;
            let tier_mana_costs = [r.i32()?, r.i32()?, r.i32()?];
            let experience = r.i32()?;
            let experience_thresholds = [r.i32()?, r.i32()?, r.i32()?];
            Some(SpellMenuHelp {
                is_standard,
                selected_tier,
                castle_blocked,
                definition_enabled,
                blink_hidden,
                discovered,
                tier_mana_costs,
                experience,
                experience_thresholds,
            })
        } else {
            None
        };
        let _mana_cost = r.i32()?;
        let _hand = r.u8()?;
        let marked_hand = r.u8()?;
        let _avail = r.u8()?;
        player_spells.push(PlayerSpellRow {
            id,
            display_name,
            acquired,
            holder_actor,
            selected,
            tier,
            unlocked_tier,
            menu_slot,
            menu_artwork,
            menu_help,
            marked_hand,
        });
    }
    // objective_progress
    if r.bool()? { r.skip_string()?; }
    let _completed_cnt = r.u32()?;
    let objective_total_count = r.u32()?;
    let _all_sat = r.bool()?;
    let objective_textbox_ticks = r.u8()?;
    let announcement = r.u16()?;
    let objective_secret_announcement_record = if announcement == 0 { None } else { Some(announcement) };
    let exit_sequence_active = r.bool()?;
    // presentation_entities
    let ent_count = r.u32()? as usize;
    let mut entity_positions = Vec::with_capacity(ent_count);
    for _ in 0..ent_count {
        let actor = r.u64()?;
        r.skip_string()?; // kind
        let ex = i32::from(r.u16()?);
        let ey = i32::from(r.u16()?);
        r.take(6 + 2)?; // z, yaw, pitch, logical_height
        r.skip_string()?; // asset.id
        r.skip_string()?; // asset.content_address
        entity_positions.push((actor as u16, ex, ey));
    }
    let hand_flash_ticks = [r.u8()?, r.u8()?];
    let castle = if r.bool()? {
        Some(SourceCastleStatus {
            stage: r.u8()?,
            panel_selector: r.u16()?,
            icon_selector: r.u16()?,
            life: r.i32()?,
            max_life: r.i32()?,
            mana: r.i32()?,
            max_mana: r.i32()?,
            owner_mana_aggregate: r.i32()?,
        })
    } else {
        None
    };
    let balloon_panel_selector = r.u16()?;
    let balloon_icon_selector = r.u16()?;
    let mut balloons = [
        SourceBalloonStatus::default(),
        SourceBalloonStatus::default(),
        SourceBalloonStatus::default(),
    ];
    for b in &mut balloons {
        b.present = r.bool()?;
        b.life = r.i32()?;
        b.max_life = r.i32()?;
        b.mana = r.i32()?;
        b.max_mana = r.i32()?;
    }
    let mana_goal_percent = r.i16()?;
    let goal_palette_index = r.u8()?;

    Some(RenderObservation {
        session_generation,
        tick,
        effect_head,
        player_x,
        player_y,
        player_life,
        player_mana,
        map_open,
        spells_open,
        player_information_open,
        return_to_title_requested,
        panels_opaque,
        wizard_colors,
        scoreboard,
        participant_notifications,
        player_spells,
        objective_total_count,
        objective_textbox_ticks,
        objective_secret_announcement_record,
        exit_sequence_active,
        entity_positions,
        hand_flash_ticks,
        top_status: SourceTopStatus {
            castle,
            balloon_panel_selector,
            balloon_icon_selector,
            balloons,
            mana_goal_percent,
            goal_palette_index,
        },
    })
}

#[derive(Debug)]
pub struct Runtime {
    report: Option<PlayReport>,
    report_unavailable: bool,
    pending_finish: bool,
    last_failure_report: Option<PathBuf>,
    pub(crate) play_notice: Option<String>,
    pub handle: u64,
    hd_art: Option<sim_capi::HdArtPresentation>,
    native_1080: bool,
    pub(crate) hud_cache_dir: PathBuf,
    pub packages: Vec<PackageInput>,
    pub identity: Value,
    game_id: String,
    cached_prefs: PlayerPreferences,
    audio_available: bool,
    profile_dir: PathBuf,
    pub(crate) menu_cache_dir: PathBuf,
    media_cache_dir: PathBuf,
    // A fresh process must use the save’s globals; a previously active
    // process supplies its retained source globals on a warm menu load.
    warm_restore_context: bool,
    obs_buf: Vec<u8>,
    scratch_64k: Vec<u8>,
    effect_rows: Vec<CampaignEffect>,
    events_json_buf: Vec<u8>,
    pending_audio_seqs: Vec<u64>,
}

const _: () = {
    assert!(size_of::<FrameInfo>() == 152);
    assert!(size_of::<PresentationFrameQuery>() == 64);
    assert!(size_of::<PresentationFrameInfo>() == 128);
    assert!(size_of::<EventQuery>() == 40);
    assert!(size_of::<EventBatch>() == 56);
    assert!(size_of::<CampaignEffect>() == 72);
    assert!(size_of::<ObjectiveStageState>() == 48);
    assert!(size_of::<AudioCommand>() == 88);
    assert!(size_of::<HudSnapshot>() == 272);
    assert!(size_of::<MusicSnapshot>() == 80);
};

fn read_sized_bytes(ctx: &str, mut call: impl FnMut(*mut u8, u32, &mut u32) -> i32) -> Result<Vec<u8>, String> {
    let mut len = 0u32;
    let rc = call(std::ptr::null_mut(), 0, &mut len);
    if rc != 10 || len == 0 {
        check(rc, ctx)?;
        return Err(format!("{ctx}: empty buffer"));
    }
    let mut buf = vec![0u8; len as usize];
    check(call(buf.as_mut_ptr(), len, &mut len), ctx)?;
    buf.truncate(len as usize);
    Ok(buf)
}

impl Runtime {
    #[cfg(test)]
    pub(crate) fn bootstrap_with_profile(repo_root: &Path, audio_available: bool, profile_dir: PathBuf) -> Result<Self, String> {
        let manifest = crate::manifest::default_mc2(repo_root)?;
        Self::bootstrap_manifest(audio_available, profile_dir, &manifest)
    }

    pub(crate) fn bootstrap_manifest(audio_available: bool, profile_dir: PathBuf, manifest: &crate::manifest::ResolvedManifest) -> Result<Self, String> {
        Self::bootstrap_with_host(profile_dir, manifest, || Ok(((), audio_available))).map(|(rt, ())| rt)
    }

    /// Load and verify the installed package set before creating a display.
    /// The host supplies audio availability when we bind the frontend resources.
    pub(crate) fn bootstrap_with_host<H>(
        profile_dir: PathBuf,
        manifest: &crate::manifest::ResolvedManifest,
        open_host: impl FnOnce() -> Result<(H, bool), String>,
    ) -> Result<(Self, H), String> {
        let hud_cache_dir = manifest.frontend.hud_cache_dir.clone().ok_or("MC2 manifest requires frontend.hud_cache_dir")?;
        let packages = manifest.packages.iter().map(|p| Ok(PackageInput {
            package_dir: p.package_dir.clone(),
            owner_cache_path: p.owner_cache_path.clone().ok_or("MC2 package requires owner_cache_path")?,
            presentation_cache_path: p.presentation_cache_path.clone().ok_or("MC2 package requires presentation_cache_path")?,
            gameplay_cache_path: p.gameplay_cache_path.clone(),
            authored_workspace_path: p.authored_workspace_path.clone(),
        })).collect::<Result<Vec<_>, String>>()?;
        let menu_cache_dir = manifest.frontend.menu_cache_dir.clone().ok_or("MC2 manifest requires frontend.menu_cache_dir")?;
        let media_cache_dir = manifest.frontend.media_cache_dir.clone().ok_or("MC2 manifest requires frontend.media_cache_dir")?;
        let native_1080 = crate::cli::native_1080();
        let hd_art = match crate::cli::hd_art_root() {
            Some(root) => Some(sim_capi::HdArtPresentation::open(&root)?),
            None if native_1080 || crate::cli::classic_640() => Some(sim_capi::HdArtPresentation::original()),
            None => None,
        };
        let _ = sim_capi::mc_sim_abi_version();

        let mut handle = 0u64;
        check(unsafe { mc_game_runtime_create_v1(&mut handle) }, "create")?;

        let mut rt = Self {
            report: None, report_unavailable: false, pending_finish: false, last_failure_report: None, play_notice: None,
            handle,
            hd_art,
            native_1080,
            hud_cache_dir,
            packages: packages.clone(),
            identity: Value::Null,
            game_id: manifest.game_id.clone(),
            cached_prefs: PlayerPreferences::default(),
            audio_available: false,
            profile_dir: profile_dir.clone(),
            menu_cache_dir,
            media_cache_dir,
            warm_restore_context: false,
            obs_buf: vec![0u8; 2 * 1024 * 1024],
            scratch_64k: vec![0u8; 64_000],
            effect_rows: vec![CampaignEffect::default(); 256],
            events_json_buf: Vec::new(),
            pending_audio_seqs: Vec::new(),
        };

        let req = serde_json::to_vec(&json!({
            "request_contract": "carpet-flight-installed-package-set-bootstrap/v1",
            "defer_environment": std::env::var_os("MC2_STANDALONE").is_some()
                && packages.iter().all(|p| p.owner_cache_path == p.presentation_cache_path
                    && p.authored_workspace_path.is_none()),
            "packages": packages,
        }))
        .map_err(|e| e.to_string())?;
        check(
            unsafe { mc_game_runtime_bootstrap_package_set_json_v1(handle, 1, req.as_ptr(), req.len() as u32) },
            "bootstrap packages",
        )?;

        rt.refresh_identity()?;
        crate::manifest::check_game_identity(&rt.game_id, &rt.identity)?;
        let outer_gen = rt.outer_generation();
        check(unsafe { mc_game_runtime_cancel_loading_v1(handle, outer_gen) }, "enter title")?;
        rt.refresh_identity()?;

        let (host, audio_available) = open_host()?;
        rt.audio_available = audio_available;
        rt.install_host_resources(true)?;
        Ok((rt, host))
    }

    /// Bind the same host resources for startup and a replacement owner.
    fn install_host_resources(&mut self, startup: bool) -> Result<(), String> {
        let _ = std::fs::create_dir_all(&self.profile_dir);
        let profile_dir = self.profile_dir.to_string_lossy().into_owned();
        self.preferences_cmd(&json!({
            "operation": "install",
            "profile_dir": profile_dir,
        }))?;
        let lang_dir = self.menu_cache_dir.join("language");
        if lang_dir.is_dir() {
            self.preferences_cmd(&json!({
                "operation": "install_languages",
                "cache_dir": lang_dir.to_string_lossy(),
            }))?;
        }
        let media_path = self.media_cache_dir.join("media.json");
        let install = std::fs::read(&media_path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()))
            .and_then(|catalog| self.media_cmd(&json!({
                "operation": "install",
                "catalog": catalog,
                "startup": startup,
                "audio_available": self.audio_available,
            })));
        match install {
            Ok(()) => Ok(()),
            Err(error) => self.report_media_failure(&format!("{}: {error}", media_path.display())),
        }
    }

    pub fn report_media_failure(&mut self, message: &str) -> Result<(), String> {
        self.report_failure("media", message);
        eprintln!("Frontend media: {message}");
        self.media_cmd(&json!({"operation": "failed", "message": message}))
    }

    pub fn refresh_identity(&mut self) -> Result<(), String> {
        let handle = self.handle;
        let buf = read_sized_bytes("identity", |ptr, cap, len| unsafe {
            mc_game_runtime_identity_json_v1(handle, ptr, cap, len)
        })?;
        self.identity = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
        if self.identity.get("session").is_some_and(Value::is_object) {
            self.warm_restore_context = true;
        }
        if let Some(val) = self
            .identity
            .get("player_preferences")
            .and_then(|p| p.get("preferences"))
        {
            match serde_json::from_value::<PlayerPreferences>(val.clone()) {
                Ok(prefs) => self.cached_prefs = prefs,
                Err(err) => {
                    eprintln!("WARNING: failed to parse PlayerPreferences from identity: {err}");
                }
            }
        }
        Ok(())
    }

    pub fn outer_generation(&self) -> u64 {
        self.identity["generation"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1)
    }

    pub fn mode(&self) -> &str {
        self.identity["mode"].as_str().unwrap_or("title")
    }

    #[cfg(test)]
    pub(crate) fn session_snapshot_for_test(&self) -> Result<Value, String> {
        let bytes = read_sized_bytes("session snapshot", |ptr, cap, len| unsafe {
            mc_game_session_snapshot_json_v1(self.handle, ptr, cap, len)
        })?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())
    }

    pub fn session_counters(&self) -> Option<(u64, u64)> {
        let s = self.identity.get("session")?.as_object()?;
        let sess_gen = s.get("generation")?.as_str()?.parse().ok()?;
        let tick = s.get("tick")?.as_str()?.parse().ok()?;
        Some((sess_gen, tick))
    }

    pub fn display_settings(&self) -> (bool, bool, bool, bool) {
        let ds = &self.identity["display_settings"];
        (
            ds["reflections"].as_bool().unwrap_or(true),
            ds["sky"].as_bool().unwrap_or(true),
            ds["shadows"].as_bool().unwrap_or(true),
            ds["dynamic_lighting"].as_bool().unwrap_or(true),
        )
    }

    pub fn source_display_state(&self) -> SourceDisplayState {
        let ds = &self.identity["display_settings"];
        let bool_at = |name: &str, fallback| ds[name].as_bool().unwrap_or(fallback);
        SourceDisplayState {
            minimap: bool_at("minimap", true), top_bar: bool_at("top_bar", true),
            panels_opaque: bool_at("panels_opaque", false), flat_shading: bool_at("flat_shading", false),
            player_names: self.identity["source_player_names_visible"].as_bool().unwrap_or(true),
            reflections: bool_at("reflections", true), sky: bool_at("sky", true),
            shadows: bool_at("shadows", true), dynamic_lighting: bool_at("dynamic_lighting", true),
            viewport_size: ds["viewport_size"].as_u64().unwrap_or(40) as u8,
            resolution_mode: ds["resolution_mode"].as_u64().unwrap_or(0) as u8,
        }
    }

    pub fn source_speed_index(&self) -> u8 { self.identity["source_speed_index"].as_u64().unwrap_or(0) as u8 }

    pub fn frontend_media(&self) -> Option<MediaSnapshot> {
        serde_json::from_value(self.identity.get("frontend_media")?.clone()).ok()
    }

    pub fn campaign_menu(&self) -> Option<CampaignMenuSnapshot> {
        serde_json::from_value(self.identity.get("campaign_menu")?.clone()).ok()
    }

    pub fn secret_campaign(&self) -> Option<SecretCampaignSnapshot> {
        serde_json::from_value(self.identity.get("secret_campaign")?.clone()).ok()
    }

    /// Statistics come from the ordinary campaign or the separately retained
    /// secret return, depending on which mission produced them.
    pub fn statistics_for_level(&self, level: &str) -> Option<Value> {
        let menu = self.campaign_menu()?;
        campaign_statistics_for_level(&menu, self.secret_campaign().as_ref(), level)
    }

    /// Returns the cached `sim_core::game_runtime::preferences::PlayerPreferences`
    /// refreshed on every `refresh_identity()` (zero per-frame JSON deserialization).
    pub fn preferences(&self) -> PlayerPreferences {
        self.cached_prefs.clone()
    }

    pub fn preferences_ref(&self) -> &PlayerPreferences {
        &self.cached_prefs
    }

    pub fn flight_assistance_sequence(&self) -> u64 {
        self.identity["player_preferences"]["assistance_sequence"]
            .as_u64()
            .unwrap_or(0)
    }

    pub fn apply_preferences(&mut self, prefs: &PlayerPreferences) -> Result<(), String> {
        self.preferences_cmd(&json!({
            "operation": "apply",
            "preferences": prefs,
        }))
    }

    pub fn selected_level_id(&self) -> Option<String> {
        self.campaign_menu()
            .and_then(|m| m.selected_level_id)
            .or_else(|| self.identity["active_runtime_flow"]["bound_level_id"].as_str().map(str::to_string))
    }

    pub fn active_level_id(&self) -> Option<String> {
        self.identity["active_runtime_flow"]["bound_level_id"]
            .as_str()
            .map(str::to_string)
            .or_else(|| self.selected_level_id())
    }

    fn runtime_json_cmd(
        &mut self,
        ctx: &str,
        cmd: &Value,
        ffi: unsafe extern "C" fn(u64, u64, *const u8, u32) -> i32,
    ) -> Result<(), String> {
        let outer_gen = self.outer_generation();
        let bytes = serde_json::to_vec(cmd).map_err(|e| e.to_string())?;
        check(unsafe { ffi(self.handle, outer_gen, bytes.as_ptr(), bytes.len() as u32) }, ctx)?;
        self.refresh_identity()
    }

    pub fn media_cmd(&mut self, cmd: &Value) -> Result<(), String> {
        self.runtime_json_cmd("media_cmd", cmd, mc_game_runtime_media_command_json_v1)
    }

    pub fn preferences_cmd(&mut self, cmd: &Value) -> Result<(), String> {
        let live = self.session_counters().is_some();
        let graphics = live && cmd["operation"] == "source_graphics";
        let index = if graphics {
            self.report_attempt(json!({"action":"source_graphics","setting":cmd["action"]}))
        } else { None };
        let result = self.runtime_json_cmd("preferences_cmd", cmd, mc_game_runtime_preferences_command_json_v1);
        if graphics {
            self.report_outcome(index, result.as_ref().err());
        } else if live && result.is_ok() && self.report.is_some() {
            // The personal CONFIG file belongs to the desktop. Checkpoint the
            // resulting world so replay never writes the player's settings.
            self.checkpoint_preferences();
        }
        result
    }

    pub fn campaign_menu_cmd(&mut self, cmd: &Value) -> Result<(), String> {
        self.runtime_json_cmd("campaign_menu_cmd", cmd, mc_game_runtime_campaign_menu_command_json_v1)
    }

    /// Direct menu entry still runs each title movie's skip, fade and input release.
    pub fn skip_to_title_menu(&mut self) -> Result<(), String> {
        for _ in 0..32 {
            let Some(media) = self.frontend_media() else { return Ok(()) };
            if media.campaign_return.as_ref().is_some_and(|r| r.blocking) {
                return Err("campaign return is still playing".into());
            }
            if !media.active && !media.clear_input { return Ok(()); }
            let skip = media.active && !media.clear_input;
            self.media_cmd(&json!({
                "operation": "frame", "elapsed_us": 200_000, "input": skip, "escape": skip,
            }))?;
        }
        Err("startup media did not release title input".into())
    }

    pub fn enter_campaign_map(&mut self, unlock_all: bool) -> Result<(), String> {
        if self.mode() == "playing" || self.mode() == "paused" {
            let outer = self.outer_generation();
            if let Some((sg, tick)) = self.session_counters() {
                check(unsafe { mc_game_runtime_close_v1(self.handle, outer, sg, tick) }, "close session")?;
                self.refresh_identity()?;
            }
        }
        if self.mode() == "title" {
            self.skip_to_title_menu()?;
            let outer_gen = self.outer_generation();
            check(unsafe { mc_game_runtime_restart_new_game_v1(self.handle, outer_gen) }, "restart new game")?;
            self.refresh_identity()?;
            let outer_gen = self.outer_generation();
            check(unsafe { mc_game_runtime_show_new_game_map_v1(self.handle, outer_gen) }, "show new game map")?;
            self.refresh_identity()?;
            if !unlock_all
                && self
                    .campaign_menu()
                    .is_some_and(|m| m.completed_levels.is_empty() && m.available_levels.len() > 1)
            {
                let _ = self.campaign_menu_cmd(&json!({ "action": "reset_campaign" }));
            }
        }
        let is_results = self.mode() == "campaign"
            && self.campaign_menu().is_some_and(|m| m.phase == "results");
        if is_results {
            self.campaign_menu_cmd(&json!({ "action": "dismiss_results" }))?;
        }
        if unlock_all && self.mode() == "campaign" {
            let _ = self.campaign_menu_cmd(&json!({ "action": "unlock_all_missions" }));
        }
        Ok(())
    }

    pub fn start_mission(&mut self, level_id: Option<&str>, unlock_all: bool) -> Result<(), String> {
        self.enter_campaign_map(unlock_all)?;
        if let Some(id) = level_id {
            self.campaign_menu_cmd(&json!({ "action": "select_mission", "level_id": id }))?;
        }
        self.campaign_menu_cmd(&json!({ "action": "start_mission" }))?;
        if self.mode() == "loading" {
            let outer_gen = self.outer_generation();
            check(unsafe { mc_game_runtime_open_level_v1(self.handle, outer_gen) }, "open level")?;
            self.refresh_identity()?;
        }
        Ok(())
    }

    pub fn step_session(&mut self, cmd: &Value) -> Result<(), String> {
        let Some((sg, tick)) = self.session_counters() else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(cmd).map_err(|e| e.to_string())?;
        if self.pending_finish {
            return Err("Mission transition needs retry".to_owned());
        }
        let index = self.report_attempt(json!({"action":"step","input":cmd}));
        let status = unsafe {
            mc_game_session_step_json_v1(self.handle, sg, tick, bytes.as_ptr(), bytes.len() as u32)
        };
        self.record_frame_submission(index, status, "session step")?;
        self.finish_after_step()
    }

    fn record_frame_submission(&mut self, index: Option<u64>, status: i32, action: &str) -> Result<(), String> {
        let result = check(status, action);
        if status == sim_capi::MC_STATUS_COMMITTED_AUDIO_ERROR {
            let error = result.expect_err("committed audio error has a nonzero status");
            self.record_submission(index, Ok(()))?;
            self.report_failure("audio", &error);
            return Ok(());
        }
        self.record_submission(index, result)
    }

    fn record_submission(&mut self, index: Option<u64>, result: Result<(), String>) -> Result<(), String> {
        if let Err(error) = result {
            self.report_outcome(index, Some(&error));
            return Err(error);
        }
        let identity = self.refresh_identity();
        self.report_outcome(index, None);
        if let Err(error) = &identity { self.report_failure("identity", error); }
        identity
    }

    pub fn transition_needs_retry(&self) -> bool { self.pending_finish }

    pub fn retry_transition(&mut self) -> Result<(), String> {
        if !self.pending_finish { return Ok(()); }
        self.finish_after_step()?;
        self.enter_report_session();
        Ok(())
    }

    fn finish_after_step(&mut self) -> Result<(), String> {
        let Some((generation,tick)) = self.session_counters() else { return Ok(()); };
        let index = self.report_attempt(json!({"action":"finish_mission"}));
        let mut changed = 0;
        let result = check(unsafe {
            mc_game_runtime_finish_mission_if_ready_result_v1(
                self.handle, self.outer_generation(), generation, tick, &mut changed)
        }, "finish mission");
        self.pending_finish = result.is_err();
        if changed != 0 {
            let refreshed = self.refresh_identity();
            self.report_outcome(index, result.as_ref().err());
            if let Err(error) = refreshed {
                self.report_failure("identity", &error);
                return Err(error);
            }
        } else {
            self.report_outcome(index, result.as_ref().err());
        }
        if let Err(error) = &result { self.report_failure("transition", error); }
        result
    }

    pub fn toggle_pause(&mut self) -> Result<(), String> {
        let outer_gen = self.outer_generation();
        let pause = match self.mode() {
            "playing" => true, "paused" => false, _ => return Ok(()),
        };
        let action = if pause { "pause" } else { "resume" };
        let index = self.report_attempt(json!({"action":action}));
        let status = unsafe {
            if pause { mc_game_runtime_pause_v1(self.handle, outer_gen) }
            else { mc_game_runtime_resume_v1(self.handle, outer_gen) }
        };
        self.record_submission(index, check(status, action))
    }

    pub fn paused_frame(&mut self, elapsed_centiseconds: u32, show_objective: bool) -> Result<(), String> {
        let (sg, tick) = self.session_counters().ok_or("no active session")?;
        let index = self.report_attempt(json!({"action":"paused_frame","elapsed_centiseconds":elapsed_centiseconds,"show_objective":show_objective}));
        let status = unsafe { mc_game_runtime_paused_frame_timed_v1(self.handle, self.outer_generation(), sg, tick, elapsed_centiseconds, u8::from(show_objective)) };
        self.record_frame_submission(index, status, "paused frame")
    }

    fn session_toggle_cmd(
        &mut self,
        action: &str,
        ffi: unsafe extern "C" fn(u64, u64, u64, u64) -> i32,
    ) -> Result<(), String> {
        if let Some((sg, tick)) = self.session_counters() {
            let outer = self.outer_generation();
            let index = self.report_attempt(json!({"action":action}));
            let result = check(unsafe { ffi(self.handle, outer, sg, tick) }, action);
            self.record_submission(index, result)?;
        }
        Ok(())
    }

    pub fn toggle_icons_map(&mut self) -> Result<(), String> {
        self.session_toggle_cmd("toggle_icons_map", mc_game_runtime_toggle_icons_map_v1)
    }

    pub fn toggle_panel_transparency(&mut self) -> Result<(), String> {
        self.session_toggle_cmd("toggle_panel_transparency", mc_game_runtime_toggle_panel_transparency_v1)
    }

    pub fn toggle_flat_shading(&mut self) -> Result<(), String> {
        self.session_toggle_cmd("toggle_flat_shading", mc_game_runtime_toggle_flat_shading_v1)
    }

    pub fn toggle_player_names(&mut self) -> Result<(), String> {
        self.session_toggle_cmd("toggle_player_names", mc_game_runtime_toggle_player_names_v1)
    }

    pub fn source_speed(&mut self, secondary: bool) -> Result<(), String> {
        let (sg, tick) = self.session_counters().ok_or("no active session")?;
        let index = self.report_attempt(json!({"action":"source_speed","secondary":secondary}));
        let result = check(unsafe { mc_game_runtime_source_speed_v1(self.handle, self.outer_generation(), sg, tick, u8::from(secondary)) }, "source speed");
        self.record_submission(index, result)
    }

    pub fn source_resolution_toggle(&mut self) -> Result<(), String> {
        let (sg, tick) = self.session_counters().ok_or("no active session")?;
        let index = self.report_attempt(json!({"action":"source_resolution"}));
        let result = check(unsafe { mc_game_runtime_source_resolution_toggle_v1(self.handle, self.outer_generation(), sg, tick) }, "source resolution");
        self.record_submission(index, result)
    }

    pub fn debug_command(&mut self, line: &str) -> Result<String, String> {
        let reply = crate::console::runtime_command(self.handle, self.outer_generation(), line)?;
        self.refresh_identity()?;
        if matches!(line.trim().to_ascii_lowercase().as_str(), "win" | "complete") {
            if self.mode() == "paused" { self.toggle_pause()?; }
            self.finish_after_step()?;
        }
        Ok(reply)
    }

    pub fn set_visual(&mut self, preset: &str, pack: Option<&std::path::Path>) -> Result<String, String> {
        let want_low = preset == "vga";
        let was_low = self.source_display_state().resolution_mode == 1;
        let art = match preset {
            "classic" | "vga" => None,
            "hd2x" => {
                let default = crate::find_repo_root()?.join("private/experiments/hd-owner-pack");
                Some(sim_capi::HdArtPresentation::open(pack.unwrap_or(&default))?)
            }
            "1080p" => Some(sim_capi::HdArtPresentation::original()),
            _ => return Err(format!("{preset} is available in the Browser renderer")),
        };
        if want_low != was_low && matches!(self.mode(), "playing" | "paused") {
            self.source_resolution_toggle()?;
        } else if want_low && !was_low {
            return Err("Enter a mission to select VGA".into());
        }
        self.hd_art = art;
        self.native_1080 = preset == "1080p";
        Ok(format!("Visual {preset}"))
    }

    pub fn hd_art_enabled(&self) -> bool {
        self.hd_art.is_some()
    }

    pub(crate) fn native_1080(&self) -> bool {
        self.native_1080
    }

    /// Match the native view's independent presentation history at 640×480.
    pub(crate) fn enable_high_scene(&mut self) {
        self.hd_art.get_or_insert_with(sim_capi::HdArtPresentation::original);
    }

    pub fn render_high_scene(&mut self, indices: &mut [u8], palette: &mut [u8], map_viewport: bool) -> Result<(), String> {
        let (sg, tick) = self.session_counters().ok_or("no active session")?;
        // Preserve the selected stock projection's visibility feedback. The art
        // renderer has a separate history and only writes display pixels.
        if self.hd_art.is_none() || self.source_display_state().resolution_mode == 2 {
            let stock = indices.get_mut(..640 * 480).ok_or("high frame buffer too small")?;
            self.copy_source_high(sg, tick, stock, palette, map_viewport)?;
        }
        if let Some(art) = &mut self.hd_art {
            art.render(self.handle, sg, tick, map_viewport, indices, palette)?;
        }
        Ok(())
    }

    fn copy_source_high(&self, sg: u64, tick: u64, indices: &mut [u8], palette: &mut [u8], map_viewport: bool) -> Result<(), String> {
        let mut pixels_written = 0;
        let mut palette_written = 0;
        check(unsafe { mc_native_campaign_high_frame_copy_v1(self.handle, sg, tick, u8::from(map_viewport),
            indices.as_mut_ptr(), indices.len() as u32, palette.as_mut_ptr(), palette.len() as u32,
            &mut pixels_written, &mut palette_written) }, "high campaign frame")?;
        if pixels_written != 640 * 480 || palette_written != 768 { return Err("invalid high campaign frame extent".into()); }
        Ok(())
    }

    pub fn source_viewport(&mut self, increase: bool) -> Result<(), String> {
        let (sg, tick) = self.session_counters().ok_or("no active session")?;
        let index = self.report_attempt(json!({"action":"source_viewport","increase":increase}));
        let result = check(unsafe { mc_game_runtime_source_viewport_v1(self.handle, self.outer_generation(), sg, tick, u8::from(increase)) }, "source viewport");
        self.record_submission(index, result)
    }

    fn session_pref_cmd(&mut self, mut payload: Value) -> Result<(), String> {
        if let Some((sg, tick)) = self.session_counters() {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert(
                    "session_guard".into(),
                    json!({ "session_id": self.handle.to_string(), "generation": sg.to_string(), "expected_tick": tick.to_string() }),
                );
            }
            self.preferences_cmd(&payload)?;
        }
        Ok(())
    }

    pub fn source_graphics_toggle(&mut self, action: &str) -> Result<(), String> {
        self.session_pref_cmd(json!({ "operation": "source_graphics", "action": action }))
    }

    pub fn source_audio_toggle(&mut self, action: &str, speech_available: bool) -> Result<(), String> {
        let mut command = json!({ "operation": "source_audio", "action": action });
        if action == "speech" { command["speech_available"] = json!(speech_available); }
        self.session_pref_cmd(command)
    }

    pub fn source_help_mode_toggle(&mut self) -> Result<(), String> {
        self.session_pref_cmd(json!({ "operation": "source_help_mode" }))
    }

    pub fn source_flight_assistance_toggle(&mut self) -> Result<(), String> {
        self.session_pref_cmd(json!({ "operation": "source_flight_assistance" }))
    }

    pub fn cycle_brightness(&mut self) -> Result<(), String> {
        self.session_pref_cmd(json!({ "operation": "source_brightness", "action": "cycle" }))
    }

    pub fn source_brightness_adjust(&mut self, decrease: bool) -> Result<(), String> {
        self.session_pref_cmd(json!({ "operation": "source_brightness", "action": if decrease { "decrement" } else { "increment" } }))
    }

    pub fn read_objective_stage_at(&self, stage_slot: u8) -> Option<ObjectiveStageState> {
        let (sg, _) = self.session_counters()?;
        let mut row = ObjectiveStageState::default();
        let rc = unsafe {
            mc_native_campaign_objective_stage_state(
                self.handle,
                sg,
                0,
                stage_slot,
                &mut row,
                size_of::<ObjectiveStageState>() as u32,
            )
        };
        if rc == 0 { Some(row) } else { None }
    }

    pub fn read_objective_stages(&self, total: u32) -> Vec<ObjectiveStageState> {
        let count = total.clamp(1, 8);
        let mut stages: Vec<_> = (0..count)
            .filter_map(|slot| self.read_objective_stage_at(slot as u8))
            .collect();
        // Automatic source help indexes the first stage's flags, even beyond the
        // authored count. Keep the slot identity if any preceding read failed.
        if let Some(slot) = stages.iter().find(|stage| stage.stage_slot == 0)
            .and_then(|stage| u8::try_from(stage.stage_flags).ok())
            .filter(|&slot| slot < 8 && u32::from(slot) >= count)
            && let Some(stage) = self.read_objective_stage_at(slot)
        {
            stages.push(stage);
        }
        stages
    }

    pub fn read_world_map_into(&self, dst: &mut Option<WorldMapSnapshot>) {
        let Some((sg, tick)) = self.session_counters() else {
            *dst = None;
            return;
        };
        let snap = dst.get_or_insert_with(|| WorldMapSnapshot {
            indices: vec![0u8; 64_000],
            palette_rgb8: vec![0u8; 768],
            entities: Vec::with_capacity(1000),
            marks: Vec::with_capacity(64),
        });
        snap.indices.resize(64_000, 0);
        snap.palette_rgb8.resize(768, 0);
        snap.entities.resize(1000, MinimapEntity::default());
        snap.marks.resize(64, MinimapMark::default());
        let mut state = MinimapState::default();
        let rc = unsafe {
            mc_native_campaign_world_map_copy(
                self.handle,
                sg,
                tick,
                snap.indices.as_mut_ptr(),
                snap.indices.len() as u32,
                snap.palette_rgb8.as_mut_ptr(),
                snap.palette_rgb8.len() as u32,
                snap.entities.as_mut_ptr(),
                snap.entities.len() as u32,
                snap.marks.as_mut_ptr(),
                snap.marks.len() as u32,
                &mut state,
                size_of::<MinimapState>() as u32,
            )
        };
        if rc != 0 {
            *dst = None;
            return;
        }
        snap.entities.truncate((state.entity_count as usize).min(snap.entities.len()));
        snap.marks.truncate((state.mark_count as usize).min(snap.marks.len()));
    }

    /// Reads canonical campaign effects (`0x104` objective speech/flash, `0x101` ability notifications)
    /// from the canonical presentation event pages starting at cursor 0 on a new session.
    pub fn poll_campaign_effects(
        &mut self,
        effect_cursor: &mut u64,
        obs: &RenderObservation,
    ) -> Vec<CampaignEffect> {
        let Some((sg, _)) = self.session_counters() else {
            return Vec::new();
        };
        let head = obs.effect_head;
        let mut out = Vec::new();
        let mut guard = 0usize;
        while *effect_cursor < head && guard < 32 {
            guard += 1;
            let query = EventQuery {
                abi_version: 2,
                struct_size: size_of::<EventQuery>() as u32,
                generation: sg,
                cursor: *effect_cursor,
                reserved: [0; 4],
            };
            let mut batch = EventBatch::default();
            let rc = unsafe {
                mc_native_campaign_presentation_events_copy_since_v1(
                    self.handle,
                    &query,
                    self.effect_rows.as_mut_ptr(),
                    self.effect_rows.len() as u32,
                    size_of::<CampaignEffect>() as u32,
                    &mut batch,
                    size_of::<EventBatch>() as u32,
                )
            };
            if let Err(error) = check(rc, "drain campaign effects") {
                self.report_failure("event_drain", &error);
                break;
            }
            if batch.next_cursor <= *effect_cursor || batch.next_cursor > head {
                self.report_failure("event_drain", &format!("Invalid campaign effect cursor {} (expected {}..={head})", batch.next_cursor, *effect_cursor+1));
                break;
            }
            let n = (batch.written as usize).min(self.effect_rows.len());
            for row in &self.effect_rows[..n] {
                if row.kind == 0x104 || (row.kind == 0x101 && row.code == 5)
                    || (row.kind == 0x102 && row.code == 5 && row.value_1 == 8) {
                    out.push(*row);
                }
            }
            *effect_cursor = batch.next_cursor;
        }
        out
    }

    pub fn save_game_state(&self) -> Result<Vec<u8>, String> {
        let (generation, tick) = self.save_guard()?;
        // Most compressed worlds fit in the first buffer. The ABI reports the
        // exact size if a heavily populated mission needs a second call.
        let mut bytes = vec![0; 4 * 1024 * 1024];
        let mut len = 0;
        let write = |bytes: &mut [u8], len: &mut u32| unsafe {
            mc_game_runtime_save_world_json_v1(
                self.handle, self.outer_generation(), generation, tick,
                bytes.as_mut_ptr(), bytes.len() as u32, len,
            )
        };
        let mut status = write(&mut bytes, &mut len);
        if status == 10 && len as usize > bytes.len()
            && len as usize <= sim_core::campaign::backend::MAX_MC2_WORLD_SAVE_BYTES
        {
            bytes.resize(len as usize, 0);
            status = write(&mut bytes, &mut len);
        }
        check(status, "save game")?;
        bytes.truncate(len as usize);
        Ok(bytes)
    }

    fn save_guard(&self) -> Result<(u64, u64), String> {
        match self.mode() {
            "campaign" | "title" => Ok((0, 0)),
            _ => self.session_counters().ok_or_else(|| "no active session".into()),
        }
    }

    #[cfg(test)]
    pub fn save_replay_json(&self) -> Result<Vec<u8>, String> {
        let (generation, tick) = self.save_guard()?;
        read_sized_bytes("save replay", |ptr, cap, len| unsafe {
            mc_game_runtime_save_replay_json_v1(self.handle, self.outer_generation(), generation, tick, ptr, cap, len)
        })
    }

    #[cfg(test)]
    pub fn load_replay_json(&mut self, replay: &[u8]) -> Result<(), String> {
        self.load_game_state_with_preferences(replay, None)
    }

    /// Restore into a new owner first. A rejected save leaves the running
    /// owner intact; the warm source supplies remc2's process-global context.
    #[cfg(test)]
    pub fn load_game_state_with_preferences(&mut self, payload: &[u8], preferences: Option<&PlayerPreferences>) -> Result<(), String> {
        let mut candidate = self.prepare_saved_session(payload, preferences)?;
        if let Some(prefs) = preferences {
            candidate.apply_preferences(prefs)?;
        }
        *self = candidate;
        Ok(())
    }

    pub(crate) fn prepare_saved_session(&self, payload: &[u8], preferences: Option<&PlayerPreferences>) -> Result<Self, String> {
        if let Some(prefs) = preferences {
            crate::save_slots::validate_named_load(payload)?;
            prefs.validate()?;
        }
        let mut candidate = self.restore_candidate()?;
        self.restore_into(&mut candidate, payload)?;
        crate::manifest::check_game_identity(&self.game_id, &candidate.identity)?;
        if preferences.is_some() && !matches!(candidate.mode(), "campaign" | "paused") {
            return Err("named saves require a campaign map or paused flight".into());
        }
        // A restored campaign map also owns retained process context even
        // though it has no active gameplay session in its identity.
        candidate.warm_restore_context = true;
        Ok(candidate)
    }

    fn restore_candidate(&self) -> Result<Self, String> {
        let mut handle = 0u64;
        check(unsafe { mc_game_runtime_create_v1(&mut handle) }, "create restore runtime")?;
        let mut rt = Self {
            report: None, report_unavailable: false, pending_finish: false, last_failure_report: None, play_notice: None,
            handle,
            hd_art: self.hd_art.as_ref().map(sim_capi::HdArtPresentation::fresh_history),
            native_1080: self.native_1080,
            hud_cache_dir: self.hud_cache_dir.clone(),
            packages: self.packages.clone(),
            game_id: self.game_id.clone(),
            identity: Value::Null,
            cached_prefs: PlayerPreferences::default(),
            audio_available: self.audio_available,
            profile_dir: self.profile_dir.clone(),
            menu_cache_dir: self.menu_cache_dir.clone(),
            media_cache_dir: self.media_cache_dir.clone(),
            warm_restore_context: false,
            obs_buf: vec![0u8; 2 * 1024 * 1024],
            scratch_64k: vec![0u8; 64_000],
            effect_rows: vec![CampaignEffect::default(); 256],
            events_json_buf: Vec::new(),
            pending_audio_seqs: Vec::new(),
        };
        rt.refresh_identity()?;
        rt.install_host_resources(false)?;
        // Installing without startup clips still enters the source input-release
        // gate. The restore preflight requires that gate to have finished.
        rt.skip_to_title_menu()?;
        Ok(rt)
    }

    fn restore_into(&self, candidate: &mut Self, payload: &[u8]) -> Result<(), String> {
        let packages = serde_json::to_vec(&json!({
            "request_contract": "carpet-flight-installed-package-set-bootstrap/v1",
            "packages": self.packages,
        })).map_err(|e| e.to_string())?;
        let payload_len = u32::try_from(payload.len()).map_err(|_| "save is too large")?;
        let packages_len = u32::try_from(packages.len()).map_err(|_| "package set is too large")?;
        #[derive(serde::Deserialize)]
        struct Header<'a> {
            save_contract: &'a str,
        }
        let header: Header<'_> = serde_json::from_slice(payload).map_err(|e| format!("read saved game: {e}"))?;
        let load = match header.save_contract {
            sim_core::campaign::backend::MC2_WORLD_SAVE_CONTRACT => mc_game_runtime_load_world_with_retained_packages_json_v1,
            sim_core::campaign::backend::MC2_CAMPAIGN_MAP_SAVE_CONTRACT |
            sim_core::campaign::backend::MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT => mc_game_runtime_load_replay_with_retained_packages_json_v1,
            _ => return Err("unsupported saved game format".into()),
        };
        check(unsafe {
            load(candidate.handle, candidate.outer_generation(), self.handle, self.outer_generation(),
                u8::from(self.mode() != "title" || self.warm_restore_context),
                packages.as_ptr(), packages_len, payload.as_ptr(), payload_len)
        }, "load saved game")?;
        candidate.refresh_identity()
    }

    pub fn return_to_title(&mut self) -> Result<(), String> {
        match self.mode() {
            "playing" | "paused" => {
                if let Some((sg, tick)) = self.session_counters() {
                    let outer = self.outer_generation();
                    check(unsafe { mc_game_runtime_close_v1(self.handle, outer, sg, tick) }, "close")?;
                    self.refresh_identity()?;
                }
            }
            "loading" => {
                let outer_gen = self.outer_generation();
                check(unsafe { mc_game_runtime_cancel_loading_v1(self.handle, outer_gen) }, "cancel loading")?;
                self.refresh_identity()?;
            }
            "campaign" => {
                let _ = self.campaign_menu_cmd(&json!({ "action": "return_title" }));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn prepare_world_frame(&self) -> Result<(), String> {
        let (generation, tick) = self.session_counters().ok_or("no active session")?;
        check(unsafe { mc_native_campaign_prepare_world_frame_v1(self.handle, generation, tick) }, "prepare world frame")
    }

    pub fn render_indexed_scene(&mut self, scene_indices: &mut [u8], palette_rgb8: &mut [u8]) -> Result<(), String> {
        let (generation, tick) = self.session_counters().ok_or("no active session")?;
        let mut pixels = 0;
        let mut colors = 0;
        check(unsafe {
            mc_native_campaign_low_frame_copy_v1(
                self.handle, generation, tick, scene_indices.as_mut_ptr(), scene_indices.len() as u32,
                palette_rgb8.as_mut_ptr(), palette_rgb8.len() as u32, &mut pixels, &mut colors,
            )
        }, "low campaign frame")?;
        if pixels != 320 * 200 || colors != 768 {
            return Err("invalid low campaign frame extent".into());
        }
        Ok(())
    }

    pub fn read_observation(&mut self) -> Option<RenderObservation> {
        let (sg, tick) = self.session_counters()?;
        let outer = self.outer_generation();
        let mut len = 0u32;
        let rc = unsafe {
            mc_game_runtime_render_observation_copy_v1(
                self.handle,
                outer,
                sg,
                tick,
                self.obs_buf.as_mut_ptr(),
                self.obs_buf.len() as u32,
                &mut len,
            )
        };
        if let Err(error) = check(rc, "render observation") {
            self.report_failure("presentation", &error);
            return None;
        }
        let Some(mut obs) = self.obs_buf.get(..len as usize).and_then(decode_mcpo_v5) else {
            self.report_failure("presentation", "Invalid render observation");
            return None;
        };
        // Authoritative persistent source menu state from `mc_game_runtime_player_menu_state_v1`
        // (MCPO v5 `source_menu_admission` is only a one-tick receipt on the tick an action ran!).
        let menu_state = self.player_menu_state();
        obs.spells_open = matches!(menu_state, 5 | 8);
        obs.map_open = matches!(menu_state, 6 | 7 | 8 | 11 | 12 | 14);
        obs.player_information_open = menu_state == 7;
        Some(obs)
    }

    pub fn read_minimap_into(&mut self, dst: &mut Option<MinimapSnapshot>) {
        let Some((sg, tick)) = self.session_counters() else {
            *dst = None;
            return;
        };
        let mut state = MinimapState::default();
        let rc = unsafe {
            mc_native_campaign_minimap_state(self.handle, sg, tick, &mut state, size_of::<MinimapState>() as u32)
        };
        if rc != 0 {
            *dst = None;
            return;
        }
        let snap = dst.get_or_insert_with(|| MinimapSnapshot {
            terrain: vec![0u8; 4096],
            coverage: vec![0u8; 4096],
            entities: Vec::new(),
            marks: Vec::new(),
        });
        snap.coverage.resize(4096, 0);
        let mut written = 0u32;
        let rc_cov = unsafe {
            mc_native_campaign_minimap_terrain_coverage_copy(
                self.handle,
                sg,
                tick,
                snap.coverage.as_mut_ptr(),
                4096,
                &mut written,
            )
        };
        if rc_cov != 0 || written != 4096 {
            *dst = None;
            return;
        }
        snap.entities.clear();
        if state.entity_count > 0 && state.entity_count <= 4096 {
            snap.entities.resize(state.entity_count as usize, MinimapEntity::default());
            let mut ew = 0u32;
            let _ = unsafe {
                mc_native_campaign_minimap_entities_copy(
                    self.handle,
                    sg,
                    tick,
                    0,
                    snap.entities.as_mut_ptr(),
                    state.entity_count,
                    size_of::<MinimapEntity>() as u32,
                    &mut ew,
                )
            };
            snap.entities.truncate(ew as usize);
        }
        snap.marks.clear();
        if state.mark_count > 0 && state.mark_count <= 4096 {
            snap.marks.resize(state.mark_count as usize, MinimapMark::default());
            let mut mw = 0u32;
            let _ = unsafe {
                mc_native_campaign_minimap_marks_copy(
                    self.handle,
                    sg,
                    tick,
                    0,
                    snap.marks.as_mut_ptr(),
                    state.mark_count,
                    size_of::<MinimapMark>() as u32,
                    &mut mw,
                )
            };
            snap.marks.truncate(mw as usize);
        }

        // Read 64x64 minimap terrain from compatibility presentation frame
        let query = PresentationFrameQuery {
            abi_version: 2,
            struct_size: size_of::<PresentationFrameQuery>() as u32,
            generation: sg,
            tick,
            presentation_revision: tick,
            viewport_width: 320,
            viewport_height: 200,
            screen_stride: 320,
            vga_resolution: 1,
            ..Default::default()
        };
        let mut pinfo = PresentationFrameInfo::default();
        let rc_p = unsafe {
            mc_native_campaign_presentation_frame_copy(
                self.handle,
                &query,
                self.scratch_64k.as_mut_ptr(),
                self.scratch_64k.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut pinfo,
                size_of::<PresentationFrameInfo>() as u32,
            )
        };
        snap.terrain.fill(0);
        snap.terrain.resize(4096, 0);
        if rc_p == 0 {
            for y in 0..64 {
                snap.terrain[y * 64..(y + 1) * 64].copy_from_slice(&self.scratch_64k[y * 320..y * 320 + 64]);
            }
        }
    }

    pub fn hud_state(&self) -> Option<HudSnapshot> {
        let (sg, tick) = self.session_counters()?;
        let mut row = HudSnapshot::default();
        let rc = unsafe {
            mc_native_campaign_day_hud_state(self.handle, sg, tick, &mut row, size_of::<HudSnapshot>() as u32)
        };
        if rc == 0 { Some(row) } else { None }
    }

    pub fn music_state(&self) -> Option<MusicSnapshot> {
        let (sg, tick) = self.session_counters()?;
        let mut row = MusicSnapshot::default();
        let rc = unsafe {
            mc_native_campaign_day_music_state(self.handle, sg, tick, &mut row, size_of::<MusicSnapshot>() as u32)
        };
        if rc == 0 { Some(row) } else { None }
    }

    pub fn advance_music(&self, row: MusicSnapshot, callbacks: u32) -> Option<MusicSnapshot> {
        let mut out = MusicSnapshot::default();
        let rc = unsafe {
            mc_native_campaign_day_music_advance(
                self.handle,
                row.generation,
                row.tick,
                callbacks,
                &mut out,
                size_of::<MusicSnapshot>() as u32,
            )
        };
        (rc == 0).then_some(out)
    }

    pub fn complete_audio_voice(&self, sess_gen: u64, voice_idx: u16, seq: u64) {
        let _ = unsafe { mc_game_runtime_audio_voice_complete_v1(self.handle, sess_gen, voice_idx, seq) };
    }

    /// Faithfully mirrors `web/original_gameplay_audio.py::GameplayJournal.poll`:
    /// reads `effect_head` from MCPO v5, pages `mc_game_session_events_json_v1`,
    /// queries `mc_game_runtime_audio_command_for_event_v1`, and calls `release_v1` / `discard_v1`.
    pub fn poll_gameplay_audio(
        &mut self,
        journal: &mut GameplayAudioJournal,
        obs: &RenderObservation,
        available_sounds: &HashMap<u16, Arc<PcmClip>>,
    ) -> Vec<AudioCommand> {
        let Some((sg, tick)) = self.session_counters() else {
            return Vec::new();
        };
        let head = obs.effect_head;
        if journal.session_gen != sg {
            journal.session_gen = sg;
            // Pause and resume change the public generation but retain the journal position.
            journal.waiting.clear();
            journal.voices.clear();
        }
        if self.mode() != "playing" {
            journal.cursor = head;
            journal.waiting.clear();
            journal.voices.clear();
            return Vec::new();
        }

        let mut page_guard = 0usize;
        while journal.cursor < head && page_guard < 32 {
            page_guard += 1;
            let mut len = 0u32;
            let rc = unsafe {
                mc_game_session_events_json_v1(
                    self.handle,
                    sg,
                    tick,
                    journal.cursor,
                    256,
                    std::ptr::null_mut(),
                    0,
                    &mut len,
                )
            };
            if rc != 10 || len == 0 {
                self.report_failure("event_drain", &format!("Cannot size event page at {} (status {rc}, bytes {len})", journal.cursor));
                break;
            }
            self.events_json_buf.resize(len as usize, 0);
            let rc2 = unsafe {
                mc_game_session_events_json_v1(
                    self.handle,
                    sg,
                    tick,
                    journal.cursor,
                    256,
                    self.events_json_buf.as_mut_ptr(),
                    len,
                    &mut len,
                )
            };
            if let Err(error) = check(rc2, "read event page") {
                self.report_failure("event_drain", &error);
                break;
            }
            let Some(v) = self.events_json_buf.get(..len as usize).and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok()) else {
                self.report_failure("event_drain", "Malformed event page");
                break;
            };
            let page = &v["value"];
            let next_cursor = page["next_cursor"]
                .as_u64()
                .or_else(|| page["next_cursor"].as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(journal.cursor);
            if next_cursor <= journal.cursor || next_cursor > head {
                self.report_failure("event_drain", &format!("Invalid event cursor {next_cursor} (expected {}..={head})", journal.cursor+1));
                break;
            }
            if let Some(events) = page["events"].as_array() {
                for row in events {
                    let eid = row["event_id"].as_str().unwrap_or("");
                    if eid == "audio.sound_prepared" || eid == "audio.loop_ended" {
                        if let Some(seq) = row["sequence"]
                            .as_u64()
                            .or_else(|| row["sequence"].as_str().and_then(|s| s.parse().ok()))
                        {
                            journal.waiting.insert(seq);
                        }
                    }
                }
            }
            journal.cursor = next_cursor;
        }

        let enabled = self.preferences_ref().sound_enabled;
        let mut emitted = Vec::new();
        self.pending_audio_seqs.clear();
        self.pending_audio_seqs.extend(journal.waiting.iter().copied());
        for i in 0..self.pending_audio_seqs.len() {
            let seq = self.pending_audio_seqs[i];
            let mut cmd = AudioCommand::default();
            let rc = unsafe {
                mc_game_runtime_audio_command_for_event_v1(
                    self.handle,
                    sg,
                    seq,
                    &mut cmd,
                    size_of::<AudioCommand>() as u32,
                )
            };
            if rc == 10 {
                // muted, inaudible, or no sidecar
                journal.waiting.remove(&seq);
                continue;
            }
            if let Err(error) = check(rc, "audio command") {
                self.report_failure("audio", &error);
                journal.waiting.remove(&seq);
                continue;
            }
            if cmd.action == 0 {
                // wait for native source-pool flush
                continue;
            }
            let can_play = enabled && matches!(cmd.action, 1 | 2 | 7 | 8);
            if can_play && cmd.asset_ref_index >= MC_CAMPAIGN_FIREBALL_LAUNCH_ASSET_REF
                && !journal.authored_spell_samples.contains_key(&cmd.asset_ref_index)
            {
                let sample = read_sized_bytes("retained campaign sound", |buf, cap, len| unsafe {
                    mc_game_runtime_audio_sample_copy_v1(
                        self.handle, sg, cmd.asset_ref_index, buf, cap, len,
                    )
                }).and_then(|bytes| PcmClip::from_wav_bytes(&bytes).map(Arc::new));
                if let Err(error) = &sample {
                    self.report_failure("audio", error);
                }
                journal.authored_spell_samples.insert(cmd.asset_ref_index, sample);
            }
            let playable = can_play && journal.sample(&cmd, available_sounds).is_some();
            if playable {
                if matches!(cmd.action, 1 | 2) {
                    journal.voices.insert(cmd.voice_index, seq);
                }
                if cmd.action == 8 && cmd.loop_count == 0 && cmd.play_type == 4 && cmd.volume_q15 == 512 {
                    journal.voices.remove(&cmd.voice_index);
                }
                emitted.push(cmd);
                let _ = unsafe { mc_game_runtime_audio_command_release_v1(self.handle, sg, seq) };
            } else {
                let _ = unsafe { mc_game_runtime_audio_command_discard_v1(self.handle, sg, seq) };
            }
            journal.waiting.remove(&seq);
        }
        emitted
    }

    pub fn abandon_confirmation_open(&self) -> bool {
        matches!(self.player_menu_state(), 13 | 14)
    }

    pub fn player_menu_state(&self) -> u8 {
        let Some((sg, tick)) = self.session_counters() else {
            return 0;
        };
        let mut st = 0u8;
        let _ = unsafe {
            mc_game_runtime_player_menu_state_v1(self.handle, self.outer_generation(), sg, tick, &mut st)
        };
        st
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { mc_game_runtime_destroy_v1(self.handle) };
        }
    }
}

pub(crate) fn check(rc: i32, ctx: &str) -> Result<(), String> {
    if rc == 0 {
        return Ok(());
    }
    let mut len = 0u32;
    unsafe { mc_native_last_error_length(&mut len) };
    let mut buf = vec![0u8; len as usize + 1];
    unsafe { mc_native_last_error_copy(buf.as_mut_ptr(), buf.len() as u32, &mut len) };
    let msg = String::from_utf8_lossy(&buf[..len as usize]).into_owned();
    Err(format!("{ctx}: status {rc}: {msg}"))
}

#[cfg(test)]
#[path = "sim/save_restore_tests.rs"]
mod save_restore_tests;

#[cfg(test)]
#[path = "sim/hd_art_tests.rs"]
mod hd_art_tests;

#[cfg(test)]
#[path = "sim/native_1080_tests.rs"]
mod native_1080_tests;

#[cfg(feature = "browser-frontend")]
#[path = "sim/browser_owner.rs"]
mod browser_owner;
