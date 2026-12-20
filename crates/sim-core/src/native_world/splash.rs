use crate::Position;

/// Water splashes stay mapped until the end of their animation lifecycle.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredModel5WaterSplashSource {
    pub source_entity_index: u16,
    pub entity_id: u16,
    pub entity_rng: u16,
    pub source_class: u8,
    pub model: u8,
    pub action: u8,
    pub max_life: i16,
    pub life: i16,
    pub subspell_index: u16,
    pub dword_0x10: i32,
    pub control_flags: u32,
    pub sprite_index: u16,
    pub animation_frame: u8,
    /// None uses the current sprite's retained particle animation limit.
    pub animation_limit: Option<u8>,
    pub actual_speed: i16,
    pub collision_axes: Option<[i16; 4]>,
    pub last_sound_id: u16,
    pub position: Position,
    pub phase: u8,
    pub drawing_enabled: bool,
    pub active: bool,
}
