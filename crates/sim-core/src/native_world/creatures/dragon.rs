//! Authored class-5/model-0 Dragon construction, body following, damage
//! propagation, roaming, and player attack.
//!
//! Dragons use the shared class-5 root and NewEvent arena. This module owns
//! only the model-0 constructor sidecar, its sixteen action-232 body rows,
//! and the source-shaped undamaged action-1 callback reached by Level 3.

use crate::native_world::{ImportedCreature, ImportedCreatureRuntime, next_rng16, ENTITY_DRAW_DISABLED_BIT};

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

pub(crate) mod portable;

#[cfg(feature = "mc2")]
use crate::campaign::source_arena::{CreatureRootOrigin, SourceArena, SourceEntityHandle};
use crate::goat::GoatPlayerTarget;
use crate::level_definition::DRAGON_CLASS_PROPERTIES;
#[cfg(feature = "mc2")]
use crate::native_world::{
    EntitySnapshot,
    FireballProjectileOrigin,
    ArenaObjectKind, WorldObjectState, ParticleParameter, RuntimeRelation,
    RuntimeSnapshot, SessionTerrain, source_target,
};
#[cfg(feature = "mc2")]
use crate::renderable_map_chain::RenderableMapSeed;
#[cfg(feature = "mc2")]
use crate::{FlightEvent, SourceAudioCallTag, mark_source_audio_call};
use crate::{FlightWorld, Position};

pub(crate) const DRAGON_MODEL: u8 = 0;
/// NewEvent's source flags, copied from the root into every body row.
const DRAGON_CONSTRUCTOR_FLAGS: u32 = 8;
pub(crate) const DRAGON_ROAM_ACTION: u8 = 1;
pub(crate) const DRAGON_ATTACK_ACTION: u8 = 2;
pub(crate) const DRAGON_LINK_ACTION: u8 = 3;

pub(crate) const DRAGON_PRE_KILL_ACTION: u8 = 4;
pub(crate) const DRAGON_KILL_ACTION: u8 = 5;
pub(crate) const DRAGON_PART_ACTION: u8 = 232;
pub(crate) const DRAGON_PART_COUNT: usize = DRAGON_CLASS_PROPERTIES.part_spacing.len();
pub(crate) const DRAGON_ACTUAL_SPEED: i16 = DRAGON_CLASS_PROPERTIES.initial_speed;

/// Current class9 carrier fields read by source sub_1F0C0. The caller
/// projects raw and typed projectiles before the Dragon's actual visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DragonProjectileThreat {
    pub source_slot: u16,
    pub target: u16,
    pub life: i32,
    pub flags: u32,
    pub yaw: i16,
}

pub(crate) const DRAGON_INITIAL_MANA: i32 = DRAGON_CLASS_PROPERTIES.initial_mana;

pub(crate) const DRAGON_SEGMENT_MANA: i32 = DRAGON_CLASS_PROPERTIES.max_mana >> 5;
pub(crate) const DRAGON_SUBSPELL_INDEX: u16 = DRAGON_CLASS_PROPERTIES.contact_damage;
const DRAGON_DESCRIPTOR_CADENCE: u8 = DRAGON_CLASS_PROPERTIES.scan_period;
const DRAGON_TURN_LIMIT: i16 = DRAGON_CLASS_PROPERTIES.turn_limit;
const DRAGON_GROUND_CLEARANCE: i16 = DRAGON_CLASS_PROPERTIES.ground_clearance;
const DRAGON_DESCENT: i16 = DRAGON_CLASS_PROPERTIES.descent;
const DRAGON_MAX_TILE_SLOPE: i32 = DRAGON_CLASS_PROPERTIES.maximum_slope;
const DRAGON_RANGE: u16 = DRAGON_CLASS_PROPERTIES.target_range;
const DRAGON_VIEW_HALF_ANGLE: i16 = DRAGON_CLASS_PROPERTIES.target_half_angle;
const DRAGON_RENDER_SPEED: i16 = DRAGON_CLASS_PROPERTIES.body_width;
const DRAGON_RENDER_ROTATION: i16 = DRAGON_CLASS_PROPERTIES.body_height;
const DRAGON_FIREBALL_PAYLOAD: u16 = DRAGON_CLASS_PROPERTIES.projectile_damage;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct DragonLifecycleStep {
    pub(crate) handled: bool,
    pub(crate) retained_for_epilogue: bool,
    pub(crate) pre_kill_credit: Option<u16>,
    pub(crate) death_due: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DragonFireballLaunch {
    pub(crate) owner_entity_index: u16,
    pub(crate) target_entity_index: u16,
    pub(crate) constructor_position: Position,
    pub(crate) position: Position,
    pub(crate) target_position: Position,
    pub(crate) yaw: i16,
    pub(crate) pitch: i16,
    pub(crate) payload: u16,
}

/// Current occupant of the fixed predecessor address read by sub_1B6B0.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DragonPredecessor {
    pub(crate) class: u8,
    pub(crate) position: Position,
    pub(crate) yaw: Option<i16>,
}

