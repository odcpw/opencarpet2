//! MC2 Fireball projectile, impact, and spell parameters.

use crate::combat::{
    area::Shape,
    collision::{source_entities_overlap, source_entities_overlap_xy},
};
use crate::world::mana::MANA_SPHERE_SEARCH_OFFSETS;
use crate::{FlightWorld, Position};

pub const FIREBALL_SPEED: i16 = crate::level_definition::FIREBALL_PROPERTIES.projectile_speed;
/// sub_6DCA0 clamps the inherited launch speed to these fixed source bounds,
/// independently of the carrier's constructor minimum speed.
pub const FIREBALL_LAUNCH_MIN_SPEED: i16 = 384;
pub const FIREBALL_LAUNCH_MAX_SPEED: i16 = 0x2000;
pub const FIREBALL_SPELL_FAMILY: u8 = 0;
pub const FIREBALL_LIFETIME_TICKS: i16 =
    crate::level_definition::FIREBALL_PROPERTIES.projectile_lifetime;
pub const FIREBALL_PAYLOAD: i32 =
    crate::level_definition::FIREBALL_PROPERTIES.tiers[0].power as i32;
pub const FIREBALL_MANA_COST: i32 = crate::level_definition::FIREBALL_PROPERTIES.tiers[0].mana_cost;
pub const FIREBALL_HOLDER_ACTIVATION_TICKS: u16 =
    crate::level_definition::FIREBALL_PROPERTIES.tiers[0].cooldown;

/// Qualified owner-data values from `DATA/SPELLS.DAT`, as loaded by remc2
/// before `sub_6D9C0` evaluates single-player progression.
pub const FIREBALL_TIER_THRESHOLDS_SINGLE_PLAYER: [i32; 3] =
    crate::level_definition::SPELL_TIER_THRESHOLDS[0];
pub const FIREBALL_LAUNCH_SOUND: u16 = 9;
pub const FIREBALL_IMPACT_RADIUS: u16 = 128;
pub const FIREBALL_RENDER_INDEX: u16 = crate::level_definition::FIREBALL_PROPERTIES.render_index;
pub const FIREBALL_BASE_TMAP: u16 = 463;
pub const FIREBALL_RENDER_MODE: u8 = 21;
pub const FIREBALL_LOGICAL_HEIGHT: u16 = 100;
pub const FIREBALL_IMPACT_RENDER_INDEX: u16 = 7;
pub const FIREBALL_IMPACT_BASE_TMAP: u16 = 38;
pub const FIREBALL_IMPACT_RENDER_MODE: u8 = 36;
pub const FIREBALL_IMPACT_LOGICAL_HEIGHT: u16 = 250;
pub const FIREBALL_PROJECTILE_CLASS: u8 = 9;
pub const FIREBALL_PROJECTILE_MODEL: u8 = 0;

/// `sub_65C20` applies a larger one-time yaw correction after acquisition;
/// subsequent `sub_65610` turns use descriptor 64's yaw/pitch limits.
pub const FIREBALL_INITIAL_YAW_TURN_LIMIT: i16 = 34;
pub const FIREBALL_HOMING_YAW_TURN_LIMIT: i16 = 5;
pub const FIREBALL_HOMING_PITCH_TURN_LIMIT: i16 = 22;
pub const FIREBALL_IMPACT_CLASS: u8 = 10;
pub const FIREBALL_IMPACT_MODEL: u8 = 0;
pub const FIREBALL_IMPACT_COLLISION_HALF_WIDTH: i16 = 128;
pub const FIREBALL_IMPACT_COLLISION_VERTICAL_OFFSET: i16 = 125;
pub const FIREBALL_IMPACT_COLLISION_HALF_HEIGHT: i16 = 128;

/// Fireball constructor row 340 carries `speed=97`; integer halving in
/// `SetEntityIndexAndRot_49CD0` gives a 48-unit horizontal radius.
/// `sub_10780` therefore visits SEARCH.DAT classes zero and one.
pub(crate) const FIREBALL_COLLISION_SEARCH_OFFSETS: [(i8, i8); 16] = MANA_SPHERE_SEARCH_OFFSETS;
pub(crate) const FIREBALL_COLLISION_HALF_WIDTH: i16 = 48;
pub(crate) const FIREBALL_COLLISION_VERTICAL_OFFSET: i16 = 50;
pub(crate) const FIREBALL_COLLISION_HALF_HEIGHT: i16 = 50;

/// A campaign shot inherits caster speed. The authored spell's ballistic flight
/// uses the configured speed from rest and from a moving carpet alike.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LaunchSpeed {
    Fixed,
    Inherit(i16),
}

/// Fields consumed by Fireball movement and collision, independent of arena
/// addresses, spell holders, model selectors and presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ProjectileFlight {
    pub(crate) position: Position,
    pub(crate) yaw: i16,
    pub(crate) pitch: i16,
    pub(crate) speed: i16,
    pub(crate) life: i16,
}

