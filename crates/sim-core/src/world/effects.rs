//! Fire, impact and smoke behavior over the authoritative source arena.
//!
//! This owner has no session access. The source adapter supplies immutable
//! content and retained particle rows; the scheduler applies common cadence,
//! publishes the returned sound/damage operations, and reclaims hidden rows.

use crate::{Position, FlightWorld, native_world::EntitySnapshot};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
pub(crate) mod lighting;
pub(crate) mod splash;
pub(crate) mod summon_expiry;

use crate::level_definition::{EffectDefinition, EffectKind};
#[cfg(feature = "mc2")]
use crate::native_world::{
    AuthoredModel76Source, Model76Child, ParticleParameter,
    SessionTerrain,
};
#[cfg(feature = "mc2")]
use crate::renderable_map_chain::RenderableMapSeed;
#[cfg(feature = "mc2")]
use crate::{campaign::source_arena::SourceArena, move_entity};
#[cfg(feature = "mc2")]
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DamagePulse {
    pub(crate) position: Position,
    pub(crate) owner: u16,
    pub(crate) payload: u16,
    pub(crate) half_width: i16,
    pub(crate) vertical_offset: i16,
    pub(crate) half_height: i16,
    /// sub_11400 writes the source damage mailbox; sub_10C80 also reports hits.
    pub(crate) continuous: bool,
    pub(crate) selector: (u8, u8),
}

/// The combat adapter owns actor carriers and mailboxes. Effects add only
/// 10C80's separate MSPRD-backed class-10/model-45 source-list traversal.
pub(crate) trait DamageWorld: crate::combat::area::AreaWorld {
    fn model45_slots(&self) -> Vec<u16>;
    fn model45_contact(&self, request: DamagePulse, slot: u16) -> Result<bool, String>;
}

fn damage_overlap(request: DamagePulse, target: crate::combat::area::Actor) -> bool {
    let dx = i32::from(target.position.x.wrapping_sub(request.position.x) as i16).abs();
    let dy = i32::from(target.position.y.wrapping_sub(request.position.y) as i16).abs();
    let dz = (i32::from(request.position.z) + i32::from(request.vertical_offset)
        - i32::from(target.position.z)
        - i32::from(target.shape.vertical_offset))
    .abs();
    dx < i32::from(request.half_width) + i32::from(target.shape.half_width)
        && dy < i32::from(request.half_width) + i32::from(target.shape.half_depth)
        && dz < i32::from(request.half_height) + i32::from(target.shape.half_height)
}

/// Exact mode-zero 10C80/11400 policies, sharing authoritative combat
/// carriers without treating either policy as 116A0. Only 10C80 returns the
/// hit count consumed by Meteor's experience award.
pub(crate) fn apply_damage(
    world: &mut impl DamageWorld,
    request: DamagePulse,
) -> Result<u16, String> {
    let mut hits = 0_u16;
    for slot in world.class3_slots() {
        if let Some(target) = world.actor(slot)
            && (target.class, target.model) == (3, 2)
            && target.source_id != request.owner
            && damage_overlap(request, target)
        {
            world.ordinary_damage(slot, request.payload, request.owner)?;
            hits = hits.wrapping_add(1);
        }
    }
    if !request.continuous {
        for slot in world.model45_slots() {
            // The source special list deliberately has no owner rejection.
            if world.model45_contact(request, slot)? {
                world.ordinary_damage(slot, request.payload, request.owner)?;
                hits = hits.wrapping_add(1);
            }
        }
    }
    let center_x = (i32::from(request.position.x) + 128) / 256;
    let center_y = (i32::from(request.position.y) + 128) / 256;
    let radius = (i32::from(request.half_width) + 255) / 256;
    for y in -radius..=radius {
        for x in -radius..=radius {
            for slot in world.cell_slots((center_x + x) as u8, (center_y + y) as u8) {
                let Some(target) = world.actor(slot) else {
                    continue;
                };
                let selected = request.selector.0 == u8::MAX
                    || (request.selector.0 == target.class
                        && (request.selector.1 == u8::MAX || request.selector.1 == target.model));
                if target.source_id != request.owner
                    && (target.class, target.model) != (3, 2)
                    && (request.continuous || (target.class, target.model) != (10, 45))
                    && target.damage_mask & 1 != 0
                    && target.control_flags & 8 != 0
                    && selected
                    && damage_overlap(request, target)
                {
                    let damage = if request.continuous && (target.class, target.model) == (2, 0) {
                        request.payload / 10
                    } else {
                        request.payload
                    };
                    world.ordinary_damage(slot, damage, request.owner)?;
                    hits = hits.wrapping_add(1);
                }
            }
        }
    }
    Ok(if request.continuous { 0 } else { hits })
}