fn step_dragon_motion<W: FlightWorld>(
    source: &mut ImportedCreature,
    state: &mut AuthoredDragonRuntime,
    terrain: &W,
) -> bool {
    // sub_1B8C0 consumes this one-shot suppression before terrain/motion.
    if state.control_flags & 0x800 != 0 {
        state.control_flags &= !0x800;
        return false;
    }
    let transition = crate::ground_creature_motion::step_ground_creature_motion(
        source.position,
        source.yaw,
        source.roll,
        source.actual_speed,
        terrain,
        crate::ground_creature_motion::GroundCreatureMotionConfig {
            half_width: state.render_pitch.max(state.render_roll),
            half_height: state.render_fov,
            ground_clearance: DRAGON_GROUND_CLEARANCE,
            descent: DRAGON_DESCENT,
            turn_limit: DRAGON_TURN_LIMIT,
            terrain_mask: u32::MAX,
            maximum_tile_slope: DRAGON_MAX_TILE_SLOPE,
        },
    );
    source.position = transition.position;
    source.yaw = transition.yaw;
    state.movement_blocked = transition.movement_blocked;
    if transition.killed {
        source.life = -1;
    }
    transition.killed
}

/// Consume the common creature mailbox/child-chain prefix shared by Dragon
/// actions 1 and 2. A damaged body segment is observed only when the root's
/// later numeric visit reaches this prefix.
fn consume_dragon_damage<W: FlightWorld>(
    source: &mut ImportedCreature,
    runtime: &mut ImportedCreatureRuntime,
    parts: &[AuthoredDragonPart],
    terrain: &W,
) -> bool {
    let mut damaged = false;
    if source.pending_word_0x62 != 0 {
        source.life = source.life.wrapping_sub(runtime.pending_damage);
        source.word_0x26 = source.pending_word_0x62;
        source.pending_word_0x62 = 0;
        runtime.pending_damage = 0;
        damaged = true;
    } else {
        source.word_0x26 = 0;
    }

    let mut child_slot = runtime.linked_head;
    while child_slot != 0 {
        let Some(child) = parts
            .iter()
            .find(|part| part.source_entity_index == child_slot)
        else {
            break;
        };
        if child.life < source.life {
            source.life = child.life;
            source.word_0x26 = child.word_0x26;
            damaged = true;
            break;
        }
        child_slot = child.next_entity_index;
    }

    // Source 1BF90/1C310 checks negative life even without a fresh mailbox
    // or lower child: terrain 57390 can write life directly before this visit.
    if !damaged && source.life >= 0 {
        return false;
    }
    if source.life < 0 {
        source.word_0x24 = source.word_0x26;
        source.action = 4;
    } else {
        source.word_0x96_150 = source.word_0x26;
        source.action = DRAGON_ATTACK_ACTION;
        let ground = terrain.ground_height(source.position);
        if source.position.z > ground {
            source.position.z = source.position.z.wrapping_sub(4);
        }
        if source.position.z <= ground {
            source.position.z = ground;
        }
    }
    true
}

fn step_dragon_tails<W: FlightWorld>(
    source: &mut ImportedCreature,
    state: &mut AuthoredDragonRuntime,
    terrain: &W,
    map_chains: &crate::renderable_map_chain::RenderableMapChains,
    projectiles: &[DragonProjectileThreat],
) {
    step_dragon_font_counter(source, state, map_chains, projectiles);
    step_dragon_vertical(source, terrain);
}

fn step_dragon_vertical<W: FlightWorld>(source: &mut ImportedCreature, terrain: &W) {
    source.position.z = source.position.z.wrapping_add(source.dword_0x10 as i16);
    source.dword_0x10 = source.dword_0x10.wrapping_sub(5);
    let ground = terrain.ground_height(source.position);
    if i32::from(source.position.z) < i32::from(ground) + 256 {
        source.dword_0x10 = 150;
    } else if let Some(ceiling) = terrain.ceiling_height(source.position)
        && i32::from(source.position.z) > i32::from(ceiling) - 256
    {
        source.dword_0x10 = -150;
    }
}

