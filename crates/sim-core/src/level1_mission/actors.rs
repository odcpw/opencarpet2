//! NightSpire authored actor construction and slot dispatch.

use crate::campaign::source_record::SourceEntityView;
use crate::world::settlement::SettlementEffect;

use super::actor_motion::move_multipart_head;
use super::ambient::Level1AmbientEntity;
use super::archers::{
    enter_archer_attack_pose, step_archer_attack, step_archer_linked, step_archer_roam,
};
use super::events::Level1MissionEvent;
use super::fireflies::{
    step_firefly_attack, step_firefly_linked, step_firefly_roam, step_firefly_stage_patrol,
};
use super::multipart::{step_multipart_attack, step_multipart_linked, step_multipart_roam};
use super::projectiles::Level1Projectile;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::source_views::source_view;
use crate::campaign::source_rng::GlobalRngSite;
use super::{
    LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE, LEVEL1_SOURCE_DYNAMIC_LIGHTS_ENABLED, Level1MissionState,
    mark_water_splash_action05_first_update, next_rng16,
};
use crate::campaign::mc2_rules::archer::{
    ARCHER_ACTION, ARCHER_BASE_TMAP, ARCHER_COLLISION_HALF_HEIGHT, ARCHER_COLLISION_HALF_WIDTH,
    ARCHER_COLLISION_VERTICAL_OFFSET, ARCHER_LIFE, ARCHER_LOGICAL_HEIGHT, ARCHER_MIN_SPEED,
    ARCHER_RENDER_INDEX, ARCHER_RENDER_MODE,
};
use crate::campaign::mc2_rules::effects::{
    AUTHORED_FIRE_ANIMATION_LIMIT, AUTHORED_FIRE_PARTICLE_PITCH, AUTHORED_FIRE_PARTICLE_YAW,
    AUTHORED_FIRE_RENDER_INDEX, GROUND_FIRE_DAMAGE, GROUND_FIRE_DYNAMIC_LIGHT_KIND,
    GROUND_FIRE_DYNAMIC_LIGHT_RADIUS, GROUND_FIRE_MODEL,
    SOURCE_DYNAMIC_LIGHT_FLAG, WATER_SPLASH_MODEL, WATER_SPLASH_SOUND,
};
use crate::campaign::mc2_rules::exit::{
    EXIT_TARGET_BASE_TMAP, EXIT_TARGET_COLLISION_HALF_HEIGHT, EXIT_TARGET_COLLISION_HALF_WIDTH,
    EXIT_TARGET_COLLISION_VERTICAL_OFFSET, EXIT_TARGET_LOGICAL_HEIGHT, EXIT_TARGET_RENDER_INDEX,
    EXIT_TARGET_RENDER_MODE,
};
use crate::campaign::mc2_rules::firefly::{
    FIREFLY_ATTACK_ACTION, FIREFLY_BASE_TMAP, FIREFLY_KILL_ACTION, FIREFLY_LINKED_ACTION,
    FIREFLY_LOGICAL_HEIGHT, FIREFLY_PRE_KILL_ACTION, FIREFLY_RENDER_INDEX, FIREFLY_RENDER_MODE,
    FIREFLY_ROAM_ACTION, FIREFLY_STAGE_ACTION,
};
use crate::campaign::mc2_rules::multipart::{
    MULTIPART_ATTACK_ACTION, MULTIPART_ATTACK_SOUND, MULTIPART_HEAD_BASE_TMAP,
    MULTIPART_HEAD_COLLISION_HALF_HEIGHT, MULTIPART_HEAD_COLLISION_HALF_WIDTH,
    MULTIPART_HEAD_COLLISION_VERTICAL_OFFSET, MULTIPART_HEAD_LOGICAL_HEIGHT, MULTIPART_HEAD_MANA,
    MULTIPART_HEAD_RENDER_INDEX, MULTIPART_HEAD_RENDER_MODE, MULTIPART_KILL_ACTION,
    MULTIPART_LINKED_ACTION, MULTIPART_MAX_SPEED, MULTIPART_MIN_SPEED, MULTIPART_PRE_KILL_ACTION,
    MULTIPART_ROAM_ACTION, MULTIPART_STAGE_ACTION, MULTIPART_UNSUPPORTED_ACTION,
};
use crate::campaign::mc2_rules::pickups::{
    EXPERIENCE_SCROLL_BASE_TMAP, EXPERIENCE_SCROLL_COLLISION_HALF_HEIGHT,
    EXPERIENCE_SCROLL_COLLISION_HALF_WIDTH, EXPERIENCE_SCROLL_COLLISION_VERTICAL_OFFSET,
    EXPERIENCE_SCROLL_LOGICAL_HEIGHT, EXPERIENCE_SCROLL_RENDER_INDEX,
    EXPERIENCE_SCROLL_RENDER_MODE, SPELL_JAR_BASE_TMAP, SPELL_JAR_LOGICAL_HEIGHT,
    SPELL_JAR_RENDER_INDEX, SPELL_JAR_RENDER_MODE, SPELL_PICKUP_CLASS,
};
use crate::campaign::mc2_rules::scenery::{
    CHECKPOINT_SMOKE_FIRST_RENDER_INDEX, CHECKPOINT_SMOKE_LIFE, CHECKPOINT_SMOKE_MODEL,
    STONE_BASE_TMAP, STONE_COLLISION_HALF_HEIGHT, STONE_COLLISION_HALF_WIDTH,
    STONE_COLLISION_VERTICAL_OFFSET, STONE_LOGICAL_HEIGHT, STONE_RENDER_INDEX, STONE_RENDER_MODE,
    TREE_BASE_TMAP_A, TREE_COLLISION_HALF_HEIGHT, TREE_COLLISION_HALF_WIDTH,
    TREE_COLLISION_VERTICAL_OFFSET, TREE_DEAD_ACTION, TREE_DEAD_BASE_TMAP_A, TREE_DEAD_BASE_TMAP_B,
    TREE_DEAD_RENDER_INDEX_A, TREE_DEAD_RENDER_INDEX_B, TREE_DYING_ACTION, TREE_LIVE_ACTION,
    TREE_LOGICAL_HEIGHT, TREE_RENDER_INDEX_A, TREE_RENDER_MODE,
};
use crate::campaign::source_record::{
    SOURCE_DISABLED_FLAG, SourceSlot, resolved_mana_owner_entity_index,
};
use crate::combat::actors::{
    awards_creature_kill, consume_damage, inherit_killer, inherit_linked_life,
};
use crate::house::{
    HOUSE_CLASS, HOUSE_MODEL, HOUSE_TERRAIN_TO_LIVE_ACTION,
    HouseState, HouseStepEvent,
};
use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
use crate::mission_content::authored_feature::AuthoredFeature;
use crate::native_world::creatures::settlements::DynamicResidentState;
use crate::spells::castle::source::{CASTLE_SPELL_FAMILY, CastlePlacementBlocker};
use crate::spells::fireball::FireballImpact;
use crate::spells::possession::{
    POSSESSED_BUILDING_BASE_TMAP, POSSESSED_BUILDING_LOGICAL_HEIGHT,
    POSSESSED_BUILDING_RENDER_INDEX, POSSESSED_BUILDING_RENDER_MODE,
};
use crate::{FlightState, FlightWorld, Position, SourceAudioCallTag, mark_source_audio_call};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Level1ActorKind {
    Archer = 1,
    Firefly = 2,
    CastleSpellJar = 3,
    SpeedSpellJar = 4,
    ExitTarget = 5,
    ExitSwitch = 6,
    MultipartHead = 7,
    ExperienceScroll = 8,
    Tree = 9,
    Stone = 10,
    CheckpointSmokeEmitter = 11,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1Actor {
    pub authored_index: u16,
    /// Narrow projected source-pool slot; zero before activation. This becomes
    /// exact only after allocation-only tracking covers every authored record
    /// in the activated group, including switches, trees, and other actors.
    pub source_entity_index: u16,
    pub kind: Level1ActorKind,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub activation_group: i16,
    pub owner_id: i16,
    pub position: Position,
    pub max_life: i32,
    pub life: i32,
    pub pending_damage: i32,
    pub pending_attacker: u16,
    pub entity_rng: u16,
    pub yaw: i16,
    pub desired_heading: i16,
    pub min_speed: i16,
    pub actual_speed: i16,
    pub max_speed: i16,
    pub target_entity_index: u16,
    pub linked_entity_index: u16,
    pub multipart_first_segment_index: u16,
    pub movement_blocked: bool,
    pub stage_var_1: i8,
    pub stage_var_2: i8,
    pub attack_substate: u8,
    pub state_value: i32,
    pub phase: u8,
    pub state_timer: i16,
    pub animation_frame: i8,
    pub collision_half_width: i16,
    pub collision_vertical_offset: i16,
    pub collision_half_height: i16,
    pub render_parameter_index: Option<u16>,
    pub base_tmap: Option<u16>,
    pub render_mode: Option<u8>,
    pub logical_height: Option<u16>,
    pub active: bool,
    pub collected: bool,
    pub visible: bool,
}

pub(super) fn is_collected_castle_holder(actor: &Level1Actor) -> bool {
    actor.kind == Level1ActorKind::CastleSpellJar
        && actor.class == SPELL_PICKUP_CLASS
        && actor.model == CASTLE_SPELL_FAMILY
        && actor.collected
}

pub(super) fn select_collected_spell_hand(
    fire: &mut crate::SpellFireContext,
    holder_index: u16,
    hand_override: u8,
) {
    match hand_override {
        2 => {
            fire.left_holder_index = holder_index;
            fire.left_subspell_index = 0;
        }
        nonzero if nonzero != 0 => {
            fire.right_holder_index = holder_index;
            fire.right_subspell_index = 0;
        }
        // Source `word_0x4A == 0`: choose left when it is empty or right is
        // occupied; otherwise choose right.
        _ if fire.left_holder_index == 0 || fire.right_holder_index != 0 => {
            fire.left_holder_index = holder_index;
            fire.left_subspell_index = 0;
        }
        _ => {
            fire.right_holder_index = holder_index;
            fire.right_subspell_index = 0;
        }
    }
}

/// One source-arena-owned body node created immediately by the model-3
/// constructor. Unlike authored actors, body nodes have no authored row and
/// are therefore keyed by their source slot in the native/Unity bridge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1MultipartSegment {
    pub source_entity_index: u16,
    pub head_authored_index: u16,
    pub head_source_entity_index: u16,
    pub predecessor_source_entity_index: u16,
    pub successor_source_entity_index: u16,
    pub ordinal: u8,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub owner_id: i16,
    pub position: Position,
    pub life: i32,
    pub pending_damage: i32,
    pub pending_attacker: u16,
    pub yaw: i16,
    pub pitch: i16,
    pub phase: u8,
    pub trailing_distance: i16,
    pub collision_half_width: i16,
    pub collision_half_height: i16,
    pub render_parameter_index: u16,
    pub base_tmap: u16,
    pub render_mode: u8,
    pub logical_height: u16,
    pub active: bool,
    pub visible: bool,
}