impl ProjectileFlight {
    pub(crate) fn launch(
        properties: crate::level_definition::FireballProperties,
        position: Position,
        yaw: i16,
        pitch: i16,
        speed: LaunchSpeed,
    ) -> Self {
        let speed = match speed {
            LaunchSpeed::Fixed => properties.projectile_speed,
            LaunchSpeed::Inherit(caster_speed) => properties
                .projectile_speed
                .wrapping_add(caster_speed)
                .clamp(FIREBALL_LAUNCH_MIN_SPEED, FIREBALL_LAUNCH_MAX_SPEED),
        };
        Self {
            position,
            yaw,
            pitch,
            speed,
            life: properties.projectile_lifetime,
        }
    }

    /// Advance an existing shot and return the pre-move position for contact.
    pub(crate) fn advance(position: &mut Position, yaw: i16, pitch: i16, speed: i16) -> Position {
        let previous = *position;
        crate::move_entity(position, yaw, pitch, speed);
        previous
    }
}

/// Expiry happens on the schedule that owns the projectile. The campaign only
/// ages misses, while authored shots age at the start of their visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LifetimeBoundary {
    Zero,
    Negative,
}

pub(crate) fn age(life: &mut i16, boundary: LifetimeBoundary) -> bool {
    *life = life.wrapping_sub(1);
    match boundary {
        LifetimeBoundary::Zero => *life == 0,
        LifetimeBoundary::Negative => *life < 0,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OverlapArithmetic {
    /// Square collision axes and a signed word vertical subtraction.
    Wrapping,
    /// Independent width/depth and a widened subtraction of vertical centres.
    Promoted,
}

pub(crate) fn overlaps(
    position: Position,
    shape: Shape,
    target: Position,
    target_shape: Shape,
    arithmetic: OverlapArithmetic,
) -> bool {
    match arithmetic {
        OverlapArithmetic::Wrapping => source_entities_overlap(
            position,
            shape.half_width,
            shape.vertical_offset,
            shape.half_height,
            target,
            target_shape.half_width,
            target_shape.vertical_offset,
            target_shape.half_height,
        ),
        OverlapArithmetic::Promoted => {
            let dz = (i32::from(target.z) + i32::from(target_shape.vertical_offset)
                - i32::from(position.z)
                - i32::from(shape.vertical_offset))
            .abs();
            source_entities_overlap_xy(
                position,
                shape.half_width,
                shape.half_depth,
                target,
                target_shape.half_width,
                target_shape.half_depth,
            ) && dz < i32::from(shape.half_height) + i32::from(target_shape.half_height)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TerrainContact {
    /// A point at or beyond a surface stops an authored shot.
    Point,
    /// The source tests strictly beyond ground or ceiling minus projectile height.
    Body { half_height: i16 },
}

pub(crate) struct SurfaceProbe {
    pub(crate) contact_height: Option<i16>,
    /// Source scratch uses the last sampled height even without contact.
    pub(crate) reference_height: i16,
}

pub(crate) fn probe_terrain(
    world: &impl FlightWorld,
    position: Position,
    rule: TerrainContact,
) -> SurfaceProbe {
    let ground = world.ground_height(position);
    let ground_hit = match rule {
        TerrainContact::Point => position.z <= ground,
        TerrainContact::Body { .. } => position.z < ground,
    };
    if ground_hit {
        return SurfaceProbe {
            contact_height: Some(ground),
            reference_height: ground,
        };
    }
    let ceiling = world.ceiling_height(position);
    let (contact_height, reference_height) = match rule {
        TerrainContact::Point => (ceiling.filter(|height| position.z >= *height), ceiling),
        TerrainContact::Body { half_height } => {
            let ceiling = ceiling.map(|height| height.wrapping_sub(half_height));
            (ceiling.filter(|height| position.z > *height), ceiling)
        }
    };
    SurfaceProbe {
        contact_height,
        reference_height: reference_height.unwrap_or(ground),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FireballProjectile {
    pub id: u32,
    /// Authoritative remc2 entity-arena slot. `id` remains presentation-only.
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life_ticks: i16,
    pub payload: i32,
    /// Source `word_0x96`: zero when no target was acquired.
    pub target_entity_index: u16,
    /// Source `struct_byte_0xc_12_15.byte[0] & 2`: acquisition runs once.
    pub acquisition_initialized: bool,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FireballImpact {
    pub id: u32,
    /// Authoritative remc2 entity-arena slot. `id` remains presentation-only.
    pub source_entity_index: u16,
    pub source_projectile_id: u32,
    pub owner_entity_index: u16,
    pub external_target_entity_index: u16,
    pub model: u8,
    pub position: Position,
    pub payload: i32,
    pub life_ticks: i16,
    pub entity_rng: u16,
    pub vertical_velocity: i16,
    /// Source class-10 `dword_0x10`, independent of render animation.
    pub phase: u32,
    /// Source `animationFrame_0x5C`; bounded by the selected particle mode.
    pub animation_frame: u8,
    pub damage_submitted: bool,
    pub active: bool,
}