/// Source sub_1F0C0, activated by a guided projectile's real target-selection
/// write. The counter and dodge fields remain on the existing Dragon rows.
fn step_dragon_font_counter(
    source: &mut ImportedCreature,
    state: &mut AuthoredDragonRuntime,
    map_chains: &crate::renderable_map_chain::RenderableMapChains,
    projectiles: &[DragonProjectileThreat],
) {
    if state.font_type_index == 0 {
        return;
    }
    state.font_type_index = state.font_type_index.wrapping_sub(1);
    if source.byte_0x46_70 != 0 {
        if state.dodge_remaining != 0 {
            let threat = projectiles
                .iter()
                .find(|row| row.source_slot == source.word_0x24);
            if let Some(threat) =
                threat.filter(|row| row.life >= 0 && row.flags & ENTITY_DRAW_DISABLED_BIT == 0)
            {
                let yaw = if source.word_0x24 & 1 != 0 {
                    threat.yaw.wrapping_add(512)
                } else {
                    threat.yaw.wrapping_sub(512)
                } & 2047;
                crate::move_entity(
                    &mut source.position,
                    yaw,
                    0,
                    48_i16.wrapping_mul(state.dodge_remaining),
                );
                state.dodge_remaining = state.dodge_remaining.wrapping_sub(1);
            } else {
                source.byte_0x46_70 = 0;
                source.word_0x24 = 0;
            }
        } else {
            source.byte_0x46_70 = 0;
            source.word_0x24 = 0;
        }
    } else {
        let threat = crate::renderable_map_chain::search::source_map_search_slots(
            map_chains,
            source.position,
            &crate::renderable_map_chain::search::source_search_offsets(4),
        )
        .into_iter()
        .find(|slot| {
            projectiles
                .iter()
                .any(|row| row.source_slot == *slot && row.target == state.entity_id)
        });
        if let Some(threat) = threat {
            state.dodge_remaining = 5;
            source.byte_0x46_70 = source.byte_0x46_70.wrapping_add(1);
            source.word_0x24 = threat;
        }
    }
}

fn first_close_dragon(
    source: ImportedCreature,
    frozen_model0_slots: &[u16],
    roots: &[ImportedCreature],
    dragons: &[AuthoredDragonRuntime],
    separation: i16,
    signed_axes: bool,
) -> Option<ImportedCreature> {
    let source_id = dragons.iter().find(|row| row.source_entity_index == source.source_entity_index)?.entity_id;
    frozen_model0_slots
        .iter()
        .find_map(|slot| {
            roots.iter().find(|peer| {
                peer.active
                    && peer.life >= 0
                    && peer.source_entity_index == *slot
                    && peer.model == DRAGON_MODEL
                    && dragons.iter().any(|row| row.source_entity_index == *slot && row.entity_id != source_id)
                    && if signed_axes {
                        dragon_signed_axes_within(source.position, peer.position, separation)
                    } else {
                        dragon_axes_within(source.position, peer.position, separation)
                    }
            })
        })
        .copied()
}

/// The source's u16 coordinates promote to int before subtraction; map-edge
/// positions are not adjacent for this rectangular separation check.
fn dragon_axes_within(left: Position, right: Position, separation: i16) -> bool {
    (i32::from(left.x) - i32::from(right.x)).abs() < i32::from(separation)
        && (i32::from(left.y) - i32::from(right.y)).abs() < i32::from(separation)
}

/// Unlike 1C310/1E700, 1C560 explicitly casts each coordinate to i16 first.
fn dragon_signed_axes_within(left: Position, right: Position, separation: i16) -> bool {
    (i32::from(left.x.cast_signed()) - i32::from(right.x.cast_signed())).abs() < i32::from(separation)
        && (i32::from(left.y.cast_signed()) - i32::from(right.y.cast_signed())).abs() < i32::from(separation)
}

fn distance_3d_wrapped(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    let dz = i32::from(right.z.wrapping_sub(left.z));
    crate::legacy_sqrt(
        dx.wrapping_mul(dx)
            .wrapping_add(dy.wrapping_mul(dy))
            .wrapping_add(dz.wrapping_mul(dz))
            .cast_unsigned(),
    )
}

fn apply_dragon_wander(source: &mut ImportedCreature) {
    source.entity_rng = next_rng16(source.entity_rng);
    let direction = source.entity_rng;
    source.entity_rng = next_rng16(source.entity_rng);
    let sign = if direction % 157 < 79 { -1 } else { 1 };
    let delta =
        i16::try_from((source.entity_rng & 0x00ff) + 85).expect("Dragon wander delta fits i16");
    source.roll = source.roll.wrapping_add(sign * delta) & 0x07ff;
}

fn nearest_dragon_player(
    source: ImportedCreature,
    players: &[GoatPlayerTarget],
) -> Option<u16> {
    let range_squared = u32::from(DRAGON_RANGE).pow(2);
    players
        .iter()
        .filter(|player| player.control_flags & 0x20 == 0)
        .filter_map(|player| {
            let distance = squared_wrapping_xy_distance(source.position, player.position);
            let heading = crate::heading_for_positions(source.position, player.position);
            (distance <= range_squared
                && crate::angle_distance(i32::from(source.yaw), heading) < DRAGON_VIEW_HALF_ANGLE)
                .then_some((distance, player.entity_index))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, entity_index)| entity_index)
}

