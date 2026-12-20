use crate::{
    CameraPose, ObjectiveProgress, ParticipantNotification, PlayerMotion, PlayerPose, PlayerVitals,
    PresentationEntity, SourceMenuAdmission, SourceScoreboard, SourceTopStatus, SpellObservation,
    serialize_u64_decimal,
};
use serde::Serialize;

/// The live presentation subset of a campaign snapshot. Diagnostic receipts
/// are deliberately absent: obtaining this view must not hash world state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GameRenderObservation {
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub tick: u64,
    #[serde(serialize_with = "serialize_u64_decimal")]
    pub effect_head: u64,
    pub player_pose: PlayerPose,
    pub player_motion: PlayerMotion,
    pub player_vitals: PlayerVitals,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_menu_admission: Option<SourceMenuAdmission>,
    pub return_to_title_requested: bool,
    pub source_scoreboard: SourceScoreboard,
    pub participant_notifications: Vec<ParticipantNotification>,
    pub player_wall_contact_counter: i8,
    pub player_hand_selection_flash_ticks: [u8; 2],
    pub source_top_status: SourceTopStatus,
    pub player_immobilized_ticks: u16,
    pub source_camera_pose: CameraPose,
    pub source_camera_fov: i16,
    pub player_spells: Vec<SpellObservation>,
    pub spell_menu_has_any_spell: bool,
    pub spell_menu_wizard_colors: [u8; 2],
    pub spell_menu_panels_opaque: bool,
    pub objective_progress: ObjectiveProgress,
    pub objective_textbox_ticks: u8,
    pub objective_secret_announcement_record: Option<u16>,
    pub exit_sequence_active: bool,
    pub presentation_entities: Vec<PresentationEntity>,
}
