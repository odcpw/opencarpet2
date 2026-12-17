//! MC2 Possession projectile and tier parameters.

use crate::Position;

pub const POSSESSION_SPELL_FAMILY: u8 = 1;
pub const POSSESSION_MANA_COST: i32 = crate::level_definition::POSSESSION_PROPERTIES.tiers[0].mana_cost;
pub const POSSESSION_LAUNCH_SOUND: u16 = 40;
pub const POSSESSION_HOLDER_ACTIVATION_TICKS: i16 = crate::level_definition::POSSESSION_PROPERTIES.tiers[0].cooldown as i16;
pub const POSSESSION_PROJECTILE_CLASS: u8 = 9;
pub const POSSESSION_PROJECTILE_MODEL: u8 = 1;
pub const POSSESSION_PROJECTILE_ACTION: u8 = 1;
pub const POSSESSION_STRONG_PROJECTILE_MODEL: u8 = 17;
pub const POSSESSION_STRONG_PROJECTILE_ACTION: u8 = 18;
pub const POSSESSION_PROJECTILE_SPEED: i16 = crate::level_definition::POSSESSION_PROPERTIES.projectile_speed;
pub const POSSESSION_PROJECTILE_LIFETIME_TICKS: i16 = crate::level_definition::POSSESSION_PROPERTIES.projectile_lifetime;
pub const POSSESSION_PROJECTILE_RENDER_INDEX: u16 = 209;
pub const POSSESSION_PROJECTILE_BASE_TMAP: u16 = 144;
pub const POSSESSION_PROJECTILE_RENDER_MODE: u8 = 21;
pub const POSSESSION_IMPACT_CLASS: u8 = 10;
pub const POSSESSION_IMPACT_MODEL: u8 = 12;
pub const POSSESSION_IMPACT_ACTION: u8 = 12;
pub const POSSESSION_IMPACT_LIFE: i16 = 8;
pub const POSSESSION_IMPACT_RENDER_INDEX: u16 = 41;
pub const POSSESSION_IMPACT_BASE_TMAP: u16 = 54;
pub const POSSESSION_IMPACT_RENDER_MODE: u8 = 21;
pub const POSSESSION_IMPACT_LOGICAL_HEIGHT: u16 = 250;

/// `NewAdd0A0C_4E8C0` installs a 512×512 source collision/search volume for
/// the nine live model-12 ownership-mailbox updates.
pub const POSSESSION_IMPACT_COLLISION_HALF_WIDTH: i16 = 512;
pub const POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET: i16 = 0;
pub const POSSESSION_IMPACT_COLLISION_HALF_HEIGHT: i16 = 512;
pub const POSSESSION_IMPACT_ANIMATION_LIMIT: u8 = 1;
pub const POSSESSION_ATTRACTION_MODEL: u8 = 54;
pub const POSSESSION_ATTRACTION_ACTION: u8 = 59;
pub const POSSESSION_ATTRACTION_LIFE: i16 = 128;
pub const POSSESSION_ATTRACTION_RENDER_INDEX: u16 = 0;
pub const POSSESSION_ATTRACTION_BASE_TMAP: u16 = 8;
pub const POSSESSION_ATTRACTION_RENDER_MODE: u8 = 20;
pub const POSSESSION_ATTRACTION_LOGICAL_HEIGHT: u16 = 250;
pub const POSSESSION_ATTRACTION_TIER_ONE_RADIUS_SQUARED: u32 = 3_840 * 3_840;
pub const POSSESSION_ATTRACTION_TIER_TWO_RADIUS_SQUARED: u32 = 5_120 * 5_120;
pub const POSSESSION_ATTRACTION_MAX_SPEED: i16 = 42;
pub const POSSESSION_ATTRACTION_COLLISION_HALF_WIDTH: i16 = 1_024;
pub const POSSESSION_ATTRACTION_COLLISION_VERTICAL_OFFSET: i16 = 0;
pub const POSSESSION_ATTRACTION_COLLISION_HALF_HEIGHT: i16 = 16_384;
pub const POSSESSION_STRONG_IMPACT_MODEL: u8 = 70;
pub const POSSESSION_STRONG_IMPACT_ACTION: u8 = 77;
pub const POSSESSION_STRONG_IMPACT_PAYLOAD: i32 = 1;
pub const POSSESSED_BUILDING_RENDER_INDEX: u16 = 177;
pub const POSSESSED_BUILDING_BASE_TMAP: u16 = 96;
pub const POSSESSED_BUILDING_RENDER_MODE: u8 = 0;
pub const POSSESSED_BUILDING_LOGICAL_HEIGHT: u16 = 400;
pub const POSSESSION_TIER_THRESHOLDS_SINGLE_PLAYER: [i32; 3] = crate::level_definition::SPELL_TIER_THRESHOLDS[1];
pub const POSSESSION_PROJECTILE_LOGICAL_HEIGHT: u16 = 150;
pub const POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH: i16 = 180;
pub const POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET: i16 = 75;
pub const POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT: i16 = 187;
pub const POSSESSION_CREATED_MANA: i32 = 512;
pub const POSSESSION_SOUND: u16 = 4;

#[must_use]
pub const fn impact_is_presentational(model: u8) -> bool {
    !matches!(
        model,
        POSSESSION_IMPACT_MODEL | POSSESSION_ATTRACTION_MODEL | POSSESSION_STRONG_IMPACT_MODEL
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PossessionSpellProfile {
    pub(crate) tier: u8,
    pub(crate) projectile_model: u8,
    pub(crate) projectile_action: u8,
    pub(crate) output_subtype: u8,
    pub(crate) attraction_radius_squared: u32,
}

pub(crate) fn possession_spell_profile(tier: i8) -> PossessionSpellProfile {
    match tier.clamp(0, 2) {
        0 => PossessionSpellProfile {
            tier: 0,
            projectile_model: POSSESSION_PROJECTILE_MODEL,
            projectile_action: POSSESSION_PROJECTILE_ACTION,
            output_subtype: POSSESSION_IMPACT_MODEL,
            attraction_radius_squared: 0,
        },
        1 => PossessionSpellProfile {
            tier: 1,
            projectile_model: POSSESSION_STRONG_PROJECTILE_MODEL,
            projectile_action: POSSESSION_STRONG_PROJECTILE_ACTION,
            output_subtype: POSSESSION_ATTRACTION_MODEL,
            attraction_radius_squared: POSSESSION_ATTRACTION_TIER_ONE_RADIUS_SQUARED,
        },
        _ => PossessionSpellProfile {
            tier: 2,
            projectile_model: POSSESSION_STRONG_PROJECTILE_MODEL,
            projectile_action: POSSESSION_STRONG_PROJECTILE_ACTION,
            // Factory input 69 aliases the model-54/action-59 constructor.
            output_subtype: 69,
            attraction_radius_squared: POSSESSION_ATTRACTION_TIER_TWO_RADIUS_SQUARED,
        },
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PossessionProjectile {
    pub id: u32,
    /// Authoritative remc2 entity-arena slot. `id` remains presentation-only.
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life_ticks: i16,
    /// Source class-9 constructor branch selected from the Possession tier.
    pub tier: u8,
    /// Source byte 0x44. Input 69 aliases model 54/action 59.
    pub output_subtype: u8,
    /// Source dword 0x10 copied into the action-59 attraction field.
    pub attraction_radius_squared: u32,
    /// Source `word_0x96`: zero when no target was acquired.
    pub target_entity_index: u16,
    /// Source `struct_byte_0xc_12_15.byte[0] & 2`: acquisition runs once.
    pub acquisition_initialized: bool,
    pub active: bool,
}