fn nearest_unlinked_dragon(
    source: ImportedCreature,
    frozen_model0_slots: &[u16],
    roots: &[ImportedCreature],
    dragons: &[AuthoredDragonRuntime],
) -> Option<u16> {
    let range_squared = u32::from(DRAGON_RANGE).pow(2);
    frozen_model0_slots
        .iter()
        .filter_map(|slot| {
            let peer = roots.iter().find(|peer| {
                peer.active
                    && peer.life >= 0
                    && peer.source_entity_index == *slot
                    && peer.source_entity_index != source.source_entity_index
                    && peer.model == DRAGON_MODEL
                    && dragons
                        .iter()
                        .find(|state| state.source_entity_index == *slot)
                        .is_some_and(|state| state.linked_entity_index == 0)
            })?;
            let distance = squared_wrapping_xy_distance(source.position, peer.position);
            let heading = crate::heading_for_positions(source.position, peer.position);
            (distance <= range_squared
                && crate::angle_distance(i32::from(source.yaw), heading) < DRAGON_VIEW_HALF_ANGLE)
                .then_some((distance, *slot))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, slot)| slot)
}

use crate::combat::collision::squared_wrapping_xy_distance;

#[cfg(all(test, feature = "mc2"))]
#[path = "dragon/lightning_consumer_tests.rs"]
mod lightning_consumer_tests;

/// Mutable source fields specific to an authored class-5/model-0 Dragon.
/// The generic class-5 root remains the entity authority; this sidecar owns
/// the linked body chain and presentation fields installed by `sub_4B240`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredDragonRuntime {
    pub source_entity_index: u16,
    /// Source `id_0x1A`, independent of the player/mana owner at word 0x94.
    pub entity_id: u16,
    pub stage_var1: u8,
    pub stage_var2: u8,
    /// Source word_0x4A, preserving the stage to restore after Alliance.
    pub stage_relation: u16,
    pub parent_entity_index: u16,
    pub parent_generation: u32,
    pub stage_remaining: i16,
    /// Source word_0x30, the original Alliance duration used for blinking.
    pub alliance_duration: u16,
    /// Source `word_0x32`, used by the ordinary creature peer relation.
    pub linked_entity_index: u16,
    pub word_0x36: i16,
    pub control_flags: u32,
    pub font_type_index: u8,
    /// Source word_0x2C: remaining lateral projectile-evasion steps.
    pub dodge_remaining: i16,
    pub render_yaw: i16,
    pub render_pitch: i16,
    pub render_roll: i16,
    pub render_fov: i16,
    pub movement_blocked: bool,
}

/// One of the sixteen action-232 body rows copied from a Dragon root by
/// `sub_4B240`. These are real numeric source-arena occupants, not a render
/// cache: their slots, links, phase bytes, RNG, life, and mana are hashed and
/// reclaimed through the shared arena.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredDragonPart {
    pub source_entity_index: u16,
    /// Immutable package record which constructed the Dragon root. The root
    /// slot may be reclaimed before every body row finishes its own kill
    /// cadence, so multipart semantic identity cannot depend on a live root.
    pub root_authored_index: u16,
    pub entity_id: u16,
    pub entity_rng: u16,
    /// Per-part source flags copied from the root before body construction.
    pub control_flags: u32,
    pub parent_entity_index: u16,
    pub previous_entity_index: u16,
    pub next_entity_index: u16,
    pub word_0x36: i16,
    /// Source damage-mailbox owner `str_0x5E.word_0x62`.
    pub pending_word_0x62: u16,
    /// Source damage-mailbox payload `str_0x5E.dword_0x5E`.
    pub pending_damage: i32,
    /// Source linked-part killer relation, distinct from the pending mailbox.
    pub word_0x24: u16,
    /// Source attacker relation `word_0x26`, copied into the Dragon root
    /// when this segment becomes the first lower-life child.
    pub word_0x26: u16,
    pub model: u8,
    pub action: u8,
    pub source_byte_3e: u8,
    pub source_byte_39: u8,
    pub max_life: i32,
    pub life: i32,
    pub mana: i32,
    pub subspell_index: u16,
    pub particle_index: u16,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub fov: i16,
    pub render_yaw: i16,
    pub render_pitch: i16,
    pub render_roll: i16,
    pub render_fov: i16,
    pub position: Position,
    pub drawing_enabled: bool,
    pub active: bool,
}