// One MC2 model binding serves both imported placements and constructed
// effect children. Keep the bidirectional translation paired here.
macro_rules! source_effect_models {
    ($($kind:ident => $model:literal),+ $(,)?) => {
        pub(crate) const fn source_model(kind: EffectKind) -> u8 {
            match kind { $(EffectKind::$kind => $model,)+ }
        }
        pub(crate) const fn source_kind(model: u8) -> Option<EffectKind> {
            match model { $($model => Some(EffectKind::$kind),)+ _ => None }
        }
    };
}

source_effect_models! {
    Impact => 0,
    RadialExplosion => 1,
    Expiry => 2,
    ShortVisual => 3,
    DormantGroundMarker => 4,
    Ash => 5,
    GroundFire => 6,
    ImmediateVisual => 7,
    Smoke => 13,
    DarkSmoke => 14,
    BurningDebris => 16,
    Eruption => 18,
    EruptionSmoke => 19,
    LightningEndpoint => 23,
    LightningStorm => 38,
    AmbientSmoke => 60,
    PossessionContact => 70,
    FireSpheres => 76,
    FadingSmoke => 87,
}

fn next_rng(value: u16) -> u16 {
    value.wrapping_mul(9377).wrapping_add(9439)
}

fn draw(source: &mut EntitySnapshot) -> u16 {
    let rng = next_rng(source.entity_rng);
    source.set_entity_rng(rng);
    rng
}

fn animate(source: &mut EntitySnapshot) {
    if source.record[96] < source.record[97] {
        source.record[96] += 1;
    }
}

/// Common NewEvent and class-10 source prelude. Particle geometry is bound by
/// the caller's admitted presentation definition before publication.
pub(crate) fn initialize_effect_row(
    slot: u16,
    rng: u16,
    position: Position,
    definition: EffectDefinition,
) -> EntitySnapshot {
    let model = source_model(definition.kind());
    let mut row = crate::native_world::cave_features::new_event(slot, rng, position);
    row.class = 10;
    row.record[67] = 10;
    row.model = model;
    row.record[68] = model;
    row.set_source_action(match model {
        60 => 65,
        70 => 77,
        87 => 94,
        _ => model,
    });
    row.set_max_life(definition.lifetime_base());
    row.set_subspell_index(definition.damage());
    row.set_control_flags((row.control_flags & 0xfffd_fff7) | 0x0002_0000);
    row
}

fn pulse(source: &EntitySnapshot, continuous: bool) -> DamagePulse {
    DamagePulse {
        position: source.position,
        owner: source.source_id,
        payload: source.subspell_index,
        half_width: source.array_pitch(),
        vertical_offset: source.array_yaw(),
        half_height: source.array_fov(),
        continuous,
        selector: (source.record[69], source.record[70]),
    }
}