impl Level1Actor {
    #[must_use]
    pub const fn alive(self) -> bool {
        self.active && !self.collected && self.life >= 0
    }
}

/// Mutable projection of the mailbox consumed by `AddHouse0A_2D_38330`.
///
/// The reset building remains the collision target.  Once action 12 writes
/// its caster into the mailbox, the building consumes it on the same source
/// turn and switches to particle parameter 177 / TMAP 96 plus player colour.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1PossessedBuilding {
    pub entity_index: u16,
    pub position: Position,
    pub owner_entity_index: u16,
    pub player_color_index: u8,
    pub render_parameter_index: u16,
    pub base_tmap: u16,
    pub render_mode: u8,
    pub logical_height: u16,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1SpeedTrail {
    pub id: u32,
    pub source_entity_index: u16,
    pub position: Position,
    pub owner_entity_index: u16,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub life: i16,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Level1BuildingMailbox {
    pub(super) target_entity_index: u16,
    pub(super) owner_entity_index: u16,
    pub(super) payload: u16,
}

pub(super) fn actor_from_feature<W: FlightWorld>(
    feature: AuthoredFeature,
    kind: Level1ActorKind,
    class: u8,
    model: u8,
    action: u8,
    life: i32,
    world: &W,
) -> Level1Actor {
    let mut position = feature.world_position(0);
    position.z = world.ground_height(position);
    let (render_parameter_index, base_tmap, render_mode, logical_height) = match kind {
        Level1ActorKind::Archer => (
            Some(ARCHER_RENDER_INDEX),
            Some(ARCHER_BASE_TMAP),
            Some(ARCHER_RENDER_MODE),
            Some(ARCHER_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::Firefly => (
            Some(FIREFLY_RENDER_INDEX),
            Some(FIREFLY_BASE_TMAP),
            Some(FIREFLY_RENDER_MODE),
            Some(FIREFLY_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => (
            Some(SPELL_JAR_RENDER_INDEX),
            Some(SPELL_JAR_BASE_TMAP),
            Some(SPELL_JAR_RENDER_MODE),
            Some(SPELL_JAR_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::ExitTarget => (
            Some(EXIT_TARGET_RENDER_INDEX),
            Some(EXIT_TARGET_BASE_TMAP),
            Some(EXIT_TARGET_RENDER_MODE),
            Some(EXIT_TARGET_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::ExitSwitch => (None, None, None, None),
        Level1ActorKind::MultipartHead => (
            Some(MULTIPART_HEAD_RENDER_INDEX),
            Some(MULTIPART_HEAD_BASE_TMAP),
            Some(MULTIPART_HEAD_RENDER_MODE),
            Some(MULTIPART_HEAD_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::ExperienceScroll => (
            Some(EXPERIENCE_SCROLL_RENDER_INDEX),
            Some(EXPERIENCE_SCROLL_BASE_TMAP),
            Some(EXPERIENCE_SCROLL_RENDER_MODE),
            Some(EXPERIENCE_SCROLL_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::Tree => (
            Some(TREE_RENDER_INDEX_A),
            Some(TREE_BASE_TMAP_A),
            Some(TREE_RENDER_MODE),
            Some(TREE_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::Stone => (
            Some(STONE_RENDER_INDEX),
            Some(STONE_BASE_TMAP),
            Some(STONE_RENDER_MODE),
            Some(STONE_LOGICAL_HEIGHT),
        ),
        Level1ActorKind::CheckpointSmokeEmitter => (None, None, None, None),
    };
    Level1Actor {
        authored_index: feature.index,
        source_entity_index: 0,
        kind,
        class,
        model,
        action,
        activation_group: feature.activation_group,
        owner_id: feature.stage_tag,
        position,
        max_life: life,
        life,
        pending_damage: 0,
        pending_attacker: 0,
        entity_rng: 0,
        // Source RNG initialization is applied at activation, when the source
        // entity-pool slot and current global RNG are both known.
        yaw: 0,
        desired_heading: 0,
        min_speed: match kind {
            Level1ActorKind::Archer => ARCHER_MIN_SPEED,
            Level1ActorKind::Firefly => FIREFLY_CLASS_PROPERTIES.minimum_speed,
            Level1ActorKind::MultipartHead => MULTIPART_MIN_SPEED,
            Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => 0,
            Level1ActorKind::ExitTarget
            | Level1ActorKind::ExitSwitch
            | Level1ActorKind::ExperienceScroll
            | Level1ActorKind::Tree
            | Level1ActorKind::Stone
            | Level1ActorKind::CheckpointSmokeEmitter => 0,
        },
        actual_speed: 0,
        max_speed: match kind {
            Level1ActorKind::Firefly => FIREFLY_CLASS_PROPERTIES.maximum_speed,
            Level1ActorKind::MultipartHead => MULTIPART_MAX_SPEED,
            _ => 0,
        },
        target_entity_index: 0,
        linked_entity_index: 0,
        multipart_first_segment_index: 0,
        movement_blocked: false,
        stage_var_1: if kind == Level1ActorKind::Firefly {
            8
        } else {
            0
        },
        stage_var_2: if kind == Level1ActorKind::Firefly {
            1
        } else {
            0
        },
        attack_substate: 0,
        state_value: 0,
        phase: 0,
        state_timer: 0,
        animation_frame: 0,
        collision_half_width: match kind {
            Level1ActorKind::Archer => ARCHER_COLLISION_HALF_WIDTH,
            Level1ActorKind::Firefly => crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.shift_x,
            Level1ActorKind::MultipartHead => MULTIPART_HEAD_COLLISION_HALF_WIDTH,
            Level1ActorKind::ExperienceScroll => EXPERIENCE_SCROLL_COLLISION_HALF_WIDTH,
            Level1ActorKind::Tree => TREE_COLLISION_HALF_WIDTH,
            Level1ActorKind::Stone => STONE_COLLISION_HALF_WIDTH,
            Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => 768,
            Level1ActorKind::ExitTarget => EXIT_TARGET_COLLISION_HALF_WIDTH,
            Level1ActorKind::CheckpointSmokeEmitter => 0,
            Level1ActorKind::ExitSwitch => {
                i16::try_from(feature.word_10 << 8).expect("switch extent fits i16")
            }
        },
        collision_vertical_offset: match kind {
            Level1ActorKind::Archer => ARCHER_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::Firefly => 100,
            Level1ActorKind::MultipartHead => MULTIPART_HEAD_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::ExperienceScroll => EXPERIENCE_SCROLL_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::Tree => TREE_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::Stone => STONE_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => 75,
            Level1ActorKind::ExitTarget => EXIT_TARGET_COLLISION_VERTICAL_OFFSET,
            Level1ActorKind::ExitSwitch | Level1ActorKind::CheckpointSmokeEmitter => 0,
        },
        collision_half_height: match kind {
            Level1ActorKind::Archer => ARCHER_COLLISION_HALF_HEIGHT,
            Level1ActorKind::Firefly => crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.shift_y,
            Level1ActorKind::MultipartHead => MULTIPART_HEAD_COLLISION_HALF_HEIGHT,
            Level1ActorKind::ExperienceScroll => EXPERIENCE_SCROLL_COLLISION_HALF_HEIGHT,
            Level1ActorKind::Tree => TREE_COLLISION_HALF_HEIGHT,
            Level1ActorKind::Stone => STONE_COLLISION_HALF_HEIGHT,
            Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => 1_280,
            Level1ActorKind::ExitTarget => EXIT_TARGET_COLLISION_HALF_HEIGHT,
            Level1ActorKind::ExitSwitch | Level1ActorKind::CheckpointSmokeEmitter => 0,
        },
        render_parameter_index,
        base_tmap,
        render_mode,
        logical_height,
        active: false,
        collected: false,
        visible: !matches!(
            kind,
            Level1ActorKind::ExitTarget
                | Level1ActorKind::ExitSwitch
                | Level1ActorKind::CheckpointSmokeEmitter
        ),
    }
}

impl Level1MissionState {
    #[must_use]
    pub fn actors(&self) -> &[Level1Actor] {
        &self.actors
    }

    #[must_use]
    pub fn authored_houses(&self) -> impl Iterator<Item = &HouseState> {
        self.authored_houses.iter().filter_map(Option::as_ref)
    }

    #[must_use]
    pub fn ambient_entities(&self) -> impl Iterator<Item = &Level1AmbientEntity> {
        self.ambient_entities.iter().filter_map(Option::as_ref)
    }

    #[must_use]
    pub fn dynamic_residents(&self) -> impl Iterator<Item = &DynamicResidentState> {
        self.dynamic_residents.iter().filter_map(Option::as_ref)
    }

    #[must_use]
    pub fn multipart_segments(&self) -> &[Level1MultipartSegment] {
        &self.multipart_segments
    }

    pub(super) fn step_authored_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
        authored_index: u16,
        source_effects: &mut Vec<SettlementEffect>,
    ) {
        if self
            .actors
            .iter()
            .any(|actor| actor.authored_index == authored_index)
        {
            self.step_actor_slot(world, player, source_views, source_slot);
            return;
        }

        let slot_index = usize::from(source_slot);
        if let Some(mut house) = self.authored_houses[slot_index].take() {
            let events = house.step_source_action(world);
            // Authored construction uses the same terrain consumer as reset
            // buildings. Do not discard its passes after advancing the timer.
            source_effects.extend(
                events
                    .iter()
                    .copied()
                    .filter(|event| {
                        matches!(
                            event,
                            HouseStepEvent::ConstructionPass { .. }
                                | HouseStepEvent::ConstructionCompleted { .. }
                        )
                    })
                    .map(SettlementEffect::HouseLifecycle),
            );
            let remove = events
                .iter()
                .any(|event| matches!(event, HouseStepEvent::RemoveFootprint { .. }));
            if let Some(building) = self
                .possessed_buildings
                .iter_mut()
                .find(|building| building.entity_index == source_slot)
            {
                building.position = house.position;
                building.owner_entity_index = house.owner_entity_index;
                building.active = house.active && !remove;
            }
            if remove || !house.active {
                self.reclaim_authored_slot_immediately(authored_index, source_slot, house.position);
            } else {
                self.sync_authored_map_entity(source_slot, house.position, true);
                self.authored_houses[slot_index] = Some(house);
            }
            return;
        }

        if let Some(mut fire) = self.ambient_entities[slot_index].take()
            && (fire.model, fire.action) == (1, 1)
        {
            let reclaim = self.step_ambient_fire(&mut fire);
            fire.phase = fire.phase.wrapping_add(1);
            if self.arena.pool.occupant(source_slot)
                != Some(SourceOccupant::Authored(authored_index))
            {
                self.release_replaced_authored_allocation(authored_index, source_slot);
            } else if reclaim {
                fire.active = false;
                self.reclaim_authored_slot_immediately(authored_index, source_slot, fire.position);
            } else {
                self.sync_authored_map_entity(source_slot, fire.position, fire.visible());
                self.ambient_entities[slot_index] = Some(fire);
            }
            return;
        }

        let Some(impact_index) = self.impacts.iter().position(|impact| {
            impact.source_entity_index == source_slot
                && impact.id == (0x8000_0000 | u32::from(authored_index))
        }) else {
            return;
        };
        let mut impact = self.impacts[impact_index];
        let before = impact.life_ticks;
        impact.life_ticks = impact.life_ticks.wrapping_sub(1);
        if before < 0 {
            impact.active = false;
        } else {
            // `sub_585A0` advances the bounded particle animation before
            // action 5 latches and emits sound 27 on its first live update.
            if impact.animation_frame < 11 {
                impact.animation_frame = impact.animation_frame.wrapping_add(1);
            }
            if !impact.damage_submitted {
                impact.damage_submitted = true;
                mark_water_splash_action05_first_update();
                self.events.push(Level1MissionEvent::WaterSplashed {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::WaterSplashFirstUpdate,
                    projectile_id: 0,
                    splash_id: impact.id,
                    position: impact.position,
                    sound_id: WATER_SPLASH_SOUND,
                });
            }
        }
        self.impacts[impact_index] = impact;
        if impact.active {
            self.sync_authored_map_entity(source_slot, impact.position, true);
        } else {
            self.reclaim_authored_slot_immediately(authored_index, source_slot, impact.position);
        }
    }

    pub(super) fn step_actor_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
    ) {
        let mut spawned_arrows = Vec::new();
        let mut spawned_firefly_fireballs = Vec::new();
        let mut checkpoint_smoke_spawns = Vec::new();
        let mut ground_fire_spawns = Vec::new();
        let mut player_contact_damage = None;
        let mut killed_allocations = Vec::new();
        let mut disabled_scenery_allocations = Vec::new();
        let mut multipart_pre_kill_heads = Vec::new();
        let mut actor_views = self.actors.clone();
        let targeting_lists = self.arena.targeting.clone();
        let mut dispatch_order = (0..self.actors.len()).collect::<Vec<_>>();
        dispatch_order.retain(|index| self.actors[*index].source_entity_index == source_slot);
        dispatch_order.sort_by_key(|index| {
            let actor = self.actors[*index];
            if actor.active && actor.source_entity_index != 0 {
                actor.source_entity_index
            } else {
                u16::MAX
            }
        });
        for actor_index in dispatch_order {
            if self.actors[actor_index].action == 35
                && self.actors[actor_index].linked_entity_index == 0
            {
                let actor = &mut self.actors[actor_index];
                actor.action = ARCHER_ACTION;
                actor.phase = actor.phase.wrapping_add(1);
                actor_views[actor_index] = *actor;
                continue;
            }

            let linked_damage = {
                let actor = self.actors[actor_index];
                (actor.action == 35
                    && actor.linked_entity_index != 0
                    && actor.pending_attacker != 0)
                    .then_some((
                        actor.linked_entity_index,
                        actor.pending_attacker,
                        actor.class,
                        actor.model,
                    ))
            };
            if let Some((peer_slot, attacker, class, model)) = linked_damage
                && let Some(peer_index) = self.actors.iter().position(|candidate| {
                    candidate.source_entity_index == peer_slot
                        && candidate.active
                        && candidate.life >= 0
                        && candidate.class == class
                        && candidate.model == model
                })
            {
                let peer = &mut self.actors[peer_index];
                peer.target_entity_index = attacker;
                peer.linked_entity_index = 0;
                peer.action = 34;
                actor_views[peer_index] = *peer;
            }

            let actor = &mut self.actors[actor_index];
            if actor.active && actor.kind == Level1ActorKind::CheckpointSmokeEmitter {
                // `AddParticleSmoke0A_3D_32420`: the parent lives invisibly
                // for its constructor-selected lifetime and attempts one
                // model-13 particle allocation per source dispatch.
                let old_life = actor.life;
                actor.life = actor.life.wrapping_sub(1);
                if old_life < 0 {
                    actor.active = false;
                    disabled_scenery_allocations
                        .push((actor.authored_index, actor.source_entity_index));
                } else {
                    let mut position = actor.position;
                    actor.entity_rng = next_rng16(actor.entity_rng);
                    position.x = position.x.wrapping_add(actor.entity_rng % 0x00a0);
                    actor.entity_rng = next_rng16(actor.entity_rng);
                    // remc2's horizontal axes are x/z; Rust exposes them as
                    // x/y while `Position::z` is source altitude.
                    position.y = position.y.wrapping_add(actor.entity_rng % 0x00a0);
                    checkpoint_smoke_spawns.push((
                        actor_index,
                        actor.source_entity_index,
                        position,
                        actor.actual_speed,
                    ));
                }
                actor_views[actor_index] = *actor;
                continue;
            }
            if actor.active && actor.kind == Level1ActorKind::Tree {
                if actor.action == TREE_LIVE_ACTION && actor.pending_attacker != 0 {
                    let damage = actor.pending_damage;
                    let attacker = actor.pending_attacker;
                    actor.life = actor.life.wrapping_sub(damage);
                    self.events.push(Level1MissionEvent::ActorDamaged {
                        authored_index: actor.authored_index,
                        attacker_entity_index: attacker,
                        damage,
                        life: actor.life,
                    });
                    if actor.life < 0 {
                        let mut fire_position = actor.position;
                        // `NewAdd0A06_4E5F0` links the new row at the source
                        // position, then replaces its cached altitude with the
                        // current terrain height. `AddTree02_00_64E20` lowers
                        // that constructor result, not the tree's stale Z.
                        fire_position.z = world.ground_height(actor.position);
                        fire_position.z = if fire_position.z <= 128 {
                            0
                        } else {
                            fire_position.z.wrapping_sub(128)
                        };
                        let vertical_offset =
                            i16::try_from(i32::from(actor.collision_half_height) * 3 / 4)
                                .expect("three quarters of tree height fits i16");
                        ground_fire_spawns.push((
                            actor_index,
                            actor.source_entity_index,
                            attacker,
                            fire_position,
                            vertical_offset,
                        ));
                    }
                    actor.pending_attacker = 0;
                } else if actor.action == TREE_DYING_ACTION {
                    actor.life = actor.life.saturating_sub(1);
                    if actor.life < crate::campaign::mc2_rules::scenery::TREE_STUMP_LIFE_THRESHOLD {
                        actor.action = TREE_DEAD_ACTION;
                        if actor.render_parameter_index == Some(TREE_RENDER_INDEX_A) {
                            actor.render_parameter_index = Some(TREE_DEAD_RENDER_INDEX_A);
                            actor.base_tmap = Some(TREE_DEAD_BASE_TMAP_A);
                        } else {
                            actor.render_parameter_index = Some(TREE_DEAD_RENDER_INDEX_B);
                            actor.base_tmap = Some(TREE_DEAD_BASE_TMAP_B);
                        }
                    }
                }
                actor.position.z = world.ground_height(actor.position);
                if world.material_mask(actor.position) == 1 {
                    actor.active = false;
                    actor.visible = false;
                    disabled_scenery_allocations
                        .push((actor.authored_index, actor.source_entity_index));
                }
                actor.phase = actor.phase.wrapping_add(1);
                actor_views[actor_index] = *actor;
                continue;
            }
            if actor.active && actor.kind == Level1ActorKind::Stone {
                // `AddStatue02_01_65040` has no rising or interpolation
                // branch: it marks the entity for drawing and snaps it to
                // the current terrain altitude every source dispatch.
                actor.position.z = world.ground_height(actor.position);
                actor.phase = actor.phase.wrapping_add(1);
                actor_views[actor_index] = *actor;
                continue;
            }
            if !actor.active
                || !matches!(
                    actor.kind,
                    Level1ActorKind::Archer
                        | Level1ActorKind::Firefly
                        | Level1ActorKind::MultipartHead
                )
            {
                continue;
            }

            if actor.kind == Level1ActorKind::MultipartHead {
                // remc2's model-3 handlers consume the head mailbox first,
                // then walk the linked body in source order and stop at the
                // first child whose life is lower than the updated head.
                // A surviving hit selects base action 24 + 2.
                let relations = &mut self.arena.house_links[usize::from(source_slot)];
                let mut hit_attacker = None;
                if let Some(hit) = consume_damage(
                    &mut actor.life,
                    &mut actor.pending_damage,
                    &mut actor.pending_attacker,
                    &mut relations[1],
                ) {
                    hit_attacker = Some(hit.attacker);
                    self.events.push(Level1MissionEvent::ActorDamaged {
                        authored_index: actor.authored_index,
                        attacker_entity_index: hit.attacker,
                        damage: hit.damage,
                        life: actor.life,
                    });
                }
                let head_authored_index = actor.authored_index;
                let head_life = actor.life;
                if let Some(child) = self.multipart_segments.iter().find(|segment| {
                    segment.head_authored_index == head_authored_index
                        && segment.active
                        && segment.life < head_life
                }) {
                    let child_attacker =
                        self.arena.house_links[usize::from(child.source_entity_index)][1];
                    let relations = &mut self.arena.house_links[usize::from(source_slot)];
                    if inherit_linked_life(
                        &mut actor.life,
                        &mut relations[1],
                        child.life,
                        child_attacker,
                    ) {
                        hit_attacker = Some(child_attacker);
                    }
                }
                if let Some(attacker) = hit_attacker {
                    actor.linked_entity_index = 0;
                    if actor.life < 0 {
                        self.arena.house_links[usize::from(source_slot)][0] = attacker;
                        actor.action = MULTIPART_PRE_KILL_ACTION;
                    } else {
                        actor.target_entity_index = attacker;
                        actor.action = MULTIPART_ATTACK_ACTION;
                    }
                    actor.pending_attacker = 0;
                    actor.phase = actor.phase.wrapping_add(1);
                    actor_views[actor_index] = *actor;
                    continue;
                }
            }

            let _ = actor;
            if self.actors[actor_index].pending_attacker != 0 {
                let hit_actor = self.actors[actor_index];
                let damage = hit_actor.pending_damage;
                let attacker = hit_actor.pending_attacker;
                let prior_action = hit_actor.action;
                let linked_peer_index = (hit_actor.kind == Level1ActorKind::Firefly
                    && prior_action == FIREFLY_LINKED_ACTION
                    && hit_actor.linked_entity_index != 0)
                    .then(|| {
                        actor_views.iter().position(|peer| {
                            peer.source_entity_index == hit_actor.linked_entity_index
                                && peer.active
                                && peer.life >= 0
                                && peer.class == hit_actor.class
                                && peer.model == hit_actor.model
                        })
                    })
                    .flatten();
                let stage_attacker_matches_family = source_view(source_views, attacker)
                    .is_some_and(|attacker_view| {
                        (attacker_view.class, attacker_view.model)
                            == (hit_actor.class, hit_actor.model)
                    });
                let actor = &mut self.actors[actor_index];
                consume_damage(
                    &mut actor.life,
                    &mut actor.pending_damage,
                    &mut actor.pending_attacker,
                    &mut self.arena.house_links[usize::from(source_slot)][1],
                );
                let life = actor.life;
                self.events.push(Level1MissionEvent::ActorDamaged {
                    authored_index: actor.authored_index,
                    attacker_entity_index: attacker,
                    damage,
                    life,
                });
                if life < 0 {
                    self.arena.house_links[usize::from(source_slot)][0] = attacker;
                    actor.linked_entity_index = 0;
                    actor.action = match actor.kind {
                        Level1ActorKind::Archer => 36,
                        Level1ActorKind::Firefly => FIREFLY_PRE_KILL_ACTION,
                        Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => {
                            unreachable!("spell jars were filtered above")
                        }
                        Level1ActorKind::ExitTarget | Level1ActorKind::ExitSwitch => {
                            unreachable!("exit actors were filtered above")
                        }
                        Level1ActorKind::MultipartHead => MULTIPART_PRE_KILL_ACTION,
                        Level1ActorKind::ExperienceScroll => {
                            unreachable!("experience scroll was filtered above")
                        }
                        Level1ActorKind::Tree
                        | Level1ActorKind::Stone
                        | Level1ActorKind::CheckpointSmokeEmitter => {
                            unreachable!("scenery actors were filtered above")
                        }
                    };
                } else if actor.kind == Level1ActorKind::Archer && attacker == player.entity_index {
                    actor.target_entity_index = player.entity_index;
                    actor.linked_entity_index = 0;
                    actor.action = 34;
                    enter_archer_attack_pose(actor);
                } else if actor.kind == Level1ActorKind::Firefly
                    && attacker != 0
                    && !(prior_action == FIREFLY_STAGE_ACTION && stage_attacker_matches_family)
                {
                    let _ = actor;
                    if prior_action == FIREFLY_LINKED_ACTION
                        && let Some(peer_index) = linked_peer_index
                    {
                        // The action-155 wrapper alerts its valid same-family
                        // peer before it rewrites the struck Firefly.
                        let peer = &mut self.actors[peer_index];
                        peer.target_entity_index = attacker;
                        peer.linked_entity_index = 0;
                        peer.action = FIREFLY_ATTACK_ACTION;
                        actor_views[peer_index] = *peer;
                    }
                    let actor = &mut self.actors[actor_index];
                    actor.target_entity_index = attacker;
                    actor.linked_entity_index = 0;
                    actor.stage_var_2 = 10;
                    actor.action = FIREFLY_ATTACK_ACTION;
                    // HitFirebug_25610 is the already-attacking hit handler
                    // and resumes at charge substate 7. Roam/linked and a
                    // stage hit from a different family enter at substate 0.
                    actor.attack_substate = if prior_action == FIREFLY_ATTACK_ACTION {
                        7
                    } else {
                        0
                    };
                }
                let actor = &mut self.actors[actor_index];
                actor.pending_attacker = 0;
                // The action that consumed the mailbox completes here. A
                // newly selected attack or pre-kill action is dispatched on
                // this source slot's following update.
                actor.phase = actor.phase.wrapping_add(1);
                actor_views[actor_index] = *actor;
                continue;
            }

            let actor = &mut self.actors[actor_index];
            let pre_kill_action = match actor.kind {
                Level1ActorKind::Archer => 36,
                Level1ActorKind::Firefly => FIREFLY_PRE_KILL_ACTION,
                Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => {
                    unreachable!("spell jars were filtered above")
                }
                Level1ActorKind::ExitTarget | Level1ActorKind::ExitSwitch => {
                    unreachable!("exit actors were filtered above")
                }
                Level1ActorKind::MultipartHead => MULTIPART_PRE_KILL_ACTION,
                Level1ActorKind::ExperienceScroll => {
                    unreachable!("experience scroll was filtered above")
                }
                Level1ActorKind::Tree
                | Level1ActorKind::Stone
                | Level1ActorKind::CheckpointSmokeEmitter => {
                    unreachable!("scenery actors were filtered above")
                }
            };
            let final_kill_action = pre_kill_action + 1;
            if actor.life < 0 && actor.action < pre_kill_action {
                actor.action = pre_kill_action;
            } else if actor.action == pre_kill_action {
                actor.action = final_kill_action;
                if actor.kind == Level1ActorKind::MultipartHead {
                    multipart_pre_kill_heads.push(actor.authored_index);
                }
                let root_killer = &mut self.arena.house_links[usize::from(source_slot)][0];
                // The full linked walk below resolves the root's killer before
                // credit. Ordinary single actors already own the final killer.
                if actor.kind != Level1ActorKind::MultipartHead {
                    let killer = *root_killer;
                    if self
                        .arena
                        .slots
                        .get(usize::from(killer))
                        .is_some_and(|record| {
                            record.active
                                && awards_creature_kill(
                                    actor.model,
                                    self.arena.ids[usize::from(source_slot)],
                                    self.arena.ids[usize::from(killer)],
                                    record.class,
                                    record.model,
                                )
                        })
                    {
                        let count = self.player_creature_kills.entry(killer).or_default();
                        *count = count.wrapping_add(1);
                    }
                }
            } else if actor.action == final_kill_action && actor.phase & 7 == 0 {
                actor.active = false;
                // `TransformEntityToManaSphere_36BA0(false)` advances the
                // dying entity seed before it attempts to allocate a sphere.
                // The advance survives allocation exhaustion.
                actor.entity_rng = next_rng16(actor.entity_rng);
                killed_allocations.push((
                    actor.authored_index,
                    actor.source_entity_index,
                    actor.kind,
                    actor.position,
                    actor.yaw,
                    actor.entity_rng,
                    actor.owner_id,
                ));
                self.events.push(Level1MissionEvent::ActorKilled {
                    authored_index: actor.authored_index,
                    kind: actor.kind,
                });
            } else if actor.kind == Level1ActorKind::Archer {
                match actor.action {
                    33 => step_archer_roam(
                        actor,
                        world,
                        player,
                        &actor_views,
                        source_views,
                        &targeting_lists,
                    ),
                    34 => {
                        if let Some(mut arrow) =
                            step_archer_attack(actor, world, player, self.next_effect_id)
                        {
                            if let Some(source_slot) = self
                                .arena
                                .allocate_event(
                                    SourceOccupant::ArcherArrow(arrow.id),
                                    self.global_rng,
                                    &mut self.death_bursts,
                                    &mut self.ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_dynamic_source_record(
                                    &mut self.arena.slots,
                                    source_slot,
                                    SourceOccupant::ArcherArrow(arrow.id),
                                    self.global_rng,
                                );
                                self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
                                arrow.source_entity_index = source_slot;
                                self.events.push(Level1MissionEvent::ArcherArrowSpawned {
                                    projectile_id: arrow.id,
                                    archer_authored_index: actor.authored_index,
                                });
                                spawned_arrows.push(arrow);
                            }
                        }
                    }
                    35 => step_archer_linked(actor, world, &actor_views),
                    // Actions 36/37 are handled above.
                    36 | 37 => {}
                    _ => {}
                }
            } else if actor.kind == Level1ActorKind::Firefly {
                match actor.action {
                    FIREFLY_STAGE_ACTION => {
                        step_firefly_stage_patrol(actor, world, &actor_views);
                    }
                    FIREFLY_ROAM_ACTION => {
                        step_firefly_roam(
                            actor,
                            world,
                            player,
                            &actor_views,
                            source_views,
                            &targeting_lists,
                        );
                    }
                    FIREFLY_ATTACK_ACTION => {
                        let (projectile, charge_sound, contact_damage) = step_firefly_attack(
                            actor,
                            world,
                            player,
                            &actor_views,
                            self.next_effect_id,
                        );
                        if let Some(mut projectile) = projectile {
                            if let Some(source_entity_index) = self
                                .arena
                                .allocate_event(
                                    SourceOccupant::FireflyFireball(projectile.id),
                                    self.global_rng,
                                    &mut self.death_bursts,
                                    &mut self.ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_dynamic_source_record(
                                    &mut self.arena.slots,
                                    source_entity_index,
                                    SourceOccupant::FireflyFireball(projectile.id),
                                    self.global_rng,
                                );
                                self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
                                projectile.source_entity_index = source_entity_index;
                                self.events
                                    .push(Level1MissionEvent::FireflyFireballSpawned {
                                        projectile_id: projectile.id,
                                        firefly_authored_index: actor.authored_index,
                                    });
                                spawned_firefly_fireballs.push(projectile);
                            }
                        }
                        if let Some(sound_id) = charge_sound {
                            mark_source_audio_call(SourceAudioCallTag::FireflyChargeAction154);
                            self.events.push(Level1MissionEvent::FireflyChargeSound {
                                #[cfg(test)]
                                audio_site: crate::MissionAudioSite::FireflyCharge,
                                firefly_authored_index: actor.authored_index,
                                sound_id,
                                random_state: self.global_rng,
                            });
                        }
                        if contact_damage != 0 {
                            player_contact_damage =
                                Some((contact_damage, actor.source_entity_index));
                        }
                    }
                    FIREFLY_LINKED_ACTION => {
                        step_firefly_linked(actor, world, &actor_views);
                    }
                    FIREFLY_PRE_KILL_ACTION | FIREFLY_KILL_ACTION => {}
                    _ => {}
                }
            } else if actor.kind == Level1ActorKind::MultipartHead {
                match actor.action {
                    24 => {
                        move_multipart_head(actor, world);
                    }
                    MULTIPART_ROAM_ACTION => {
                        step_multipart_roam(actor, world, player, &actor_views);
                    }
                    MULTIPART_ATTACK_ACTION => {
                        if let Some(mut projectile) = step_multipart_attack(
                            actor,
                            world,
                            player,
                            &actor_views,
                            self.next_effect_id,
                        ) {
                            if let Some(source_entity_index) = self
                                .arena
                                .allocate_event(
                                    SourceOccupant::FireflyFireball(projectile.id),
                                    self.global_rng,
                                    &mut self.death_bursts,
                                    &mut self.ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_dynamic_source_record(
                                    &mut self.arena.slots,
                                    source_entity_index,
                                    SourceOccupant::FireflyFireball(projectile.id),
                                    self.global_rng,
                                );
                                self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
                                projectile.source_entity_index = source_entity_index;
                                self.events
                                    .push(Level1MissionEvent::FireflyFireballSpawned {
                                        projectile_id: projectile.id,
                                        firefly_authored_index: actor.authored_index,
                                    });
                                mark_source_audio_call(SourceAudioCallTag::MultipartAttackAction26);
                                self.events.push(Level1MissionEvent::MissionSound {
                                    #[cfg(test)]
                                    audio_site: crate::MissionAudioSite::MultipartAttack,
                                    sound_id: MULTIPART_ATTACK_SOUND,
                                    source_entity_index: actor.source_entity_index,
                                    position: actor.position,
                                    random_state: self.global_rng,
                                });
                                spawned_firefly_fireballs.push(projectile);
                            }
                        }
                    }
                    MULTIPART_LINKED_ACTION => {
                        step_multipart_linked(actor, world, &actor_views);
                    }
                    MULTIPART_UNSUPPORTED_ACTION => {
                        // remc2 retains an address-table hole for model-3
                        // action 30. Keep it inert and observable.
                    }
                    MULTIPART_STAGE_ACTION => {
                        actor.action = MULTIPART_ROAM_ACTION;
                    }
                    MULTIPART_PRE_KILL_ACTION | MULTIPART_KILL_ACTION => {}
                    _ => {}
                }
            }
            actor.phase = actor.phase.wrapping_add(1);
            actor_views[actor_index] = *actor;
        }
        self.projectiles.extend(
            spawned_arrows
                .into_iter()
                .map(Level1Projectile::ArcherArrow),
        );
        self.projectiles.extend(
            spawned_firefly_fireballs
                .into_iter()
                .map(Level1Projectile::FireflyFireball),
        );
        for (actor_index, tree_source_slot, attacker, position, vertical_offset) in
            ground_fire_spawns
        {
            let fire_id = self.next_effect_id;
            let Some(source_entity_index) = self
                .arena
                .allocate_event(
                    SourceOccupant::GroundFire(fire_id),
                    self.global_rng,
                    &mut self.death_bursts,
                    &mut self.ambient_entities,
                )
                .map(|allocation| allocation.slot)
            else {
                continue;
            };
            let occupant = SourceOccupant::GroundFire(fire_id);
            bind_dynamic_source_record(
                &mut self.arena.slots,
                source_entity_index,
                occupant,
                self.global_rng,
            );
            self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
            let fire_rng = self.arena.slots[usize::from(source_entity_index)].entity_rng;
            let tree = &mut self.actors[actor_index];
            debug_assert_eq!(tree.source_entity_index, tree_source_slot);
            tree.entity_rng = next_rng16(tree.entity_rng);
            let life = crate::campaign::mc2_rules::effects::burning_tree_life(tree.entity_rng);
            tree.life = i32::from(life);
            tree.action = TREE_DYING_ACTION;
            self.impacts.push(FireballImpact {
                id: fire_id,
                source_entity_index,
                source_projectile_id: u32::from(tree_source_slot),
                owner_entity_index: attacker,
                // Source word 0x5A starts at zero in NewAdd0A06.
                external_target_entity_index: 0,
                model: GROUND_FIRE_MODEL,
                position,
                payload: GROUND_FIRE_DAMAGE,
                life_ticks: life,
                entity_rng: fire_rng,
                // Source word 0x2C: three quarters of the tree's fov.
                vertical_velocity: vertical_offset,
                phase: 0,
                animation_frame: 0,
                damage_submitted: false,
                active: true,
            });
            if self
                .dynamic_lighting
                .admit(
                    LEVEL1_SOURCE_DYNAMIC_LIGHTS_ENABLED,
                    LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE,
                    source_entity_index,
                    position,
                    GROUND_FIRE_DYNAMIC_LIGHT_RADIUS,
                    GROUND_FIRE_DYNAMIC_LIGHT_KIND,
                    true,
                )
                .is_some()
            {
                self.arena.slots[usize::from(source_entity_index)].control_flags |=
                    SOURCE_DYNAMIC_LIGHT_FLAG;
            }
        }
        for (parent_index, parent_source_entity_index, position, parent_speed) in
            checkpoint_smoke_spawns
        {
            // `SetParticleSmoke3B_4E9E0` advances the shared generator before
            // `NewEvent_4A050`; the advance survives allocation exhaustion.
            self.advance_global_rng(parent_source_entity_index, GlobalRngSite::CheckpointSmoke);
            let smoke_id = self.next_effect_id;
            let Some(source_entity_index) = self
                .arena
                .allocate_event(
                    SourceOccupant::CheckpointSmoke(smoke_id),
                    self.global_rng,
                    &mut self.death_bursts,
                    &mut self.ambient_entities,
                )
                .map(|allocation| allocation.slot)
            else {
                continue;
            };
            let occupant = SourceOccupant::CheckpointSmoke(smoke_id);
            bind_dynamic_source_record(
                &mut self.arena.slots,
                source_entity_index,
                occupant,
                self.global_rng,
            );
            let child_rng =
                next_rng16(self.arena.slots[usize::from(source_entity_index)].entity_rng);
            self.arena.slots[usize::from(source_entity_index)].entity_rng = child_rng;

            // The parent's third entity-RNG advance is conditional on child
            // allocation and contributes the final 0..76 speed term.
            let parent = &mut self.actors[parent_index];
            debug_assert_eq!(parent.source_entity_index, parent_source_entity_index);
            parent.entity_rng = next_rng16(parent.entity_rng);
            let actual_speed = i16::try_from(child_rng % 0x35 + 51)
                .expect("checkpoint smoke base speed fits i16")
                .wrapping_add(parent_speed)
                .wrapping_add(
                    i16::try_from(parent.entity_rng % 0x4d)
                        .expect("checkpoint smoke parent speed term fits i16"),
                );
            self.arena.slots[usize::from(parent_source_entity_index)].entity_rng =
                parent.entity_rng;

            self.impacts.push(FireballImpact {
                id: smoke_id,
                source_entity_index,
                source_projectile_id: u32::from(parent_source_entity_index),
                owner_entity_index: parent_source_entity_index,
                // Reuse this otherwise inert field as the source dword_0x10
                // phase for class-10/model-13 smoke.
                external_target_entity_index: 0,
                model: CHECKPOINT_SMOKE_MODEL,
                position,
                // Reuse payload as source maxSpeed; checkpoint smoke never
                // enters the damage path.
                payload: 30,
                life_ticks: CHECKPOINT_SMOKE_LIFE,
                entity_rng: child_rng,
                vertical_velocity: actual_speed,
                phase: 0,
                animation_frame: u8::try_from(CHECKPOINT_SMOKE_FIRST_RENDER_INDEX)
                    .expect("checkpoint render row fits u8"),
                damage_submitted: true,
                active: true,
            });
            self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        }
        for head_authored_index in multipart_pre_kill_heads {
            let head_index = self
                .actors
                .iter()
                .position(|actor| actor.authored_index == head_authored_index)
                .expect("multipart pre-kill root remains allocated");
            let head = self.actors[head_index];
            let mut killer = self.arena.house_links[usize::from(head.source_entity_index)][0];
            for segment in self.multipart_segments.iter_mut().filter(|segment| {
                segment.head_authored_index == head_authored_index && segment.active
            }) {
                segment.action = MULTIPART_KILL_ACTION;
                self.arena.slots[usize::from(segment.source_entity_index)].action =
                    MULTIPART_KILL_ACTION;
                inherit_killer(
                    &mut killer,
                    self.arena.house_links[usize::from(segment.source_entity_index)][0],
                );
            }
            self.arena.house_links[usize::from(head.source_entity_index)][0] = killer;
            if self
                .arena
                .slots
                .get(usize::from(killer))
                .is_some_and(|record| {
                    record.active
                        && awards_creature_kill(
                            head.model,
                            self.arena.ids[usize::from(head.source_entity_index)],
                            self.arena.ids[usize::from(killer)],
                            record.class,
                            record.model,
                        )
                })
            {
                let count = self.player_creature_kills.entry(killer).or_default();
                *count = count.wrapping_add(1);
            }
        }
        if let Some((damage, attacker)) = player_contact_damage {
            self.submit_player_contact_damage(damage, attacker);
        }
        for (authored_index, source_entity_index, kind, position, yaw, rng, owner_id) in
            killed_allocations
        {
            self.arena.slots[usize::from(source_entity_index)].entity_rng = rng;
            let mana = match kind {
                Level1ActorKind::Archer => ARCHER_LIFE / 2,
                Level1ActorKind::Firefly => FIREFLY_CLASS_PROPERTIES.max_life >> 1,
                Level1ActorKind::MultipartHead => MULTIPART_HEAD_MANA,
                Level1ActorKind::CastleSpellJar | Level1ActorKind::SpeedSpellJar => 0,
                Level1ActorKind::ExitTarget
                | Level1ActorKind::ExitSwitch
                | Level1ActorKind::ExperienceScroll
                | Level1ActorKind::Tree
                | Level1ActorKind::Stone
                | Level1ActorKind::CheckpointSmokeEmitter => 0,
            };
            // remc2 GetManaSphereColorIndexFromEntityId_369F0 treats the
            // source field as an entity relation, not as a player/color
            // ordinal: only a live class-3 entity owns the resulting mana.
            // Level 1 actors commonly carry relations such as slot 3, whose
            // reset entity is class 10/model 45; those deaths produce neutral
            // mana even though the relation itself is non-zero.
            let owner_entity_index = resolved_mana_owner_entity_index(&self.arena.slots, owner_id);
            self.spawn_mana_sphere_from_death(
                world,
                source_entity_index,
                position,
                yaw,
                rng,
                mana,
                owner_entity_index,
            );
            self.spawn_death_burst_from_death(source_entity_index, position);
            self.mark_allocation_pending_delete(authored_index);
        }
        for (authored_index, source_entity_index) in disabled_scenery_allocations {
            self.arena.pool.disable_slot(source_entity_index);
            self.arena.slots[usize::from(source_entity_index)].control_flags |=
                SOURCE_DISABLED_FLAG;
            self.mark_allocation_pending_delete(authored_index);
        }
    }

    /// Materialize the three authored PLAN-12 class-10 families immediately
    /// after `NewEvent_4A050` succeeds. The caller's ascending feature scan
    /// and the shared arena therefore remain the only source of allocation
    /// and constructor order.
    pub(super) fn construct_authored_group_entity(
        &mut self,
        world: Option<&dyn FlightWorld>,
        allocation_index: usize,
        source_entity_index: u16,
    ) -> bool {
        let allocation = self.authored_allocations[allocation_index];
        let seed = source_entity_index.wrapping_add(self.global_rng as u16);
        let phase = source_entity_index as u8;
        match (allocation.kind, allocation.subtype) {
            (10, 45) if (13..=32).contains(&allocation.activation_group) => {
                let house = HouseState::authored_level_one(
                    source_entity_index,
                    seed,
                    allocation.parameter_2 as u8,
                    allocation.position,
                    world,
                );
                let position = house.position;
                self.authored_houses[usize::from(source_entity_index)] = Some(house);
                self.possessed_buildings.push(Level1PossessedBuilding {
                    entity_index: source_entity_index,
                    position,
                    owner_entity_index: 0,
                    player_color_index: 0,
                    render_parameter_index: POSSESSED_BUILDING_RENDER_INDEX,
                    base_tmap: POSSESSED_BUILDING_BASE_TMAP,
                    render_mode: POSSESSED_BUILDING_RENDER_MODE,
                    logical_height: POSSESSED_BUILDING_LOGICAL_HEIGHT,
                    active: true,
                });
                self.initial_building_blockers.push(CastlePlacementBlocker {
                    source_entity_index,
                    position,
                    half_x: house.collision_half_width,
                    half_y: house.collision_half_depth,
                });
                self.arena.slots[usize::from(source_entity_index)] = SourceSlot {
                    index: source_entity_index,
                    active: true,
                    class: HOUSE_CLASS,
                    model: HOUSE_MODEL,
                    action: HOUSE_TERRAIN_TO_LIVE_ACTION,
                    phase,
                    entity_rng: seed,
                    control_flags: house.control_flags,
                };
                self.sync_authored_map_entity(source_entity_index, position, true);
                true
            }
            (10, 1) if (13..=32).contains(&allocation.activation_group) => {
                let fire = Level1AmbientEntity {
                    source_entity_index,
                    parent_entity_index: 0,
                    source_id: source_entity_index,
                    position: allocation.position,
                    max_life: 1,
                    life: 1,
                    control_flags: 0x0002_0004,
                    search_radius: 0,
                    entity_rng: seed,
                    class: 10,
                    model: 1,
                    action: 1,
                    phase,
                    yaw: AUTHORED_FIRE_PARTICLE_YAW,
                    pitch: AUTHORED_FIRE_PARTICLE_PITCH,
                    fov: AUTHORED_FIRE_PARTICLE_YAW,
                    vertical_velocity: 0,
                    actual_speed: 16,
                    max_speed: 0,
                    render_parameter_index: AUTHORED_FIRE_RENDER_INDEX,
                    animation_frame: 0,
                    animation_limit: AUTHORED_FIRE_ANIMATION_LIMIT,
                    active: true,
                    map_linked: true,
                    last_material_effect: None,
                    collision_probe_ran: false,
                };
                self.ambient_entities[usize::from(source_entity_index)] = Some(fire);
                self.arena.slots[usize::from(source_entity_index)] = SourceSlot {
                    index: source_entity_index,
                    active: true,
                    class: 10,
                    model: 1,
                    action: 1,
                    phase,
                    entity_rng: seed,
                    control_flags: fire.control_flags,
                };
                self.arena.pool.replaceable[usize::from(source_entity_index)] = true;
                self.sync_authored_map_entity(source_entity_index, fire.position, true);
                true
            }
            (10, 5) if (13..=32).contains(&allocation.activation_group) => {
                let mut position = allocation.position;
                if let Some(world) = world {
                    position.z = world.ground_height(position);
                }
                self.impacts.push(FireballImpact {
                    // Keep authored presentation identities disjoint from the
                    // ordinary monotonically allocated effect IDs.
                    id: 0x8000_0000 | u32::from(allocation.authored_index),
                    source_entity_index,
                    source_projectile_id: 0,
                    owner_entity_index: 0,
                    external_target_entity_index: 0,
                    model: WATER_SPLASH_MODEL,
                    position,
                    payload: 0,
                    life_ticks: 8,
                    entity_rng: seed,
                    vertical_velocity: 0,
                    phase: 0,
                    animation_frame: 0,
                    damage_submitted: false,
                    active: true,
                });
                self.arena.slots[usize::from(source_entity_index)] = SourceSlot {
                    index: source_entity_index,
                    active: true,
                    class: 10,
                    model: WATER_SPLASH_MODEL,
                    action: 5,
                    phase,
                    entity_rng: seed,
                    control_flags: 0x0002_0004,
                };
                self.arena.pool.replaceable[usize::from(source_entity_index)] = true;
                self.sync_authored_map_entity(source_entity_index, position, true);
                true
            }
            _ => false,
        }
    }
}
