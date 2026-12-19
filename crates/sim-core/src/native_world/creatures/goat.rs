//! Goat construction, source actions 8–15, damage, StageVar routes and death.

use crate::{
    FlightWorld, Position, SourceAudioCallTag, Tile, angle_distance,
    combat::actors::{
        DamageMailboxMut, DamageWriter, consume_damage, inherit_killer, inherit_linked_life,
    },
    distance_3d_wrapped, heading_for_positions, mark_source_audio_call, move_entity,
    native_world::EntitySnapshot,
    turn_toward, wrapping_i16,
};

#[cfg(feature = "mc2")]
pub(crate) mod runtime;
#[cfg(test)]
mod class_defaults_tests;
#[cfg(all(test, feature = "mc2"))]
mod runtime_tests;
mod stage;

pub const LEVEL_ONE_GOAT_INDICES: [u16; 33] = [
    50, 79, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101,
    102, 103, 104, 105, 106, 107, 108, 109, 110, 111,
];
/// The Level 2 Day reset binds the same class-5/model-1 family to the
/// contiguous source pool 39..=74.  Slots 39 and 71 are the two action-11
/// partner rows; the remaining rows retain their authored action-9/15 paths.
pub const LEVEL_TWO_GOAT_INDICES: [u16; 36] = [
    39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62,
    63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74,
];

pub const GOAT_CLASS: u8 = 5;
pub const GOAT_MODEL: u8 = 1;
pub const GOAT_PATROL_ACTION: u8 = 15;
pub const GOAT_PATROL_STAGE_MODE: i8 = 2;
pub const GOAT_RENDER_PARAMETER_INDEX: u16 = crate::level_definition::GOAT_CLASS_PROPERTIES.render_parameter_index;
pub const GOAT_BASE_TMAP: u16 = 152;
pub(crate) const GOAT_CONSTRUCTOR_ACTION: u8 = 9;
pub(crate) const GOAT_CONSTRUCTOR_LIFE: i32 = crate::level_definition::GOAT_CLASS_PROPERTIES.max_life;
pub(crate) const GOAT_CONSTRUCTOR_MANA: i32 = crate::level_definition::GOAT_CLASS_PROPERTIES.initial_mana;
pub(crate) const GOAT_CONSTRUCTOR_MINIMUM_SPEED: i16 = crate::level_definition::GOAT_CLASS_PROPERTIES.minimum_speed;
pub(crate) const GOAT_CONSTRUCTOR_MAXIMUM_SPEED: i16 = crate::level_definition::GOAT_CLASS_PROPERTIES.maximum_speed;
pub(crate) const GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT: i16 = crate::level_definition::GOAT_CLASS_PROPERTIES.collision_half_extent;
pub(crate) const GOAT_DESCRIPTOR_INDEX: u16 = 98;
pub(crate) const GOAT_DESCRIPTOR_CADENCE: i8 = 33;

/// Keep the imported carrier visible at reset in step with its typed owner.
pub(crate) fn bind_captured_speed(source: &mut EntitySnapshot, speed: Option<i16>) {
    if let Some(speed) = speed {
        source.set_actual_speed(speed);
        source.record[136..138].copy_from_slice(&speed.to_le_bytes());
        source.record[138..140].copy_from_slice(&speed.to_le_bytes());
    }
}