/// Shared class-10/model-1 source visit. The allocation callback sees each
/// already-committed RNG draw and may replace the parent at its address.
pub(crate) fn step_radial_explosion<F>(
    source: &mut EntitySnapshot,
    mut spawn_impact: F,
) -> Result<bool, String>
where
    F: FnMut(&mut EntitySnapshot, Position) -> Result<(), String>,
{
    let life = source.life;
    source.set_life(life.wrapping_sub(1));
    if life < 0 {
        source.disable_drawing();
        return Ok(false);
    }
    let sound = source.control_flags & 2 == 0;
    if sound {
        source.set_control_flags(source.control_flags | 2);
    }
    // SEARCH.DAT's normalized zero bitmap visits these three source cells.
    for (x, y) in [(0_i32, 0_i32), (1, 0), (0, 1)] {
        if draw(source) % 157 < 79 {
            continue;
        }
        let dx = i32::from(draw(source) % 129) - 160 + 192 * x;
        let dy = i32::from(draw(source) % 129) - 160 + 192 * y;
        let position = Position {
            x: source.position.x.wrapping_add(dx as u16),
            y: source.position.y.wrapping_add(dy as u16),
            z: source.position.z,
        };
        spawn_impact(source, position)?;
    }
    Ok(sound)
}

/// Terrain writes required by the shared source Impact callback.
pub(crate) trait ImpactTerrain: FlightWorld {
    fn ambient(&mut self, x: u8, y: u8, from: u8, to: u8) -> Result<(), String>;
    fn deform(&mut self, position: Position, half_width: i16, delta: i16) -> Result<(), String>;
}

/// Shared class-10/model-0 source visit; arena-independent damage is applied
/// at its original position before the synchronous terrain mutation.
pub(crate) fn step_impact_row<F, T: ImpactTerrain>(
    source: &mut EntitySnapshot,
    terrain: &mut T,
    mut apply_damage: F,
) -> Result<bool, String>
where
    F: FnMut(DamagePulse) -> Result<u16, String>,
{
    let age = source.source_dword_10();
    if age & 3 != 0 {
        source.set_source_dword_10(age.wrapping_sub(1));
        return Ok(false);
    }
    source.set_life(source.life.wrapping_sub(1));
    if source.life < -1 {
        source.disable_drawing();
        return Ok(false);
    }
    source.set_control_flags(source.control_flags & !1);
    // sub_30D50 caches the ground before its material/depression operation.
    let ground = terrain.ground_height(source.position);
    let sound = source.control_flags & 2 == 0;
    if sound {
        if source.control_flags & 0x0001_0000 == 0 {
            apply_damage(pulse(source, false))?;
        }
        let x = (source.position.x.wrapping_add(128) >> 8) as u8;
        let y = (source.position.y.wrapping_add(128) >> 8) as u8;
        let tile = crate::Tile { x, y };
        let tile_position = Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: source.position.z,
        };
        let material = terrain.terrain_type(tile_position);
        match material {
            26 | 10 | 11 => {
                let target = match material {
                    26 => 20,
                    10 => 21,
                    _ => 22,
                };
                terrain.ambient(x, y, (source.control_flags >> 16) as u8, target)?;
            }
            0 => {}
            value
                if (value < 6 || value > 34)
                    && terrain.angle_flags(tile) & 7 != 1
                    && i32::from(source.position.z) - i32::from(ground) <= 128
                    && terrain.angle_flags(crate::Tile {
                        x: (source.position.x >> 8) as u8,
                        y: (source.position.y >> 8) as u8,
                    }) & 15
                        != 0 =>
            {
                let delta = -((draw(source) % 7) as i16);
                terrain.deform(source.position, source.array_pitch(), delta)?;
            }
            _ => {}
        }
        source.set_control_flags(source.control_flags | 2);
        let shift = (draw(source) % 65) as i16 - 32;
        source.set_source_word_2c(shift);
    }
    let mut position = source.position;
    if position.z > ground {
        position.z = position.z.wrapping_add(source.source_word_2c());
    }
    position.z = position.z.max(ground);
    if let Some(ceiling) = terrain.ceiling_height(position) {
        position.z = position.z.min(ceiling.wrapping_sub(source.array_fov()));
    }
    source.set_position(position);
    animate(source);
    Ok(sound)
}
