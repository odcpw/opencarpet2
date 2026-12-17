//! Fireball projectiles and their source collision dimensions.

use crate::native_world::{Position, FIREBALL_COLLISION_VERTICAL_OFFSET, FIREBALL_COLLISION_HALF_WIDTH, FIREBALL_COLLISION_HALF_HEIGHT};

/// Semantic producer identity for the shared class-9/model-0 Fireball row.
/// Player spell projectiles acquire and steer toward a target; creature
/// projectiles retain their launch yaw and adjust pitch toward their bound
/// player target.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FireballProjectileOrigin {
    PlayerSpell,
    CastleDefense,
    Firefly,
    Dragon,
    Worm,
    Wyvern,
    Creature18,
    Creature21,
    Creature27,
    FinalBoss,
    Eruption,
    Cymmerian,
}

/// The shared class-9/model-0 Fireball flyer. Its callback owns target
/// guidance, movement, and transactional construction of a distinct class-10
/// impact; `origin` selects the source-authored guidance rule without exposing
/// an MC2 class/model selector as game-domain policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FireballProjectileRow {
    pub origin: FireballProjectileOrigin,
    /// SetEntityIndex changes appearance independently of collision axes.
    pub visual_index: u16,
    /// A later SetEntityIndexAndRot owns these source yaw/pitch/roll/fov
    /// collision axes. None retains the ordinary particle340 constructor.
    pub collision_axes: Option<[i16; 4]>,
    /// Descriptor61 target selectors retained in source xtype/xsubtype bytes.
    pub target_class: u8,
    pub target_model: u8,
    pub source_entity_index: u16,
    pub entity_rng: u16,
    pub owner_entity_index: u16,
    pub holder_entity_index: u16,
    pub source_subspell_index: u16,
    pub source_mana: i32,
    pub source_class: u8,
    pub source_model: u8,
    pub action: u8,
    pub payload: i32,
    /// A retained target can hit a newly launched flyer at this address.
    /// Keep incoming contact separate from the outgoing spell payload.
    #[serde(default)]
    pub pending_damage: i32,
    #[serde(default)]
    pub pending_attacker_entity_index: u16,
    pub position: Position,
    pub axis_position: Position,
    pub yaw: i16,
    pub pitch: i16,
    /// Desired yaw installed by `sub_67CB0`/`sub_65610`.
    pub roll: i16,
    /// Desired pitch installed by `sub_67CB0`/`sub_65610`.
    pub fov: i16,
    pub actual_speed: i16,
    pub minimum_speed: i16,
    pub life: i16,
    pub max_life: i16,
    /// Source `dword_0x10`, copied from the parent A4 byte.
    pub dword_0x10: i32,
    /// Source `word_0x96` guidance relation.
    pub target_source_entity_index: u16,
    /// Source byte-0 bit 1: target acquisition is attempted once.
    pub acquisition_attempted: bool,
    /// Source byte-1 bit 0x20: `sub_159E0` accounts this relation once.
    pub threat_accounted: bool,
    /// Retained raw control carrier for source flags not yet promoted to a
    /// semantic field.
    pub control_flags: u32,
    /// Kept for lossless compatibility with the old typed carrier. The flyer
    /// callback does not consume this class-10 impact field.
    pub source_word_2c: i16,
    pub phase: u8,
    pub active: bool,
    pub drawing_disabled: bool,
}

impl FireballProjectileRow {
    pub(crate) fn collision_shape(&self) -> crate::combat::area::Shape {
        let [vertical_offset, half_width, half_depth, half_height] =
            self.collision_axes.unwrap_or([
                FIREBALL_COLLISION_VERTICAL_OFFSET,
                FIREBALL_COLLISION_HALF_WIDTH,
                FIREBALL_COLLISION_HALF_WIDTH,
                FIREBALL_COLLISION_HALF_HEIGHT,
            ]);
        crate::combat::area::Shape { vertical_offset, half_width, half_depth, half_height }
    }
}