fn goat_bleat_source_call(action: u8) -> SourceAudioCallTag {
    match action {
        8 => SourceAudioCallTag::GoatAction08Bleat,
        9 => SourceAudioCallTag::GoatAction09Bleat,
        11 => SourceAudioCallTag::GoatAction11Bleat,
        14 => SourceAudioCallTag::GoatAction14HitBleat,
        15 => SourceAudioCallTag::GoatAction15ConstructorBleat,
        _ => unreachable!("only remc2 Goat bleat actions have source-call identities"),
    }
}
pub const GOAT_STAGE_POINT: Position = Position {
    x: 13_568,
    y: 8_192,
    z: 0,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GoatBehaviorConfig {
    pub turn_clamp: i16,
    pub ground_clearance: i16,
    pub vertical_relaxation: i16,
    pub terrain_threshold: i16,
    pub allowed_material_mask: u32,
    pub perception_cadence: u16,
    pub perception_radius: u16,
    pub perception_half_angle: i16,
    pub behavior_flags: u8,
}

impl GoatBehaviorConfig {
    pub const LEVEL_ONE: Self = Self {
        turn_clamp: 45,
        ground_clearance: 0,
        vertical_relaxation: -256,
        terrain_threshold: 20,
        allowed_material_mask: 0xfff0_80fe,
        perception_cadence: crate::level_definition::GOAT_CLASS_PROPERTIES.perception_cadence,
        perception_radius: crate::level_definition::GOAT_CLASS_PROPERTIES.perception_radius,
        perception_half_angle: 853,
        behavior_flags: 9,
    };

    /// Level 2 Day Goat rows use the same class-5/model-1 parameter row as
    /// the source `AddCreature_4B490` constructor: zero-based presentation
    /// row 98 (the exported one-based relation is 99). Row 99 belongs to the
    /// class-5/model-26 constructor and is not a Goat parameter.
    pub const LEVEL_TWO: Self = Self::LEVEL_ONE;

    /// Decode the consumed fields of exact entity-parameter row 98.
    ///
    /// # Errors
    ///
    /// Returns an error when any source-consumed field differs from the
    /// qualified Level 1 Goat row.
    pub fn from_parameter_record(bytes: &[u8; 34]) -> Result<Self, String> {
        Self::from_parameter_record_with_properties(bytes, crate::level_definition::GOAT_CLASS_PROPERTIES)
    }

    fn from_parameter_record_with_properties(
        bytes: &[u8; 34],
        properties: crate::level_definition::GoatClassProperties,
    ) -> Result<Self, String> {
        let config = Self {
            turn_clamp: read_i16(bytes, 2),
            ground_clearance: read_i16(bytes, 12),
            vertical_relaxation: read_i16(bytes, 14),
            terrain_threshold: read_i16(bytes, 16),
            allowed_material_mask: read_u32(bytes, 20),
            perception_cadence: read_u16(bytes, 26),
            perception_radius: read_u16(bytes, 28),
            perception_half_angle: read_i16(bytes, 30),
            behavior_flags: bytes[32],
        };
        if properties.perception_cadence == 0
            || properties.perception_cadence > 256
            || properties.perception_radius == 0
        {
            return Err("Goat class perception properties are out of range".to_owned());
        }
        // The owner package remains qualified against the original descriptor,
        // independently of a game choosing different class defaults. The
        // returned live configuration applies those defaults only after the
        // imported descriptor has passed its existing validation.
        let qualified = Self {
            perception_cadence: 32,
            perception_radius: 1_536,
            ..Self::LEVEL_ONE
        };
        if config != qualified {
            return Err(format!(
                "Level 1 Goat parameter row 98 mismatch: {config:?}"
            ));
        }
        Ok(Self {
            perception_cadence: properties.perception_cadence,
            perception_radius: properties.perception_radius,
            ..config
        })
    }

    /// Decode the Level 2 Day Goat parameter relation. The source relation is
    /// one-based `99`, which the export parser resolves to row 98.
    pub fn from_level_two_parameter_record(bytes: &[u8; 34]) -> Result<Self, String> {
        Self::from_parameter_record(bytes)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GoatPlayerTarget {
    pub entity_index: u16,
    pub position: Position,
    pub control_flags: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum GoatStepEvent {
    Bleat {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        entity_index: u16,
        sound_id: u16,
        position: Position,
        action: u8,
    },
    ManaConverted {
        entity_index: u16,
        mana: i32,
    },
    ExtraManaSphereRequested {
        entity_index: u16,
    },
    RemovalQueued {
        entity_index: u16,
    },
    Reclaimed {
        entity_index: u16,
    },
    EngagementBoundaryReached {
        entity_index: u16,
        target_entity_index: u16,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GoatState {
    pub entity_index: u16,
    pub source_id: u16,
    pub active: bool,
    pub control_flags: u32,
    pub max_life: i32,
    pub life: i32,
    pub pending_damage: i32,
    pub pending_attacker: i16,
    pub kill_credit_entity: i16,
    pub current_attacker: i16,
    pub rng: u16,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub position: Position,
    pub collision_half_width: i16,
    /// Source `array_0x52_82.roll`, distinct from entity orientation `roll`.
    pub collision_half_depth: i16,
    pub collision_vertical_offset: i16,
    /// Source `array_0x52_82.fov`, used by the cave clearance gate.
    pub collision_half_height: i16,
    pub render_parameter_index: u16,
    pub animation_frame: i8,
    pub action: u8,
    pub phase: u8,
    pub proximity_countdown: i8,
    pub proximity_subcounter: i8,
    pub stage_var_1: i8,
    pub stage_var_2: i8,
    pub actual_speed: i16,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub mana: i32,
    /// Source `dword_0xA0_160x->byte_160_0x20_32` for this entity's
    /// descriptor. Action 11 reads the partner descriptor, not the primary
    /// family's shared configuration, when choosing the partner follow-up.
    pub behavior_flags: u8,
    // Source records use the family descriptor. Authored instances may override
    // the two perception inputs without changing other members of the family.
    pub(crate) perception_override: Option<(Option<u16>, Option<u16>)>,
    /// Source `word_0x32_50` partner relation used by action 11.  This is
    /// distinct from the target mailbox at `word_0x96_150`.
    pub partner_entity_index: Option<u16>,
    pub target_entity_index: Option<u16>,
    pub parent_entity_index: u16,
    pub stage_target: u16,
    pub lifetime: i16,
    pub initial_lifetime: i16,
}

impl GoatState {
    /// The family retains the hidden row until the next source pass reclaims it.
    pub(crate) fn observation_lifecycle(&self) -> Option<crate::game_session::ActorLifecycle> {
        use crate::game_session::ActorLifecycle;

        if !self.active {
            None
        } else if self.control_flags & 0x0000_0400 != 0 {
            Some(ActorLifecycle::Hidden)
        } else if matches!(self.action, 12 | 13) || self.life < 0 {
            Some(ActorLifecycle::Dying)
        } else {
            Some(ActorLifecycle::Alive)
        }
    }

    /// Decode the source fields reachable from the bounded Goat path.
    ///
    /// # Errors
    ///
    /// Returns an error if the record is not the original 168-byte size or is
    /// not a class-5/model-1 Goat.
    pub fn from_record(entity_index: u16, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != 0x00a8 {
            return Err(format!(
                "Goat entity {entity_index} must contain 168 bytes, got {}",
                bytes.len()
            ));
        }
        if bytes[0x003f] != GOAT_CLASS || bytes[0x0040] != GOAT_MODEL {
            return Err(format!(
                "entity {entity_index} is {}/{}, not Goat {GOAT_CLASS}/{GOAT_MODEL}",
                bytes[0x003f], bytes[0x0040]
            ));
        }
        let state = Self {
            entity_index,
            source_id: read_u16(bytes, 0x001a),
            active: bytes[0x003f] != 0 && bytes[0x000d] & 4 == 0,
            control_flags: read_u32(bytes, 0x000c),
            max_life: read_i32(bytes, 0x0004),
            life: read_i32(bytes, 0x0008),
            pending_damage: read_i32(bytes, 0x005e),
            pending_attacker: read_i16(bytes, 0x0062),
            kill_credit_entity: read_i16(bytes, 0x0024),
            current_attacker: read_i16(bytes, 0x0026),
            rng: read_u16(bytes, 0x0014),
            yaw: read_i16(bytes, 0x001c),
            pitch: read_i16(bytes, 0x001e),
            roll: read_i16(bytes, 0x0020),
            position: Position {
                x: read_u16(bytes, 0x004c),
                y: read_u16(bytes, 0x004e),
                z: read_i16(bytes, 0x0050),
            },
            collision_half_width: read_i16(bytes, 0x0054),
            collision_half_depth: read_i16(bytes, 0x0056),
            collision_vertical_offset: read_i16(bytes, 0x0052),
            collision_half_height: read_i16(bytes, 0x0058),
            render_parameter_index: read_u16(bytes, 0x005a),
            animation_frame: bytes[0x005c].cast_signed(),
            action: bytes[0x0045],
            phase: bytes[0x003e],
            proximity_countdown: bytes[0x0039].cast_signed(),
            proximity_subcounter: bytes[0x003a].cast_signed(),
            stage_var_1: bytes[0x0048].cast_signed(),
            stage_var_2: bytes[0x0049].cast_signed(),
            actual_speed: read_i16(bytes, 0x0082),
            minimum_speed: read_i16(bytes, 0x0084),
            maximum_speed: read_i16(bytes, 0x0086),
            mana: read_i32(bytes, 0x0090),
            behavior_flags: GoatBehaviorConfig::LEVEL_ONE.behavior_flags,
            perception_override: None,
            partner_entity_index: relation_index(read_u16(bytes, 0x0032)),
            target_entity_index: relation_index(read_u16(bytes, 0x0096)),
            parent_entity_index: read_u16(bytes, 0x0028),
            stage_target: read_u16(bytes, 0x004a),
            lifetime: read_i16(bytes, 0x002e),
            initial_lifetime: read_i16(bytes, 0x0030),
        };
        if state.render_parameter_index != GOAT_RENDER_PARAMETER_INDEX {
            return Err(format!(
                "Goat entity {entity_index} render parameter must be {GOAT_RENDER_PARAMETER_INDEX}, got {}",
                state.render_parameter_index
            ));
        }
        Ok(state)
    }

    /// Decode a Goat from one validated immutable-world entity.
    ///
    /// # Errors
    ///
    /// Returns the same record-size or identity errors as [`Self::from_record`].
    pub fn from_snapshot(snapshot: &EntitySnapshot) -> Result<Self, String> {
        let bytes = snapshot.record_bytes();
        if bytes.len() != 176 {
            return Err(format!(
                "exported Goat entity {} must contain 176 bytes, got {}",
                snapshot.index,
                bytes.len()
            ));
        }
        if snapshot.class != GOAT_CLASS || snapshot.model != GOAT_MODEL {
            return Err(format!(
                "entity {} is {}/{}, not Goat {GOAT_CLASS}/{GOAT_MODEL}",
                snapshot.index, snapshot.class, snapshot.model
            ));
        }
        let state = Self {
            entity_index: snapshot.index,
            source_id: snapshot.source_id,
            active: snapshot.active,
            control_flags: snapshot.control_flags,
            max_life: read_i32(bytes, 0x0008),
            life: read_i32(bytes, 0x000c),
            pending_damage: read_i32(bytes, 0x0062),
            pending_attacker: read_i16(bytes, 0x0066),
            kill_credit_entity: read_i16(bytes, 0x0028),
            current_attacker: read_i16(bytes, 0x002a),
            rng: read_u16(bytes, 0x0018),
            yaw: snapshot.yaw,
            pitch: snapshot.pitch,
            roll: read_i16(bytes, 0x0024),
            position: snapshot.position,
            collision_half_width: read_i16(bytes, 0x0058),
            collision_half_depth: read_i16(bytes, 0x005a),
            collision_vertical_offset: read_i16(bytes, 0x0056),
            collision_half_height: read_i16(bytes, 0x005c),
            render_parameter_index: read_u16(bytes, 0x005e),
            animation_frame: bytes[0x0060].cast_signed(),
            action: snapshot.action,
            phase: snapshot.phase,
            proximity_countdown: bytes[0x003d].cast_signed(),
            proximity_subcounter: bytes[0x003e].cast_signed(),
            stage_var_1: bytes[0x004c].cast_signed(),
            stage_var_2: bytes[0x004d].cast_signed(),
            actual_speed: snapshot.actual_speed,
            minimum_speed: read_i16(bytes, 0x0088),
            maximum_speed: read_i16(bytes, 0x008a),
            mana: snapshot.mana,
            behavior_flags: GoatBehaviorConfig::LEVEL_ONE.behavior_flags,
            perception_override: None,
            partner_entity_index: relation_index(read_u16(bytes, 0x0036)),
            target_entity_index: relation_index(read_u16(bytes, 0x009a)),
            parent_entity_index: read_u16(bytes, 0x002c),
            stage_target: read_u16(bytes, 0x004e),
            lifetime: read_i16(bytes, 0x0032),
            initial_lifetime: read_i16(bytes, 0x0034),
        };
        if state.render_parameter_index != GOAT_RENDER_PARAMETER_INDEX {
            return Err(format!(
                "Goat entity {} render parameter must be {GOAT_RENDER_PARAMETER_INDEX}, got {}",
                snapshot.index, state.render_parameter_index
            ));
        }
        Ok(state)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
struct SourceEntityState {
    entity_index: u16,
    source_id: u16,
    class: u8,
    model: u8,
    active: bool,
    control_flags: u32,
    life: i32,
    current_attacker: i16,
    kill_credit_entity: i16,
    action: u8,
    position: Position,
    child_relation: Option<u16>,
    actual_speed: i16,
    maximum_speed: i16,
    behavior_flags: u8,
    partner_entity_index: Option<u16>,
    target_entity_index: Option<u16>,
    parent_entity_index: u16,
    yaw: i16,
    roll: i16,
    half_width: i16,
    stage_var_1: i8,
    stage_var_2: i8,
    stage_target: u16,
}

impl SourceEntityState {
    fn from_snapshot(snapshot: &EntitySnapshot) -> Self {
        let bytes = snapshot.record_bytes();
        Self {
            entity_index: snapshot.index,
            source_id: snapshot.source_id,
            class: snapshot.class,
            model: snapshot.model,
            active: snapshot.active,
            control_flags: snapshot.control_flags,
            life: snapshot.life,
            current_attacker: read_i16(bytes, 0x002a),
            kill_credit_entity: read_i16(bytes, 0x0028),
            action: snapshot.action,
            position: snapshot.position,
            child_relation: snapshot_child_relation(snapshot),
            actual_speed: snapshot.actual_speed,
            maximum_speed: read_i16(bytes, 0x008a),
            behavior_flags: if snapshot.class == GOAT_CLASS && snapshot.model == GOAT_MODEL {
                GoatBehaviorConfig::LEVEL_TWO.behavior_flags
            } else {
                0
            },
            partner_entity_index: relation_index(read_u16(bytes, 0x0036)),
            target_entity_index: relation_index(read_u16(bytes, 0x009a)),
            parent_entity_index: read_u16(bytes, 44),
            yaw: snapshot.yaw,
            roll: read_i16(bytes, 36),
            half_width: read_i16(bytes, 88),
            stage_var_1: bytes[76] as i8,
            stage_var_2: bytes[77] as i8,
            stage_target: read_u16(bytes, 78),
        }
    }
}

fn source_entity_states(entities: &[EntitySnapshot]) -> Box<[SourceEntityState]> {
    entities
        .iter()
        .map(SourceEntityState::from_snapshot)
        .collect::<Vec<_>>()
        .into_boxed_slice()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SourceEntityView {
    entity_index: u16,
    source_id: u16,
    class: u8,
    model: u8,
    active: bool,
    control_flags: u32,
    life: i32,
    current_attacker: i16,
    kill_credit_entity: i16,
    action: u8,
    position: Position,
    child_relation: Option<u16>,
    actual_speed: i16,
    maximum_speed: i16,
    behavior_flags: u8,
    partner_entity_index: Option<u16>,
    target_entity_index: Option<u16>,
    parent_entity_index: u16,
    yaw: i16,
    roll: i16,
    half_width: i16,
    stage_var_1: i8,
    stage_var_2: i8,
    stage_target: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GoatFamily {
    goats: Box<[GoatState]>,
    /// Source `word_0x34_52` child-chain links.  These are kept separately
    /// from `GoatState`: a link may target a non-Goat source row, in which
    /// case the bounded family treats it as an explicit unsupported tail.
    child_links: Box<[Option<u16>]>,
    /// Immutable metadata for the complete source pool. The native loop
    /// rebuilds the class-5/model linked lists from this pool before dispatch;
    /// retaining it lets action 11 follow source order and inspect a child
    /// relation that is not itself a typed Goat.
    source_entities: Box<[SourceEntityState]>,
    stage_point: Position,
    config: GoatBehaviorConfig,
    outer_tick: u32,
    frozen_model_slots: Option<Box<[Vec<u16>; 29]>>,
    frozen_class3_slots: Option<Box<[u16]>>,
}

impl GoatFamily {
    pub(crate) fn empty(
        entities: &[EntitySnapshot],
        stage_point: Position,
        config: GoatBehaviorConfig,
    ) -> Self {
        Self {
            goats: Box::new([]),
            child_links: Box::new([]),
            source_entities: source_entity_states(entities),
            stage_point,
            config,
            outer_tick: 0,
            frozen_model_slots: None,
            frozen_class3_slots: None,
        }
    }
    /// Construct the complete 33-member family in ascending pool order.
    ///
    /// # Errors
    ///
    /// Returns an error if a required pool row is missing or does not decode
    /// as a Goat.
    pub fn from_entities(
        entities: &[EntitySnapshot],
        stage_point: Position,
        config: GoatBehaviorConfig,
    ) -> Result<Self, String> {
        let mut goats = Vec::with_capacity(LEVEL_ONE_GOAT_INDICES.len());
        let mut child_links = Vec::with_capacity(LEVEL_ONE_GOAT_INDICES.len());
        for expected_index in LEVEL_ONE_GOAT_INDICES {
            let snapshot = entities
                .get(usize::from(expected_index))
                .ok_or_else(|| format!("missing Goat entity {expected_index}"))?;
            if snapshot.index != expected_index {
                return Err(format!(
                    "Goat pool order mismatch: expected {expected_index}, got {}",
                    snapshot.index
                ));
            }
            goats.push(GoatState::from_snapshot(snapshot)?);
            child_links.push(snapshot_child_relation(snapshot));
        }
        Ok(Self {
            goats: goats.into_boxed_slice(),
            child_links: child_links.into_boxed_slice(),
            source_entities: source_entity_states(entities),
            stage_point,
            config,
            outer_tick: 0,
            frozen_model_slots: None,
            frozen_class3_slots: None,
        })
    }

    /// Adopt every live Goat row from a validated campaign reset in source
    /// slot order.  The campaign package owns the population; unlike the
    /// retained Level 1/2 compatibility constructors this path does not
    /// assume a fixed slot census.
    pub fn from_campaign_entities(
        entities: &[EntitySnapshot],
        variables: &[crate::native_world::RuntimeStageVariable],
        config: GoatBehaviorConfig,
    ) -> Result<Self, String> {
        let mut goats = Vec::new();
        let mut child_links = Vec::new();
        for snapshot in entities.iter().filter(|entity| {
            entity.active && entity.class == GOAT_CLASS && entity.model == GOAT_MODEL
        }) {
            goats.push(GoatState::from_snapshot(snapshot)?);
            child_links.push(snapshot_child_relation(snapshot));
        }
        // Campaign callbacks resolve each Goat's own route. The retained
        // standalone-family entry only needs a fallback for a point route;
        // an unrelated mission's slot 3 must never constrain construction.
        let mut stage_point = None;
        for goat in goats
            .iter()
            .filter(|goat| matches!(goat.stage_var_2, 1 | 2))
        {
            let point =
                stage::point_for_route(goat.entity_index, goat.stage_var_1 as u8, variables)?;
            stage_point.get_or_insert(point);
        }
        Ok(Self {
            goats: goats.into_boxed_slice(),
            child_links: child_links.into_boxed_slice(),
            source_entities: source_entity_states(entities),
            stage_point: stage_point.unwrap_or_default(),
            config,
            outer_tick: 0,
            frozen_model_slots: None,
            frozen_class3_slots: None,
        })
    }

    /// Add one `AddCreature_4B490` result to the existing source-ordered Goat
    /// family. The shared NewEvent arena owns slot allocation, RNG seeding,
    /// map linkage, and reset; this family remains the sole behavior carrier.
    pub(crate) fn add_authored_goat(
        &mut self,
        entity_index: u16,
        entity_rng: u16,
        phase: u8,
        position: Position,
        max_life: i32,
    ) -> Result<(), String> {
        if max_life <= 0 {
            return Err(format!(
                "Goat source slot {entity_index} has invalid maximum life {max_life}"
            ));
        }
        if self
            .goats
            .iter()
            .any(|goat| goat.entity_index == entity_index && goat.active)
        {
            return Err(format!(
                "Goat source slot {entity_index} is already occupied"
            ));
        }

        let goat = GoatState {
            entity_index,
            source_id: entity_index,
            active: true,
            control_flags: 8,
            max_life,
            life: max_life,
            pending_damage: 0,
            pending_attacker: 0,
            kill_credit_entity: 0,
            current_attacker: 0,
            rng: entity_rng,
            yaw: 0,
            pitch: 0,
            roll: 0,
            position,
            collision_half_width: GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
            collision_half_depth: GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
            collision_vertical_offset: GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
            collision_half_height: GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT,
            render_parameter_index: GOAT_RENDER_PARAMETER_INDEX,
            animation_frame: 0,
            action: GOAT_CONSTRUCTOR_ACTION,
            phase,
            proximity_countdown: GOAT_DESCRIPTOR_CADENCE,
            proximity_subcounter: 0,
            stage_var_1: 0,
            stage_var_2: 0,
            actual_speed: GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
            minimum_speed: GOAT_CONSTRUCTOR_MINIMUM_SPEED,
            maximum_speed: GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
            mana: GOAT_CONSTRUCTOR_MANA,
            behavior_flags: self.config.behavior_flags,
            perception_override: None,
            partner_entity_index: None,
            target_entity_index: None,
            parent_entity_index: 0,
            stage_target: 0,
            lifetime: 0,
            initial_lifetime: 0,
        };

        if let Some(index) = self
            .goats
            .iter()
            .position(|old| old.entity_index == entity_index)
        {
            self.goats[index] = goat;
            self.child_links[index] = None;
            return Ok(());
        }
        let insert_at = self
            .goats
            .iter()
            .position(|candidate| candidate.entity_index > entity_index)
            .unwrap_or(self.goats.len());
        let mut goats = self.goats.to_vec();
        let mut child_links = self.child_links.to_vec();
        goats.insert(insert_at, goat);
        child_links.insert(insert_at, None);
        self.goats = goats.into_boxed_slice();
        self.child_links = child_links.into_boxed_slice();
        Ok(())
    }

    /// Bind one reset-live semantic Goat before the first scheduler visit.
    ///
    /// The imported arena and this typed family are parallel projections of
    /// the same source row. Validate the package baseline in the typed owner,
    /// then update both the live Goat and its source-order relation snapshot so
    /// movement and action-11 child reads cannot observe split authority.
    pub(crate) fn bind_frame_zero_semantic_variant(
        &mut self,
        entity_index: u16,
        package_position: Position,
        authored_position: Position,
        package_max_life: i32,
        authored_max_life: i32,
    ) -> Result<(), String> {
        if authored_max_life <= 0 {
            return Err(format!(
                "Goat source slot {entity_index} has invalid authored maximum life {authored_max_life}"
            ));
        }
        let goat_index = self
            .goats
            .iter()
            .position(|goat| goat.entity_index == entity_index)
            .ok_or_else(|| format!("Goat source slot {entity_index} is absent"))?;
        let goat = &self.goats[goat_index];
        if goat.position != package_position
            || goat.max_life != package_max_life
            || goat.life != package_max_life
        {
            return Err(format!(
                "Goat source slot {entity_index} diverges from its semantic package baseline"
            ));
        }
        let source_index = self
            .source_entities
            .iter()
            .position(|source| source.entity_index == entity_index)
            .ok_or_else(|| format!("Goat source relation {entity_index} is absent"))?;
        let source = &self.source_entities[source_index];
        if source.position != package_position || source.life != package_max_life {
            return Err(format!(
                "Goat source relation {entity_index} diverges from its semantic package baseline"
            ));
        }

        let (goats, source_entities) = (&mut self.goats, &mut self.source_entities);
        let goat = goats
            .get_mut(goat_index)
            .ok_or_else(|| format!("validated Goat source slot {entity_index} disappeared"))?;
        let source = source_entities
            .get_mut(source_index)
            .ok_or_else(|| format!("validated Goat source relation {entity_index} disappeared"))?;
        goat.position = authored_position;
        goat.max_life = authored_max_life;
        goat.life = authored_max_life;
        source.position = authored_position;
        source.life = authored_max_life;
        Ok(())
    }

    /// Construct the complete Level 2 class-5/model-1 family in authored
    /// source-pool order.  Level 2 keeps a separate pool from Level 1; in
    /// particular, reset slots 39 and 71 are the two action-11 rows.
    pub fn from_level_two_entities(
        entities: &[EntitySnapshot],
        stage_point: Position,
        config: GoatBehaviorConfig,
    ) -> Result<Self, String> {
        let mut goats = Vec::with_capacity(LEVEL_TWO_GOAT_INDICES.len());
        let mut child_links = Vec::with_capacity(LEVEL_TWO_GOAT_INDICES.len());
        for expected_index in LEVEL_TWO_GOAT_INDICES {
            let snapshot = entities
                .get(usize::from(expected_index))
                .ok_or_else(|| format!("missing Level 2 Goat entity {expected_index}"))?;
            if snapshot.index != expected_index {
                return Err(format!(
                    "Level 2 Goat pool order mismatch: expected {expected_index}, got {}",
                    snapshot.index
                ));
            }
            let goat = GoatState::from_snapshot(snapshot)?;
            if !goat.active {
                return Err(format!(
                    "Level 2 Goat entity {expected_index} must be active at reset"
                ));
            }
            let expected_action = if matches!(expected_index, 39 | 71) {
                11
            } else {
                9
            };
            if goat.action != expected_action {
                return Err(format!(
                    "Level 2 Goat entity {expected_index} action mismatch: expected {expected_action}, got {}",
                    goat.action
                ));
            }
            let expected_partner = (expected_action == 11).then_some(66);
            if goat.partner_entity_index != expected_partner {
                return Err(format!(
                    "Level 2 Goat entity {expected_index} partner mismatch: expected {expected_partner:?}, got {:?}",
                    goat.partner_entity_index,
                ));
            }
            goats.push(goat);
            child_links.push(snapshot_child_relation(snapshot));
        }
        Ok(Self {
            goats: goats.into_boxed_slice(),
            child_links: child_links.into_boxed_slice(),
            source_entities: source_entity_states(entities),
            stage_point,
            config,
            outer_tick: 0,
            frozen_model_slots: None,
            frozen_class3_slots: None,
        })
    }

    /// Construct from exact-build record bytes. This is kept separate from
    /// owner-package loading so regression tests cannot silently replace the
    /// production reset source.
    ///
    /// # Errors
    ///
    /// Returns an error if the set is incomplete, out of order, or contains a
    /// row that is not an exact 168-byte Goat record.
    pub fn from_records<'a>(
        records: impl IntoIterator<Item = (u16, &'a [u8])>,
    ) -> Result<Self, String> {
        let mut goats = Vec::with_capacity(LEVEL_ONE_GOAT_INDICES.len());
        let mut records = records.into_iter();
        for expected in LEVEL_ONE_GOAT_INDICES {
            let (actual, bytes) = records.next().ok_or_else(|| {
                format!(
                    "Goat family requires {} records, got {}",
                    LEVEL_ONE_GOAT_INDICES.len(),
                    goats.len()
                )
            })?;
            if expected != actual {
                return Err(format!(
                    "Goat regression order mismatch: expected {expected}, got {actual}"
                ));
            }
            goats.push(GoatState::from_record(actual, bytes)?);
        }
        if let Some((surplus_index, _)) = records.next() {
            return Err(format!(
                "Goat family has surplus record {surplus_index} after {} exact rows",
                LEVEL_ONE_GOAT_INDICES.len()
            ));
        }
        Ok(Self {
            goats: goats.into_boxed_slice(),
            child_links: vec![None; LEVEL_ONE_GOAT_INDICES.len()].into_boxed_slice(),
            source_entities: Box::new([]),
            stage_point: GOAT_STAGE_POINT,
            config: GoatBehaviorConfig::LEVEL_ONE,
            outer_tick: 0,
            frozen_model_slots: None,
            frozen_class3_slots: None,
        })
    }

    #[must_use]
    pub fn goats(&self) -> &[GoatState] {
        &self.goats
    }

    #[must_use]
    pub fn child_links(&self) -> &[Option<u16>] {
        &self.child_links
    }

    #[must_use]
    pub fn child_link_for(&self, entity_index: u16) -> Option<u16> {
        self.goats
            .iter()
            .position(|goat| goat.entity_index == entity_index)
            .and_then(|index| self.child_links.get(index).copied().flatten())
    }

    /// Test/source-vector seam for mutating the imported child-chain field.
    pub fn set_child_link_for(&mut self, entity_index: u16, child: Option<u16>) -> bool {
        let Some(index) = self
            .goats
            .iter()
            .position(|goat| goat.entity_index == entity_index)
        else {
            return false;
        };
        self.child_links[index] = child;
        true
    }

    fn source_entity_view(&self, entity_index: u16) -> Option<SourceEntityView> {
        // Runtime metadata is refreshed from the arena. A reclaimed Goat's
        // tombstone must not shadow a different occupant reusing its slot.
        if let Some((goat_index, goat)) = self.goats.iter().enumerate().find(|(_, goat)| {
            goat.entity_index == entity_index && (goat.active || self.frozen_model_slots.is_none())
        }) {
            return Some(SourceEntityView {
                entity_index: goat.entity_index,
                source_id: goat.source_id,
                class: GOAT_CLASS,
                model: GOAT_MODEL,
                active: goat.active,
                control_flags: goat.control_flags,
                life: goat.life,
                current_attacker: goat.current_attacker,
                kill_credit_entity: goat.kill_credit_entity,
                action: goat.action,
                position: goat.position,
                child_relation: self.child_links[goat_index],
                actual_speed: goat.actual_speed,
                maximum_speed: goat.maximum_speed,
                behavior_flags: goat.behavior_flags,
                partner_entity_index: goat.partner_entity_index,
                target_entity_index: goat.target_entity_index,
                parent_entity_index: goat.parent_entity_index,
                yaw: goat.yaw,
                roll: goat.roll,
                half_width: goat.collision_half_width,
                stage_var_1: goat.stage_var_1,
                stage_var_2: goat.stage_var_2,
                stage_target: goat.stage_target,
            });
        }
        self.source_entities
            .iter()
            .find(|entity| entity.entity_index == entity_index)
            .map(|entity| SourceEntityView {
                entity_index: entity.entity_index,
                source_id: entity.source_id,
                class: entity.class,
                model: entity.model,
                active: entity.active,
                control_flags: entity.control_flags,
                life: entity.life,
                current_attacker: entity.current_attacker,
                kill_credit_entity: entity.kill_credit_entity,
                action: entity.action,
                position: entity.position,
                child_relation: entity.child_relation,
                actual_speed: entity.actual_speed,
                maximum_speed: entity.maximum_speed,
                behavior_flags: entity.behavior_flags,
                partner_entity_index: entity.partner_entity_index,
                target_entity_index: entity.target_entity_index,
                parent_entity_index: entity.parent_entity_index,
                yaw: entity.yaw,
                roll: entity.roll,
                half_width: entity.half_width,
                stage_var_1: entity.stage_var_1,
                stage_var_2: entity.stage_var_2,
                stage_target: entity.stage_target,
            })
    }

    /// Mutate the source relation/action fields for either a typed Goat or a
    /// global source row. The remc2 action-11 routine writes the global entity
    /// table, so a relation is not invalid merely because its row is outside
    /// the typed Goat slice.
    fn update_source_action11_relation(
        &mut self,
        entity_index: u16,
        target_entity_index: Option<u16>,
        partner_entity_index: Option<u16>,
        action: u8,
    ) -> bool {
        if let Some(goat) = self
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == entity_index)
        {
            goat.target_entity_index = target_entity_index;
            goat.partner_entity_index = partner_entity_index;
            goat.action = action;
            return true;
        }
        if let Some(entity) = self
            .source_entities
            .iter_mut()
            .find(|entity| entity.entity_index == entity_index)
        {
            entity.target_entity_index = target_entity_index;
            entity.partner_entity_index = partner_entity_index;
            entity.action = action;
            return true;
        }
        false
    }

    /// Return the class-5/model linked-list order rebuilt by the native outer
    /// loop. The source walks entity-pool order, excludes dead rows and its
    /// three terminal/draw actions (0xb4, 0xe8, and 0xea), and links each
    /// surviving row through `next_0`.
    fn source_model_linked_list(&self, model: u8) -> Vec<u16> {
        if let Some(lists) = &self.frozen_model_slots {
            return lists.get(usize::from(model)).cloned().unwrap_or_default();
        }
        if self.source_entities.is_empty() {
            return self
                .goats
                .iter()
                .filter(|goat| {
                    goat.active
                        && goat.life >= 0
                        && goat.action != 0xb4
                        && goat.action != 0xe8
                        && goat.action != 0xea
                })
                .map(|goat| goat.entity_index)
                .collect();
        }
        self.source_entities
            .iter()
            .filter_map(|entity| {
                let current = self.source_entity_view(entity.entity_index)?;
                (current.class == GOAT_CLASS
                    && current.model == model
                    && current.active
                    && current.life >= 0
                    && current.action != 0xb4
                    && current.action != 0xe8
                    && current.action != 0xea)
                    .then_some(current.entity_index)
            })
            .collect()
    }

    pub(crate) fn apply_house_construction_kill(
        &mut self,
        source_entity_index: u16,
        source_id: u16,
    ) {
        self.apply_source_kill(source_entity_index, source_id, Some(source_id));
    }

    pub(crate) fn apply_source_kill(
        &mut self,
        source_entity_index: u16,
        killer: u16,
        attacker: Option<u16>,
    ) -> bool {
        let Some(goat) = self
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == source_entity_index)
        else {
            return false;
        };
        goat.life = -1;
        goat.kill_credit_entity = killer.cast_signed();
        if let Some(attacker) = attacker {
            goat.current_attacker = attacker.cast_signed();
        }
        true
    }

    #[must_use]
    pub const fn outer_tick(&self) -> u32 {
        self.outer_tick
    }

    /// Feed the scheduler-visible Goat state in stable actor order.
    pub(crate) fn hash_actor_state(&self, hasher: &mut sha2::Sha256) {
        use sha2::Digest;
        hasher.update(self.outer_tick().to_le_bytes());
        for (family_index, goat) in self.goats().iter().enumerate() {
            hasher.update(goat.entity_index.to_le_bytes());
            hasher.update(goat.source_id.to_le_bytes());
            hasher.update(u8::from(goat.active).to_le_bytes());
            hasher.update(goat.control_flags.to_le_bytes());
            hasher.update(goat.max_life.to_le_bytes());
            hasher.update(goat.life.to_le_bytes());
            hasher.update(goat.pending_damage.to_le_bytes());
            hasher.update(goat.pending_attacker.to_le_bytes());
            hasher.update(goat.kill_credit_entity.to_le_bytes());
            hasher.update(goat.current_attacker.to_le_bytes());
            hasher.update(goat.rng.to_le_bytes());
            hasher.update(goat.yaw.to_le_bytes());
            hasher.update(goat.pitch.to_le_bytes());
            hasher.update(goat.roll.to_le_bytes());
            hasher.update(goat.position.x.to_le_bytes());
            hasher.update(goat.position.y.to_le_bytes());
            hasher.update(goat.position.z.to_le_bytes());
            hasher.update(goat.collision_half_width.to_le_bytes());
            hasher.update(goat.collision_half_depth.to_le_bytes());
            hasher.update(goat.collision_vertical_offset.to_le_bytes());
            hasher.update(goat.collision_half_height.to_le_bytes());
            hasher.update(goat.render_parameter_index.to_le_bytes());
            hasher.update(goat.animation_frame.to_le_bytes());
            hasher.update(goat.action.to_le_bytes());
            hasher.update(goat.phase.to_le_bytes());
            hasher.update(goat.proximity_countdown.to_le_bytes());
            hasher.update(goat.proximity_subcounter.to_le_bytes());
            hasher.update(goat.stage_var_1.to_le_bytes());
            hasher.update(goat.stage_var_2.to_le_bytes());
            hasher.update(goat.actual_speed.to_le_bytes());
            hasher.update(goat.minimum_speed.to_le_bytes());
            hasher.update(goat.maximum_speed.to_le_bytes());
            hasher.update(goat.mana.to_le_bytes());
            hasher.update(goat.partner_entity_index.unwrap_or(u16::MAX).to_le_bytes());
            hasher.update(goat.target_entity_index.unwrap_or(u16::MAX).to_le_bytes());
            hasher.update(goat.parent_entity_index.to_le_bytes());
            hasher.update(goat.stage_target.to_le_bytes());
            hasher.update(goat.lifetime.to_le_bytes());
            hasher.update(goat.initial_lifetime.to_le_bytes());
            // `word_0x34_52` is outside GoatState but affects the source
            // action-11 child-chain damage propagation.  Hash its null
            // sentinel explicitly so reset/replay detects link mutations.
            hasher.update(
                self.child_links()
                    .get(family_index)
                    .copied()
                    .flatten()
                    .unwrap_or(u16::MAX)
                    .to_le_bytes(),
            );
        }
    }

    pub(crate) fn bind_authored_movement(
        &mut self,
        slot: u16,
        speed: Option<i16>,
        radius: Option<u16>,
        cadence: Option<u16>,
    ) -> Result<(), String> {
        if speed.is_some_and(|value| value <= 0) || radius == Some(0)
            || cadence.is_some_and(|value| !(1..=256).contains(&value))
        {
            return Err("invalid authored Goat movement or perception".into());
        }
        let goat = self.goats.iter_mut().find(|goat| goat.entity_index == slot && goat.active)
            .ok_or("authored Goat slot is inactive")?;
        if let Some(speed) = speed {
            goat.actual_speed = speed;
            goat.minimum_speed = speed;
            goat.maximum_speed = speed;
        }
        goat.perception_override = (radius.is_some() || cadence.is_some()).then_some((radius, cadence));
        Ok(())
    }

    fn perception_radius(&self, index: usize) -> u16 {
        self.goats[index].perception_override.and_then(|(radius, _)| radius).unwrap_or(self.config.perception_radius)
    }

    fn decision_cadence(&self, index: usize) -> u16 {
        self.goats[index].perception_override.and_then(|(_, cadence)| cadence).unwrap_or(self.config.perception_cadence)
    }

    #[must_use]
    pub(crate) const fn behavior_config(&self) -> GoatBehaviorConfig {
        self.config
    }

    pub(crate) fn replace_behavior_config(&mut self, config: GoatBehaviorConfig) {
        self.config = config;
        for goat in &mut self.goats {
            goat.behavior_flags = config.behavior_flags;
        }
    }

    /// Advance one unpaused source outer turn.
    ///
    /// Campaign scheduling supplies the live arena and full StageVar context;
    /// this Level 1 entry retains its package-bound point route.
    pub fn step_patrol<W: FlightWorld>(&mut self, world: &W) -> Vec<GoatStepEvent> {
        self.step_with_players(world, &[])
    }

    pub fn step_with_players<W: FlightWorld>(
        &mut self,
        world: &W,
        players: &[GoatPlayerTarget],
    ) -> Vec<GoatStepEvent> {
        let mut events = self.begin_source_turn(players);
        for source_slot in LEVEL_ONE_GOAT_INDICES {
            events.extend(self.step_source_slot(source_slot, world, players));
        }
        self.finish_source_turn();
        events
    }

    /// Advance one Level 2 source turn over its authored Goat pool.
    pub fn step_level_two_with_players<W: FlightWorld>(
        &mut self,
        world: &W,
        players: &[GoatPlayerTarget],
    ) -> Vec<GoatStepEvent> {
        let mut events = self.begin_source_turn(players);
        for source_slot in LEVEL_TWO_GOAT_INDICES {
            events.extend(self.step_source_slot(source_slot, world, players));
        }
        self.finish_source_turn();
        events
    }

    pub(crate) fn begin_source_turn(&mut self, players: &[GoatPlayerTarget]) -> Vec<GoatStepEvent> {
        let mut events = Vec::new();
        // `UpdateEntities_57730` reclaims drawing-disabled slots before list
        // construction, countdown processing, and entity dispatch.
        for goat in &mut self.goats {
            if goat.active && goat.control_flags & 0x0000_0400 != 0 {
                goat.active = false;
                events.push(GoatStepEvent::Reclaimed {
                    entity_index: goat.entity_index,
                });
            }
        }

        // `sub_68BF0` runs after class/model list construction and before
        // entity dispatch. Its local-player proximity branch is source-ordered
        // before the action-15 perception gate.
        for goat in &mut self.goats {
            if !goat.active {
                continue;
            }
            if goat.proximity_countdown != 0 {
                goat.proximity_countdown = goat.proximity_countdown.wrapping_sub(1);
                continue;
            }
            if goat.control_flags.to_le_bytes()[0] & 1 != 0 {
                continue;
            }
            if goat.proximity_subcounter != 0 {
                goat.proximity_subcounter = goat.proximity_subcounter.wrapping_sub(1);
                continue;
            }
            if let Some(local_player) = players.first()
                && squared_wrapping_xy_distance(goat.position, local_player.position) < 0x0240_0000
            {
                goat.proximity_countdown = 16;
            }
            goat.proximity_subcounter = 0;
        }
        events
    }

    pub(crate) fn reclaim_source_slot(&mut self, source_slot: u16) -> Option<GoatStepEvent> {
        let goat = self
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == source_slot)?;
        if !goat.active || goat.control_flags & 0x0000_0400 == 0 {
            return None;
        }
        goat.active = false;
        Some(GoatStepEvent::Reclaimed {
            entity_index: source_slot,
        })
    }

    pub(crate) fn step_source_slot<W: FlightWorld>(
        &mut self,
        source_slot: u16,
        world: &W,
        players: &[GoatPlayerTarget],
    ) -> Vec<GoatStepEvent> {
        let mut events = Vec::new();
        let Some(family_index) = self
            .goats
            .iter()
            .position(|goat| goat.entity_index == source_slot && goat.active)
        else {
            return events;
        };
        match self.goats[family_index].action {
            8 => self.step_action_8(family_index, world, &mut events),
            9 => self.step_roam(family_index, world, players, &mut events),
            10 => self.step_action_10(family_index, world, players, &mut events),
            11 => self.step_action_11(family_index, world, &mut events),
            GOAT_PATROL_ACTION => {
                self.step_stage(
                    family_index,
                    world,
                    players,
                    &[],
                    &mut Vec::new(),
                    &mut events,
                )
                .expect("standalone Goat steps use the retained point, without runtime routes");
                self.advance_action_15_tail(family_index, &mut events);
            }
            14 => self.step_retaliation(family_index, world, players, &mut events),
            12 => {
                // `PreKillGoat_1F4F0` selects base action + 5.
                self.pre_kill(family_index);
            }
            13 => self.step_final_kill(family_index, &mut events),
            _ => return events,
        }
        self.goats[family_index].phase = self.goats[family_index].phase.wrapping_add(1);
        events
    }

    /// Port the source action-10 hit callback (`sub_1F440`): force action 14
    /// and minimum speed, apply the shared `sub_1C980(a1, 8)` damage/child
    /// chain, then run the distinct `HitGoat_1F530` modulo-43 tail. Action 10
    /// is not the roaming/acquisition continuation; that is action 9's
    /// `sub_1F3C0` path.
    fn step_action_10<W: FlightWorld>(
        &mut self,
        family_index: usize,
        world: &W,
        players: &[GoatPlayerTarget],
        events: &mut Vec<GoatStepEvent>,
    ) {
        self.goats[family_index].action = 14;
        self.goats[family_index].actual_speed = self.goats[family_index].minimum_speed;
        self.step_retaliation(family_index, world, players, events);
    }

    /// `sub_1BD90` is stationary: consume linked damage, acquire a partner,
    /// relax height, then run the action-8 wrapper (never the roaming mover).
    fn step_action_8<W: FlightWorld>(
        &mut self,
        index: usize,
        world: &W,
        events: &mut Vec<GoatStepEvent>,
    ) {
        match self.apply_action11_damage(index) {
            DamageResult::Dead => self.goats[index].action = 12,
            DamageResult::Hit(attacker) => {
                self.goats[index].target_entity_index = relation_index(attacker.cast_unsigned());
                self.goats[index].action = self.engagement_action(index);
            }
            DamageResult::None => {
                if self.goats[index].behavior_flags & 4 == 0
                    && u16::from(self.goats[index].phase)
                        .is_multiple_of(self.decision_cadence(index))
                    && let Some(partner) = self.nearest_unpaired_peer_in_cone(index)
                {
                    self.goats[index].partner_entity_index = Some(partner);
                    self.goats[index].action = 11;
                }
            }
        }
        relax_to_terrain(
            &mut self.goats[index].position,
            world,
            self.config.ground_clearance,
            self.config.vertical_relaxation,
        );
        self.advance_action_8_tail(index, events);
    }

    fn engagement_action(&self, index: usize) -> u8 {
        if self.goats[index].behavior_flags & 8 != 0 {
            14
        } else {
            10
        }
    }

    fn pre_kill(&mut self, index: usize) {
        let mut child = self.child_links[index];
        let mut visited = 0;
        while let Some(slot) = child {
            if visited >= self.source_entities.len().max(self.goats.len()) {
                break;
            }
            let Some(child_index) = self.goats.iter().position(|goat| goat.entity_index == slot)
            else {
                break;
            };
            if child_index == index {
                break;
            }
            self.goats[child_index].action = 13;
            let mut killer = self.goats[index].kill_credit_entity.cast_unsigned();
            inherit_killer(
                &mut killer,
                self.goats[child_index].kill_credit_entity.cast_unsigned(),
            );
            self.goats[index].kill_credit_entity = killer.cast_signed();
            child = self.child_links[child_index];
            visited += 1;
        }
        self.goats[index].action = 13;
    }

    pub(crate) fn finish_source_turn(&mut self) {
        self.outer_tick = self.outer_tick.wrapping_add(1);
    }

    /// Port the pinned remc2 `sub_1F470` / `sub_1C560(a1, 8)` action-11 path.
    ///
    /// The relation field is deliberately handled before damage and movement:
    /// a zero relation is the source's immediate action-9 transition, while
    /// an invalid non-zero relation still consumes pending damage and then
    /// falls back through the movement/cleanup path.
    fn step_action_11<W: FlightWorld>(
        &mut self,
        family_index: usize,
        world: &W,
        events: &mut Vec<GoatStepEvent>,
    ) {
        let Some(partner_entity_index) = self.goats[family_index].partner_entity_index else {
            self.goats[family_index].action = 9;
            self.advance_action_11_tail(family_index, events);
            return;
        };

        let partner_view = self.source_entity_view(partner_entity_index);
        let partner_valid = partner_view.is_some_and(|partner| {
            partner.class == GOAT_CLASS
                && partner.model == GOAT_MODEL
                && partner.active
                && partner.life >= 0
                && partner.control_flags & 0x0000_0400 == 0
        });

        match self.apply_action11_damage(family_index) {
            DamageResult::Dead => {
                let attacker = self.goats[family_index].current_attacker;
                if partner_valid {
                    let partner_action =
                        if partner_view.expect("valid partner view").behavior_flags & 8 != 0 {
                            14
                        } else {
                            10
                        };
                    self.update_source_action11_relation(
                        partner_entity_index,
                        relation_index(attacker.cast_unsigned()),
                        None,
                        partner_action,
                    );
                }
                let goat = &mut self.goats[family_index];
                goat.partner_entity_index = None;
                goat.action = 12;
            }
            DamageResult::Hit(attacker) => {
                let action = if self.goats[family_index].behavior_flags & 8 != 0 {
                    14
                } else {
                    10
                };
                if partner_valid {
                    let partner_action =
                        if partner_view.expect("valid partner view").behavior_flags & 8 != 0 {
                            14
                        } else {
                            10
                        };
                    self.update_source_action11_relation(
                        partner_entity_index,
                        relation_index(attacker.cast_unsigned()),
                        None,
                        partner_action,
                    );
                }
                let goat = &mut self.goats[family_index];
                goat.target_entity_index = relation_index(attacker.cast_unsigned());
                goat.partner_entity_index = None;
                goat.action = action;
                relax_to_terrain(
                    &mut goat.position,
                    world,
                    self.config.ground_clearance,
                    self.config.vertical_relaxation,
                );
            }
            DamageResult::None => {
                self.move_action11_source(family_index, world);
                if !partner_valid {
                    let goat = &mut self.goats[family_index];
                    goat.partner_entity_index = None;
                    goat.action = 9;
                } else if u16::from(self.goats[family_index].phase)
                    .is_multiple_of(self.decision_cadence(family_index))
                {
                    let partner = partner_view.expect("valid partner view");
                    let partner_action = partner.action;
                    match i16::from(partner_action) - 8 {
                        // Partner action 8/9: face the current partner and
                        // copy `partner.maxSpeed + partner.actSpeed` into
                        // the primary Goat's current speed.
                        0 | 1 => {
                            let heading = heading_for_positions(
                                self.goats[family_index].position,
                                partner.position,
                            );
                            let goat = &mut self.goats[family_index];
                            goat.roll = i16::try_from(heading)
                                .expect("11-bit action-11 partner heading fits i16");
                            goat.actual_speed =
                                partner.maximum_speed.wrapping_add(partner.actual_speed);
                            self.apply_partner_linked_scan(family_index);
                        }
                        // Partner action 10/11: inherit its target; action 11
                        // also follows the partner's relation chain.
                        2 => {
                            let goat = &mut self.goats[family_index];
                            goat.target_entity_index = partner.target_entity_index;
                            goat.partner_entity_index = None;
                            goat.action = 10;
                        }
                        3 => {
                            let goat_position = self.goats[family_index].position;
                            // The source immediately dereferences the copied
                            // relation. Entity zero is its null sentinel; an
                            // unknown non-zero relation is kept fail-closed at
                            // that same zero position, never the old partner.
                            let next_position = partner
                                .partner_entity_index
                                .and_then(|next_partner_entity_index| {
                                    self.source_entity_view(next_partner_entity_index)
                                })
                                .map_or(Position::default(), |partner| partner.position);
                            let goat = &mut self.goats[family_index];
                            goat.partner_entity_index = partner.partner_entity_index;
                            goat.roll =
                                i16::try_from(heading_for_positions(goat_position, next_position))
                                    .expect("11-bit action-11 chain heading fits i16");
                            goat.actual_speed =
                                partner.maximum_speed.wrapping_add(partner.actual_speed);
                            self.apply_partner_linked_scan(family_index);
                        }
                        // Partner action 14: inherit its target and enter our
                        // own action-14 branch.
                        6 => {
                            let goat = &mut self.goats[family_index];
                            goat.target_entity_index = partner.target_entity_index;
                            goat.partner_entity_index = None;
                            goat.action = 14;
                        }
                        _ => {
                            let goat = &mut self.goats[family_index];
                            goat.partner_entity_index = None;
                            goat.action = 9;
                        }
                    }
                }
            }
        }

        self.advance_action_11_tail(family_index, events);
    }

    fn step_roam<W: FlightWorld>(
        &mut self,
        family_index: usize,
        world: &W,
        players: &[GoatPlayerTarget],
        events: &mut Vec<GoatStepEvent>,
    ) {
        let event_action = self.goats[family_index].action;
        match self.apply_action11_damage(family_index) {
            DamageResult::Dead => {
                self.goats[family_index].action = 12;
            }
            DamageResult::Hit(attacker) => {
                let goat = &mut self.goats[family_index];
                goat.target_entity_index = relation_index(attacker.cast_unsigned());
                goat.action = if goat.behavior_flags & 8 != 0 { 14 } else { 10 };
                relax_to_terrain(
                    &mut goat.position,
                    world,
                    self.config.ground_clearance,
                    self.config.vertical_relaxation,
                );
            }
            DamageResult::None => {
                self.move_action11_source(family_index, world);
                if u16::from(self.goats[family_index].phase)
                    .is_multiple_of(self.decision_cadence(family_index))
                {
                    let first = next_rng(self.goats[family_index].rng);
                    let second = next_rng(first);
                    self.goats[family_index].rng = second;
                    let sign = 2 * (i32::from(first % 157) / 79) - 1;
                    let magnitude = i32::from(second & 0xff) + 85;
                    self.goats[family_index].roll = wrapping_i16(
                        i64::from(self.goats[family_index].roll) + i64::from(sign * magnitude),
                    ) & 0x07ff;

                    if self.goats[family_index].proximity_countdown != 0 {
                        if let Some(target_entity_index) =
                            self.nearest_player_in_cone(family_index, players)
                        {
                            let goat = &mut self.goats[family_index];
                            goat.target_entity_index = Some(target_entity_index);
                            goat.action = if goat.behavior_flags & 8 != 0 { 14 } else { 10 };
                            events.push(GoatStepEvent::EngagementBoundaryReached {
                                entity_index: goat.entity_index,
                                target_entity_index,
                            });
                        } else if self.goats[family_index].behavior_flags & 4 == 0
                            && let Some(partner_entity_index) =
                                self.nearest_unpaired_peer_in_cone(family_index)
                        {
                            let goat = &mut self.goats[family_index];
                            goat.partner_entity_index = Some(partner_entity_index);
                            goat.action = 11;
                        }
                    }
                }
            }
        }
        self.advance_action_9_tail(family_index, event_action, events);
    }

    /// Both actions 10 and 14 call HitGoat/sub_1C980, including the
    /// modulo-43 wrapper on every visit, even while the target stays valid.
    fn step_retaliation<W: FlightWorld>(
        &mut self,
        index: usize,
        world: &W,
        players: &[GoatPlayerTarget],
        events: &mut Vec<GoatStepEvent>,
    ) {
        match self.apply_action11_damage(index) {
            DamageResult::Dead => self.goats[index].action = 12,
            DamageResult::Hit(attacker) => {
                self.goats[index].target_entity_index = relation_index(attacker.cast_unsigned());
                relax_to_terrain(
                    &mut self.goats[index].position,
                    world,
                    self.config.ground_clearance,
                    self.config.vertical_relaxation,
                );
            }
            DamageResult::None => {
                self.move_action11_source(index, world);
                let target = self.alliance_target(index).and_then(|slot| {
                    let target = self
                        .source_entity_view(slot)
                        .filter(|target| {
                            (target.active || self.goats[index].stage_var_2 == 14)
                                && target.life >= 0
                        })?;
                    if self.frozen_model_slots.is_none() && target.class == 3 && target.model == 0 {
                        // The retained Level 1 entry receives current players,
                        // while its other source views come from the reset.
                        // Campaign callbacks instead refresh the whole arena.
                        players
                            .iter()
                            .find(|player| {
                                player.entity_index == slot && player.control_flags & 0x400 == 0
                            })
                            .map(|player| player.position)
                    } else {
                        (target.control_flags & 0x400 == 0).then_some(target.position)
                    }
                });
                if let Some(position) = target {
                    if self.goats[index].phase & 3 == 0 {
                        self.goats[index].roll =
                            ((heading_for_positions(self.goats[index].position, position) + 1024)
                                & 0x7ff) as i16;
                        self.apply_peer_separation(index);
                    }
                    if u16::from(self.goats[index].phase)
                        .is_multiple_of(self.decision_cadence(index))
                        && distance_3d_wrapped(self.goats[index].position, position)
                            >= u32::from(self.perception_radius(index))
                    {
                        self.goats[index].action = 9;
                    }
                } else {
                    self.goats[index].action = 9;
                }
            }
        }
        self.advance_action_14_hit_tail(index, events);
    }

    /// Apply the action-11 mailbox and its source `word_0x34_52` child chain.
    /// The original walks the global entity table in authored link order and
    /// adopts the first lower-life child, including that child's attacker
    /// mailbox.  A relation outside this typed family is an explicit bounded
    /// tail: it cannot be dereferenced safely here and terminates the walk.
    fn apply_action11_damage(&mut self, family_index: usize) -> DamageResult {
        let goat = &mut self.goats[family_index];
        let mut pending = goat.pending_attacker.cast_unsigned();
        let mut current = goat.current_attacker.cast_unsigned();
        let mut hit = consume_damage(
            &mut goat.life,
            &mut goat.pending_damage,
            &mut pending,
            &mut current,
        )
        .is_some();
        goat.pending_attacker = pending.cast_signed();
        goat.current_attacker = current.cast_signed();

        let mut child_entity_index = self.child_links[family_index];
        let mut visited = 0_usize;
        while let Some(child_entity) = child_entity_index {
            if visited >= self.source_entities.len().max(self.goats.len()) {
                break;
            }
            let Some(child) = self.source_entity_view(child_entity) else {
                break;
            };
            if child.entity_index == self.goats[family_index].entity_index {
                break;
            }
            let goat = &mut self.goats[family_index];
            let mut current = goat.current_attacker.cast_unsigned();
            if inherit_linked_life(
                &mut goat.life,
                &mut current,
                child.life,
                child.current_attacker.cast_unsigned(),
            ) {
                hit = true;
                goat.current_attacker = current.cast_signed();
                break;
            }
            child_entity_index = child.child_relation;
            visited += 1;
        }

        if self.goats[family_index].life < 0 {
            self.goats[family_index].kill_credit_entity = self.goats[family_index].current_attacker;
            DamageResult::Dead
        } else if hit {
            DamageResult::Hit(self.goats[family_index].current_attacker)
        } else {
            DamageResult::None
        }
    }

    #[cfg(test)]
    fn move_patrol<W: FlightWorld>(&mut self, family_index: usize, world: &W) {
        let original = self.goats[family_index].position;
        let original_yaw = self.goats[family_index].yaw;
        let headings = [
            original_yaw,
            original_yaw.wrapping_add(341) & 0x07ff,
            original_yaw.wrapping_sub(341) & 0x07ff,
            original_yaw.wrapping_add(1_024) & 0x07ff,
        ];

        for (attempt, heading) in headings.into_iter().enumerate() {
            let mut candidate = original;
            relax_to_terrain(
                &mut candidate,
                world,
                self.config.ground_clearance,
                self.config.vertical_relaxation,
            );
            move_entity(
                &mut candidate,
                heading,
                0,
                self.goats[family_index].actual_speed,
            );
            let crossed_tile = source_tile(candidate) != source_tile(original);
            let blocked = (attempt != 0 || crossed_tile)
                && (material_probe_blocked(
                    candidate,
                    heading,
                    self.goats[family_index].collision_half_width,
                    self.config.allowed_material_mask,
                    world,
                ) || terrain_slope_measure(candidate, world)
                    >= i32::from(self.config.terrain_threshold));
            if blocked {
                self.goats[family_index].control_flags |= 0x0004_0000;
                self.goats[family_index].yaw = heading;
                continue;
            }

            let goat = &mut self.goats[family_index];
            goat.position = candidate;
            goat.yaw = heading.wrapping_add(source_turn_delta(
                heading,
                goat.roll,
                self.config.turn_clamp,
            )) & 0x07ff;
            if attempt == 0 {
                goat.control_flags &= !0x0004_0000;
            }
            return;
        }

        let goat = &mut self.goats[family_index];
        if self.config.behavior_flags & 1 != 0 || world.material_mask(goat.position) == 1 {
            goat.life = -1;
        }
    }

    /// Source `sub_1B8C0` movement used by action 11.  This is deliberately
    /// separate from the older generic mover: the source only probes
    /// collision/slope after a tile crossing and uses three byte-preserving
    /// retry headings rather than symmetric +/-341 turns.
    fn move_action11_source<W: FlightWorld>(&mut self, family_index: usize, world: &W) {
        let control_flags = self.goats[family_index].control_flags;
        if control_flags & 0x0000_0800 != 0 {
            self.goats[family_index].control_flags &= !0x0000_0800;
            return;
        }

        let original = self.goats[family_index].position;
        let original_yaw = self.goats[family_index].yaw;
        let headings = source_retry_headings(original_yaw);
        for (attempt, heading) in headings.into_iter().enumerate() {
            let mut candidate = original;
            relax_to_terrain(
                &mut candidate,
                world,
                self.config.ground_clearance,
                self.config.vertical_relaxation,
            );
            move_entity(
                &mut candidate,
                heading,
                0,
                self.goats[family_index].actual_speed,
            );
            let crossed_tile = source_tile(candidate) != source_tile(original);
            let blocked = (attempt != 0 || crossed_tile)
                && (source_sub102d0_probe_blocked(
                    candidate,
                    heading,
                    self.goats[family_index].collision_half_width,
                    self.goats[family_index].collision_half_depth,
                    self.goats[family_index].collision_half_height,
                    self.config.ground_clearance,
                    self.config.allowed_material_mask,
                    world,
                ) || terrain_slope_measure(candidate, world)
                    >= i32::from(self.config.terrain_threshold));
            if blocked {
                self.goats[family_index].control_flags |= 0x0004_0000;
                // `sub_1B8C0` commits each failed retry heading before it
                // attempts the next one; the final blocked state therefore
                // retains the fourth (byte-preserving) heading.
                self.goats[family_index].yaw = heading;
                continue;
            }

            let goat = &mut self.goats[family_index];
            goat.position = candidate;
            goat.yaw =
                heading.wrapping_add(turn_toward(heading, goat.roll, self.config.turn_clamp))
                    & 0x07ff;
            if attempt == 0 {
                // `sub_1B8C0` clears the obstruction marker after either
                // kind of first-attempt success. A later retry after a
                // blocked first probe retains the bit, even if that retry
                // stays within the original tile.
                goat.control_flags &= !0x0004_0000;
            }
            return;
        }

        let goat = &mut self.goats[family_index];
        if self.config.behavior_flags & 1 != 0 || world.material_mask(goat.position) == 1 {
            goat.life = -1;
        }
    }

    fn apply_peer_separation(&mut self, family_index: usize) {
        let position = self.goats[family_index].position;
        let source_id = self.goats[family_index].source_id;
        let half_width = i32::from(self.goats[family_index].collision_half_width);
        for slot in self.source_model_linked_list(GOAT_MODEL) {
            let Some(peer) = self.source_entity_view(slot) else {
                continue;
            };
            if peer.source_id == source_id {
                continue;
            }
            // sub_1C980 promotes unsigned positions to int before subtraction.
            if (i32::from(position.x) - i32::from(peer.position.x)).abs() < half_width
                && (i32::from(position.y) - i32::from(peer.position.y)).abs() < half_width
            {
                self.goats[family_index].roll =
                    heading_for_positions(peer.position, position) as i16;
                return;
            }
        }
    }

    /// Source action-11 partner scan: start at the model's linked-list head,
    /// reject equal source IDs, and use strict wrapped signed x/y bounds of
    /// 256. The list is rebuilt from the complete class-5 source pool in the
    /// same ascending slot order as `sub_68BF0`, not from the typed Goat slice.
    fn apply_partner_linked_scan(&mut self, family_index: usize) {
        let position = self.goats[family_index].position;
        let source_id = self.goats[family_index].source_id;
        for candidate_entity_index in self.source_model_linked_list(GOAT_MODEL) {
            let Some(candidate) = self.source_entity_view(candidate_entity_index) else {
                continue;
            };
            if candidate.entity_index == self.goats[family_index].entity_index
                || candidate.source_id == source_id
                || signed_axis_distance(position.x, candidate.position.x) >= 256
                || signed_axis_distance(position.y, candidate.position.y) >= 256
            {
                continue;
            }
            self.goats[family_index].roll =
                i16::try_from(heading_for_positions(candidate.position, position))
                    .expect("11-bit linked-partner heading fits i16");
            break;
        }
    }

    fn advance_action_15_tail(&mut self, family_index: usize, events: &mut Vec<GoatStepEvent>) {
        let goat = &mut self.goats[family_index];
        goat.rng = next_rng(goat.rng);
        if goat.rng.is_multiple_of(77) {
            mark_source_audio_call(goat_bleat_source_call(15));
            events.push(GoatStepEvent::Bleat {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::GoatBleat,
                entity_index: goat.entity_index,
                sound_id: 46,
                position: goat.position,
                action: goat.action,
            });
        }
        goat.actual_speed = if goat.action == 14 {
            goat.minimum_speed
        } else {
            goat.maximum_speed
        };
    }

    fn advance_action_9_tail(
        &mut self,
        family_index: usize,
        event_action: u8,
        events: &mut Vec<GoatStepEvent>,
    ) {
        let goat = &mut self.goats[family_index];
        goat.rng = next_rng(goat.rng);
        if goat.rng.is_multiple_of(77) {
            mark_source_audio_call(goat_bleat_source_call(9));
            events.push(GoatStepEvent::Bleat {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::GoatBleat,
                entity_index: goat.entity_index,
                sound_id: 46,
                position: goat.position,
                action: event_action,
            });
        }
        if goat.action == 14 {
            goat.actual_speed = goat.minimum_speed;
        }
    }

    /// The action-11 wrapper consumes exactly one LCG draw after
    /// `sub_1C560`, emits sound 46 on modulo-77, then applies the action-14
    /// minimum-speed override.  Keep this ordering distinct from action 9/15
    /// tails because it is part of the reset-visible Level 2 contract.
    fn advance_action_11_tail(&mut self, family_index: usize, events: &mut Vec<GoatStepEvent>) {
        let goat = &mut self.goats[family_index];
        goat.rng = next_rng(goat.rng);
        if goat.rng.is_multiple_of(77) {
            mark_source_audio_call(goat_bleat_source_call(11));
            events.push(GoatStepEvent::Bleat {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::GoatBleat,
                entity_index: goat.entity_index,
                sound_id: 46,
                position: goat.position,
                action: goat.action,
            });
        }
        if goat.action == 14 {
            goat.actual_speed = goat.minimum_speed;
        }
    }

    fn advance_action_8_tail(&mut self, family_index: usize, events: &mut Vec<GoatStepEvent>) {
        let goat = &mut self.goats[family_index];
        goat.rng = next_rng(goat.rng);
        if goat.rng.is_multiple_of(77) {
            mark_source_audio_call(goat_bleat_source_call(8));
            events.push(GoatStepEvent::Bleat {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::GoatBleat,
                entity_index: goat.entity_index,
                sound_id: 46,
                position: goat.position,
                action: goat.action,
            });
        }
        if goat.action == 14 {
            goat.actual_speed = goat.minimum_speed;
        }
    }

    fn advance_action_14_hit_tail(&mut self, family_index: usize, events: &mut Vec<GoatStepEvent>) {
        let goat = &mut self.goats[family_index];
        if goat.action != 14 {
            goat.actual_speed = goat.maximum_speed;
        }
        goat.rng = next_rng(goat.rng);
        if goat.rng.is_multiple_of(43) {
            mark_source_audio_call(goat_bleat_source_call(14));
            events.push(GoatStepEvent::Bleat {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::GoatBleat,
                entity_index: goat.entity_index,
                sound_id: 46,
                position: goat.position,
                action: goat.action,
            });
        }
    }

    fn acquire_player_boundary(
        &mut self,
        family_index: usize,
        players: &[GoatPlayerTarget],
        events: &mut Vec<GoatStepEvent>,
    ) {
        let goat = &self.goats[family_index];
        let vigilant_always_perceives = self.config.behavior_flags & 0x10 != 0;
        if goat.action != GOAT_PATROL_ACTION
            || goat.stage_var_2 != GOAT_PATROL_STAGE_MODE
            || (!vigilant_always_perceives && goat.proximity_countdown == 0)
            || !u16::from(goat.phase).is_multiple_of(self.decision_cadence(family_index))
        {
            return;
        }

        let Some(target_entity_index) = self.nearest_player_in_cone(family_index, players) else {
            return;
        };
        let goat = &mut self.goats[family_index];
        goat.target_entity_index = Some(target_entity_index);
        goat.stage_var_2 = 10;
        goat.action = 14;
        events.push(GoatStepEvent::EngagementBoundaryReached {
            entity_index: goat.entity_index,
            target_entity_index,
        });
    }

    fn nearest_player_in_cone(
        &self,
        family_index: usize,
        players: &[GoatPlayerTarget],
    ) -> Option<u16> {
        let goat = &self.goats[family_index];
        let mut nearest: Option<(u32, u16)> = None;
        for player in players {
            if player.control_flags & (0x20 | 0x0000_0400) != 0 {
                continue;
            }
            let dx = if goat.action == 15 && goat.stage_var_2 == 2 {
                i32::from(player.position.x) - i32::from(goat.position.x)
            } else {
                i32::from(
                    player
                        .position
                        .x
                        .wrapping_sub(goat.position.x)
                        .cast_signed(),
                )
            };
            let dy = i32::from(
                player
                    .position
                    .y
                    .wrapping_sub(goat.position.y)
                    .cast_signed(),
            );
            let distance = dx
                .wrapping_mul(dx)
                .cast_unsigned()
                .wrapping_add(dy.wrapping_mul(dy).cast_unsigned());
            if distance > u32::from(self.perception_radius(family_index)).pow(2) {
                continue;
            }
            let heading = heading_for_positions(goat.position, player.position);
            if angle_distance(i32::from(goat.yaw), heading) >= self.config.perception_half_angle {
                continue;
            }
            if nearest.is_none_or(|(nearest_distance, _)| distance < nearest_distance) {
                nearest = Some((distance, player.entity_index));
            }
        }
        nearest.map(|(_, entity_index)| entity_index)
    }

    fn nearest_unpaired_peer_in_cone(&self, family_index: usize) -> Option<u16> {
        let goat = &self.goats[family_index];
        let mut nearest: Option<(u32, u16)> = None;
        for candidate_entity_index in self.source_model_linked_list(GOAT_MODEL) {
            let Some(candidate) = self.source_entity_view(candidate_entity_index) else {
                continue;
            };
            if candidate.entity_index == goat.entity_index
                || candidate.partner_entity_index.is_some()
            {
                continue;
            }
            let dx = i32::from(
                candidate
                    .position
                    .x
                    .wrapping_sub(goat.position.x)
                    .cast_signed(),
            );
            let dy = i32::from(
                candidate
                    .position
                    .y
                    .wrapping_sub(goat.position.y)
                    .cast_signed(),
            );
            let distance = dx
                .wrapping_mul(dx)
                .cast_unsigned()
                .wrapping_add(dy.wrapping_mul(dy).cast_unsigned());
            if distance > u32::from(self.perception_radius(family_index)).pow(2) {
                continue;
            }
            let heading = if goat.action == 8 {
                heading_for_positions(candidate.position, goat.position)
            } else {
                heading_for_positions(goat.position, candidate.position)
            };
            if angle_distance(i32::from(goat.yaw), heading) >= self.config.perception_half_angle {
                continue;
            }
            if nearest.is_none_or(|(nearest_distance, _)| distance < nearest_distance) {
                nearest = Some((distance, candidate.entity_index));
            }
        }
        nearest.map(|(_, entity_index)| entity_index)
    }

    #[allow(clippy::verbose_bit_mask)]
    fn step_final_kill(&mut self, family_index: usize, events: &mut Vec<GoatStepEvent>) {
        let goat = &mut self.goats[family_index];
        if goat.phase & 7 != 0 {
            return;
        }
        if goat.mana > 0 {
            // `TransformEntityToManaSphere_36BA0(useManaFraction=false)`
            // advances the dying entity seed once before allocation.
            goat.rng = next_rng(goat.rng);
            events.push(GoatStepEvent::ManaConverted {
                entity_index: goat.entity_index,
                mana: goat.mana,
            });
        }
        events.push(GoatStepEvent::ExtraManaSphereRequested {
            entity_index: goat.entity_index,
        });
        goat.control_flags |= 0x0000_0400;
        events.push(GoatStepEvent::RemovalQueued {
            entity_index: goat.entity_index,
        });
    }

    /// Bind the imported raw control dword for a live source row.  This keeps
    /// source byte[2] suppression (including `KillEntity_1C930`'s death-burst
    /// gate) testable without exposing the backing family storage.
    pub fn set_control_flags(&mut self, entity_index: u16, control_flags: u32) -> bool {
        let Some(goat) = self
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == entity_index)
        else {
            return false;
        };
        goat.control_flags = control_flags;
        true
    }

    pub(crate) fn set_status_speed(&mut self, slot: u16, speed: i16) -> bool {
        let Some(goat) = self.goats.iter_mut().find(|row| row.active && row.entity_index == slot) else {
            return false;
        };
        goat.actual_speed = speed;
        true
    }

    /// Gravity's sub_3A200 writes an absolute accumulated bounty and owner,
    /// independently of the ordinary/contact damage writer's replace rules.
    pub(crate) fn set_gravity_bounty(&mut self, slot: u16, payload: i32, owner: u16) -> bool {
        let Some(goat) = self
            .goats
            .iter_mut()
            .find(|goat| goat.active && goat.entity_index == slot)
        else {
            return false;
        };
        goat.pending_damage = payload;
        goat.pending_attacker = owner as i16;
        true
    }

    #[cfg(test)]
    pub fn replace_goat_for_test(&mut self, updated: GoatState) -> bool {
        let Some(index) = self
            .goats
            .iter()
            .position(|goat| goat.entity_index == updated.entity_index)
        else {
            return false;
        };
        self.goats[index] = updated;
        true
    }

    /// Apply the fields written by Alliance's source impact to the live Goat
    /// authority before its next scheduled visit.
    pub(crate) fn sync_alliance_target(&mut self, row: &EntitySnapshot) -> bool {
        if !row.active || row.class != GOAT_CLASS || row.model != GOAT_MODEL {
            return false;
        }
        let Some(goat) = self.goats.iter_mut().find(|goat| {
            goat.active && goat.entity_index == row.index && goat.source_id == row.source_id
        }) else {
            return false;
        };
        let bytes = row.record_bytes();
        if bytes.len() < 156 {
            return false;
        }
        goat.action = row.action;
        goat.stage_var_1 = bytes[76] as i8;
        goat.stage_var_2 = bytes[77] as i8;
        goat.stage_target = read_u16(bytes, 78);
        goat.parent_entity_index = read_u16(bytes, 44);
        goat.lifetime = read_i16(bytes, 50);
        goat.initial_lifetime = read_i16(bytes, 52);
        goat.target_entity_index = relation_index(read_u16(bytes, 154));
        true
    }

    /// The source area writer accepts zero payload and owner words. Its
    /// caller owns overlap selection; this owner retains the real mailbox.
    pub(crate) fn submit_source_damage(&mut self, slot: u16, payload: impl Into<i32>, owner: u16) -> bool {
        let Some(goat) = self
            .goats
            .iter_mut()
            .find(|goat| goat.active && goat.entity_index == slot && goat.source_id != owner)
        else {
            return false;
        };
        let mut pending = goat.pending_attacker.cast_unsigned();
        DamageMailboxMut::new(&mut goat.pending_damage, &mut pending).submit(
            payload.into(),
            owner,
            DamageWriter::Ordinary,
        );
        goat.pending_attacker = pending.cast_signed();
        true
    }

    /// Inject the source pending-damage fields for private qualification.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown/inactive Goat, non-positive damage, or
    /// the zero attacker sentinel.
    pub fn inject_damage(
        &mut self,
        entity_index: u16,
        damage: i32,
        attacker: i16,
    ) -> Result<(), String> {
        if damage <= 0 || attacker == 0 {
            return Err("damage must be positive and attacker must be nonzero".to_owned());
        }
        let goat = self
            .goats
            .iter_mut()
            .find(|goat| goat.entity_index == entity_index && goat.active)
            .ok_or_else(|| format!("Goat entity {entity_index} is not live"))?;
        let mut pending = goat.pending_attacker.cast_unsigned();
        DamageMailboxMut::new(&mut goat.pending_damage, &mut pending).submit(
            damage,
            attacker.cast_unsigned(),
            DamageWriter::Ordinary,
        );
        goat.pending_attacker = pending.cast_signed();
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DamageResult {
    None,
    Hit(i16),
    Dead,
}

fn next_rng(seed: u16) -> u16 {
    seed.wrapping_mul(9_377).wrapping_add(9_439)
}

const fn relation_index(value: u16) -> Option<u16> {
    if value == 0 { None } else { Some(value) }
}

fn snapshot_child_relation(snapshot: &EntitySnapshot) -> Option<u16> {
    let bytes = snapshot.record_bytes();
    relation_index(read_u16(bytes, 0x0038))
}

fn signed_axis_distance(left: u16, right: u16) -> i32 {
    i32::from(left.wrapping_sub(right).cast_signed()).abs()
}

use crate::combat::collision::squared_wrapping_xy_distance;

fn source_tile(position: Position) -> (u8, u8) {
    (position.x.to_be_bytes()[0], position.y.to_be_bytes()[0])
}

fn source_retry_headings(yaw: i16) -> [i16; 4] {
    let yaw = i32::from(yaw);
    let first = yaw & 0x07ff;
    let second = (yaw + 341) & 0x07ff;
    // The decompiled source writes the low byte from yaw-85 and only the
    // three high angle bits from yaw-341.  Do not simplify this to yaw-341.
    let third = ((yaw.wrapping_sub(85) as u16 & 0x00ff)
        | ((((yaw.wrapping_sub(341) as u16) >> 8) & 7) << 8))
        & 0x07ff;
    let fourth = ((((yaw + 0x400) as u16) & 0x0700) | (yaw as u8 as u16)) & 0x07ff;
    [
        i16::try_from(first).expect("source retry heading fits i16"),
        i16::try_from(second).expect("source retry heading fits i16"),
        i16::try_from(third).expect("source retry heading fits i16"),
        i16::try_from(fourth).expect("source retry heading fits i16"),
    ]
}

/// Exact `sub_58350` / (`sub_582B0`, `sub_582F0`) signed shortest-angle
/// delta used after each successful source movement attempt. Angles are
/// eleven-bit values; the source clamps the signed shortest delta to the
/// parameter-row turn limit before adding it to the attempted heading.
#[cfg(test)]
fn source_turn_delta(from: i16, to: i16, maximum: i16) -> i16 {
    let from = i32::from(from) & 0x07ff;
    let to = i32::from(to) & 0x07ff;
    let mut delta = to - from;
    if delta.abs() > 1024 {
        delta += if delta >= 0 { -2048 } else { 2048 };
    }
    if delta == 0 {
        return 0;
    }
    let magnitude = delta.abs().min(i32::from(maximum.max(0)));
    i16::try_from(magnitude * delta.signum()).expect("source turn delta fits i16")
}

/// Port the `sub_102D0(a1, predicted, 1)` probe used by `sub_1B8C0`.
///
/// The source checks the complete forward footprint, not only the candidate
/// tile: material and cave clearance are sampled every 256 units until the
/// larger `array_0x52_82.pitch/roll` extent is reached. Keeping this separate
/// from the Level 1 mover prevents the Level 2 action-11 path from silently
/// inheriting a different collision contract.
fn source_sub102d0_probe_blocked<W: FlightWorld>(
    candidate: Position,
    heading: i16,
    collision_half_width: i16,
    collision_half_depth: i16,
    collision_half_height: i16,
    ground_clearance: i16,
    allowed_material_mask: u32,
    world: &W,
) -> bool {
    let maximum = i32::from(collision_half_width.max(collision_half_depth).max(0));
    let mut probe = candidate;
    let mut distance = 0_i32;
    while distance <= maximum {
        if !allowed_material_mask & world.material_mask(probe) != 0 {
            return true;
        }

        // `sub_102D0` checks the cave angle bit before `sub_11E70`.  The
        // presence of a ceiling is the typed seam's cave-level marker.
        if world.cave_collision_blocked(probe) {
            return true;
        }
        if let Some(ceiling) = world.ceiling_height(probe) {
            if world.angle_flags(Tile {
                x: probe.x.to_be_bytes()[0],
                y: probe.y.to_be_bytes()[0],
            }) & 8
                != 0
                || i32::from(collision_half_height)
                    + i32::from(world.ground_height(probe))
                    + i32::from(ground_clearance)
                    > i32::from(ceiling)
            {
                return true;
            }
        }

        distance += 256;
        move_entity(&mut probe, heading, 0, 256);
    }
    false
}

#[cfg(test)]
fn material_probe_blocked<W: FlightWorld>(
    candidate: Position,
    heading: i16,
    collision_half_width: i16,
    allowed_material_mask: u32,
    world: &W,
) -> bool {
    let mut probe = candidate;
    let maximum = i32::from(collision_half_width.max(0));
    let mut distance = 0_i32;
    while distance <= maximum {
        if !allowed_material_mask & world.material_mask(probe) != 0 {
            return true;
        }
        distance += 256;
        move_entity(&mut probe, heading, 0, 256);
    }
    false
}

fn terrain_slope_measure<W: FlightWorld>(position: Position, world: &W) -> i32 {
    let (tile_x, tile_y) = source_tile(position);
    let height = |x: u8, y: u8| {
        i32::from(world.ground_height(Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: 0,
        })) >> 5
    };
    let point_1 = height(tile_x, tile_y);
    let point_2 = height(tile_x.wrapping_add(1), tile_y);
    let point_3 = height(tile_x.wrapping_add(1), tile_y.wrapping_add(1));
    let point_4 = height(tile_x, tile_y.wrapping_add(1));
    let diagonal_1 = (point_1 + point_4 - point_2 - point_3).abs();
    let diagonal_2 = (point_1 + point_2 - point_4 - point_3).abs();
    diagonal_1.max(diagonal_2)
}

fn relax_to_terrain<W: FlightWorld>(
    position: &mut Position,
    world: &W,
    ground_clearance: i16,
    vertical_relaxation: i16,
) {
    let ground = world.ground_height(*position);
    if position.z > ground {
        position.z = position.z.wrapping_add(vertical_relaxation);
    }
    if position.z <= ground.wrapping_add(ground_clearance) {
        position.z = ground.wrapping_add(ground_clearance);
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(
        bytes[offset..offset + 2]
            .try_into()
            .expect("fixed field span"),
    )
}

fn read_i16(bytes: &[u8], offset: usize) -> i16 {
    read_u16(bytes, offset).cast_signed()
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed field span"),
    )
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed field span"),
    )
}

#[cfg(all(test, feature = "mc2"))]
#[path = "goat/tests.rs"]
mod tests;
