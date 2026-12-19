//! Mana sphere and carrier state, collision, and free motion.

#[cfg(feature = "mc2")]
use crate::campaign::source_record::SourceSlot;
use crate::{FlightWorld, Position};

pub const MANA_SPHERE_CLASS: u8 = 10;
pub const MANA_SPHERE_MODEL: u8 = 39;
pub const MANA_SPHERE_ACTION: u8 = 41;
/// Initial mana written by CreateManaSphere512_50080 before any producer override.
pub(crate) const MANA_SPHERE_CONSTRUCTOR_MANA: i32 = 512;
/// Source byte 1 bit 0x20: suppress merges and fade the live sphere.
pub(crate) use crate::world::SOURCE_FADING_FLAG as MANA_SPHERE_TARGET_SUPPRESSION_BIT;
pub const MANA_SPHERE_INITIAL_VERTICAL_VELOCITY: i16 = 128;
pub const MANA_SPHERE_INITIAL_SPEED: i16 = 32;
pub const MANA_SPHERE_MAX_XY_VELOCITY: i16 = 64;
pub const MANA_SPHERE_GRAVITY: i16 = 16;
pub const MANA_SPHERE_TERMINAL_VELOCITY: i16 = -128;
pub const MANA_SPHERE_NEUTRAL_RENDER_BASE: u16 = 52;
pub const MANA_SPHERE_PLAYER_ONE_RENDER_BASE: u16 = 105;
pub const MANA_SPHERE_NEUTRAL_BASE_TMAP: u16 = 58;
pub const MANA_SPHERE_PLAYER_ONE_BASE_TMAP: u16 = 67;
pub const MANA_SPHERE_RENDER_MODE: u8 = 21;
pub const MANA_SPHERE_SIZE_THRESHOLDS: [i32; 7] = [256, 512, 1_024, 2_048, 4_096, 9_192, 18_384];
pub const MANA_SPHERE_COLLISION_DIMENSIONS: [i16; 8] = [13, 28, 42, 56, 70, 84, 98, 112];

/// `sub_10A50` calls `AddE7EE0x_10080(0, 1)` for every reachable Level 1
/// sphere size. `sub_10130` therefore walks the four SEARCH.DAT class-0 cells
/// followed by the twelve class-1 cells, preserving their generated order.
pub(crate) use crate::renderable_map_chain::search::CLASS_0_AND_1_OFFSETS as MANA_SPHERE_SEARCH_OFFSETS;

pub const MANA_CARRIER_CLASS: u8 = 3;
pub const MANA_CARRIER_MODEL: u8 = 3;
pub const MANA_CARRIER_ACTION: u8 = 9;
pub const MANA_CARRIER_SPEED: i16 = 48;
pub const MANA_CARRIER_MAX_LIFE: i32 = 10_000;
pub const MANA_CARRIER_MAX_MANA: i32 = 10_000;
pub const MANA_CARRIER_GROUND_CLEARANCE: i16 = 512;
pub const MANA_CARRIER_DESCENT: i16 = -16;
pub const MANA_CARRIER_ATTRACTION_RADIUS: u32 = 1_024;
pub const MANA_CARRIER_ATTRACTION_SPEED: i16 = 16;
pub const MANA_CARRIER_ATTRACTION_VERTICAL_STEP: i16 = 32;
pub const MANA_CARRIER_COLLISION_HALF_WIDTH: i16 = 272;
pub const MANA_CARRIER_COLLISION_VERTICAL_OFFSET: i16 = 400;
pub const MANA_CARRIER_COLLISION_HALF_HEIGHT: i16 = 400;
pub const MANA_CARRIER_RENDER_INDEX: u16 = 169;
pub const MANA_CARRIER_BASE_TMAP: u16 = 88;
pub const MANA_CARRIER_RENDER_MODE: u8 = 0;
pub const MANA_CARRIER_LOGICAL_HEIGHT: u16 = 800;

/// MC2's single-player colour order maps an owner to the first of eight size sprites.
pub(crate) fn owned_mana_sphere_render_base(color: usize) -> Option<u16> {
    const COLOR_ORDER: [u16; 8] = [0, 1, 4, 3, 2, 5, 7, 6];
    COLOR_ORDER.get(color).map(|index| MANA_SPHERE_PLAYER_ONE_RENDER_BASE + 8 * index)
}

#[must_use]
pub fn mana_sphere_size_ordinal(mana: i32) -> u8 {
    MANA_SPHERE_SIZE_THRESHOLDS
        .iter()
        .take_while(|threshold| mana > **threshold)
        .count() as u8
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManaSphere {
    /// remc2's entity ID is the bounded source-arena slot. This is repeated
    /// as `u32` only to preserve the existing presentation ABI.
    pub id: u32,
    pub source_entity_index: u16,
    /// Current source callback selector. Constructors install 41; a later
    /// fixed-address write may change the occupant before its next visit.
    pub action: u8,
    pub entity_rng: u16,
    pub position: Position,
    pub velocity_x: i16,
    pub velocity_y: i16,
    pub vertical_velocity: i16,
    pub yaw: i16,
    /// Source orientation and speed retained by Cave recovery.
    pub roll: i16,
    pub actual_speed: i16,
    /// Source `NewEvent_4A050` initializes both words to 300 and every
    /// ordinary model-39 constructor retains that value. The reward-jar
    /// producer sets both to 140; its protected visit decrements `life`.
    pub max_life: i32,
    pub life: i32,
    pub mana: i32,
    /// Retained `word_0x5A` and `array_0x52` state. Death/overflow producers
    /// copy mana and owner after constructor512 has installed particle53.
    pub particle_index: u16,
    pub collision_yaw: i16,
    pub collision_pitch: i16,
    pub collision_roll: i16,
    pub collision_fov: i16,
    /// Zero is neutral; otherwise this is the owning player entity.
    pub owner_entity_index: u16,
    /// Source `playerEntityIndex_0x94_148` used by `sub_5F810` target
    /// arbitration.  The reset/death projection currently binds it to the
    /// owning player relation, while imported callers may override it.
    pub player_entity_index: u16,
    pub incoming_owner_entity_index: u16,
    /// Source dword 0x64 written alongside the pending owner by `sub_112D0`.
    pub incoming_possession_payload: u32,
    /// Ordinary source str5E damage words are distinct from possession.
    /// Model39 retains these writes without converting them into mana loss.
    pub ordinary_damage_payload: i32,
    pub ordinary_damage_owner: u16,
    /// Source `sub_38D80` temporary attraction target (`word_0x7A_122`).
    /// The field is written by class-10 model-54/69 and consumed by the
    /// mana-sphere movement callback on its next source-cursor visit.
    pub attraction_source_entity_index: u16,
    /// Source `word_0x76_118` radial attraction step, capped at 42 by the
    /// model-54/69 producer. `attraction_distance_high` preserves the upper
    /// half of the source radix result even though qualified positions keep
    /// it zero in the current owner package.
    pub attraction_step: u16,
    pub attraction_distance_high: u16,
    pub assigned_carrier_id: u32,
    /// Temporary class-3/model-3 defender relation installed by
    /// `AddBallon_60AB0`; it is distinct from the carrier assignment dword.
    pub assigned_defender_slot: u16,
    /// Raw source control dword; byte 1 bit 0x20 suppresses model-39 target
    /// selection in `sub_5F810`.
    pub control_flags: u32,
    pub phase: u8,
    pub active: bool,
    /// `DisableEntityDrawing04_57F10` marks the source row for the next
    /// ascending reclaim pass; the typed row remains dispatchable for the
    /// rest of the current source turn.
    pub pending_delete: bool,
}

impl ManaSphere {
    /// A freely moving sphere starts with a complete owner relation and collision record.
    pub(crate) fn at_rest(
        sphere_slot: u16,
        entity_rng: u16,
        position: Position,
        mana: i32,
        owner_entity_index: u16,
    ) -> Self {
        Self {
            id: u32::from(sphere_slot),
            source_entity_index: sphere_slot,
            action: MANA_SPHERE_ACTION,
            entity_rng,
            position,
            velocity_x: 0,
            velocity_y: 0,
            vertical_velocity: 0,
            yaw: 0,
            roll: 0,
            actual_speed: 0,
            max_life: 300,
            life: 300,
            mana,
            particle_index: 53,
            collision_yaw: 28,
            collision_pitch: 28,
            collision_roll: 28,
            collision_fov: 28,
            owner_entity_index,
            player_entity_index: owner_entity_index,
            incoming_owner_entity_index: 0,
            incoming_possession_payload: 0,
            ordinary_damage_payload: 0,
            ordinary_damage_owner: 0,
            attraction_source_entity_index: 0,
            attraction_step: 0,
            attraction_distance_high: 0,
            assigned_carrier_id: 0,
            assigned_defender_slot: 0,
            // NewEvent's damageable bit8 survives AddEventToMap's bit4.
            control_flags: 12,
            phase: sphere_slot as u8,
            active: true,
            pending_delete: false,
        }
    }

    /// Source TransformArcherToMana_35940's common protected-sphere tail.
    /// Returns true only on the visit that disables the sphere.
    pub(crate) fn advance_temporary_lifetime(&mut self) -> bool {
        if self.control_flags & MANA_SPHERE_TARGET_SUPPRESSION_BIT == 0 {
            return false;
        }
        self.life = self.life.wrapping_sub(1);
        match self.life {
            12 => self.control_flags |= 0x0100_0000,
            6 => {
                self.control_flags |= 0x0080_0000;
                self.control_flags &= !0x0100_0000;
            }
            0 => {
                self.control_flags |= crate::world::SOURCE_DISABLED_FLAG;
                return true;
            }
            _ => {}
        }
        false
    }

    pub(crate) fn overlaps_source_axes(
        &self,
        position: Position,
        pitch: i16,
        roll: i16,
        yaw: i16,
        fov: i16,
    ) -> bool {
        let dx = i32::from(position.x.wrapping_sub(self.position.x).cast_signed()).abs();
        let dy = i32::from(position.y.wrapping_sub(self.position.y).cast_signed()).abs();
        let dz = (i32::from(position.z) + i32::from(yaw)
            - i32::from(self.position.z)
            - i32::from(self.collision_yaw))
        .abs();
        dx < i32::from(self.collision_pitch) + i32::from(pitch)
            && dy < i32::from(self.collision_roll) + i32::from(roll)
            && dz < i32::from(self.collision_fov) + i32::from(fov)
    }

    /// `SetManaSphereColorAndRot_36920`: unchanged particle indices preserve
    /// every stored axis, including distinct axes imported from source rows.
    pub fn apply_particle_color(&mut self, color_base: u16) {
        let ordinal = mana_sphere_size_ordinal(self.mana);
        let particle_index = color_base + u16::from(ordinal);
        if self.particle_index != particle_index {
            self.particle_index = particle_index;
            let extent = MANA_SPHERE_COLLISION_DIMENSIONS[usize::from(ordinal)];
            self.collision_yaw = extent;
            self.collision_pitch = extent;
            self.collision_roll = extent;
            self.collision_fov = extent;
        }
    }

    /// Presentation size follows the retained particle, never pending mana.
    pub fn particle_size_ordinal(&self) -> u8 {
        if self.particle_index < MANA_SPHERE_PLAYER_ONE_RENDER_BASE {
            self.particle_index
                .saturating_sub(MANA_SPHERE_NEUTRAL_RENDER_BASE) as u8
        } else {
            ((self.particle_index - MANA_SPHERE_PLAYER_ONE_RENDER_BASE) % 8) as u8
        }
    }

    #[cfg(feature = "mc2")]
    pub(crate) fn apply_source_particle_color(
        &mut self,
        player_entity_index: u16,
        source_slots: &[SourceSlot],
    ) {
        let color_base = if self.player_entity_index == player_entity_index
            && player_entity_index != 0
            && source_slots
                .get(usize::from(player_entity_index))
                .is_some_and(|slot| slot.class == 3)
        {
            MANA_SPHERE_PLAYER_ONE_RENDER_BASE
        } else {
            MANA_SPHERE_NEUTRAL_RENDER_BASE
        };
        self.apply_particle_color(color_base);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManaCarrier {
    /// Presentation identity is the authoritative source-arena slot. The
    /// source `id_0x1A_26` relation used by `AddBallon_60AB0` is represented by
    /// `owner_entity_index`; it is distinct from this presentation `id`.
    pub id: u32,
    pub source_entity_index: u16,
    pub entity_rng: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life: i32,
    pub max_life: i32,
    pub max_mana: i32,
    /// Source `word_0x96`: zero, a mana-sphere source slot, or the Castle
    /// source slot when `returning_to_castle` is true.
    pub target_sphere_id: u32,
    pub carried_mana: i32,
    pub returning_to_castle: bool,
    pub pending_damage: i32,
    pub pending_attacker_entity_index: u16,
    pub active: bool,
}

pub(crate) fn mana_sphere_collision_dimension(mana: i32) -> i16 {
    MANA_SPHERE_COLLISION_DIMENSIONS[usize::from(mana_sphere_size_ordinal(mana))]
}

pub(crate) fn mana_spheres_overlap(left: ManaSphere, right: ManaSphere) -> bool {
    left.overlaps_source_axes(
        right.position,
        right.collision_pitch,
        right.collision_roll,
        right.collision_yaw,
        right.collision_fov,
    )
}

impl ManaSphere {
    /// Advance one unclaimed sphere through free motion and return ground contact.
    pub(crate) fn advance_free_motion(&mut self, world: &impl FlightWorld) -> bool {
        self.velocity_x = self
            .velocity_x
            .clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY);
        self.velocity_y = self
            .velocity_y
            .clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY);
        self.position.x = self.position.x.wrapping_add_signed(self.velocity_x);
        self.position.y = self.position.y.wrapping_add_signed(self.velocity_y);
        self.position.z = self.position.z.wrapping_add(self.vertical_velocity);
        self.vertical_velocity = self.vertical_velocity.wrapping_sub(MANA_SPHERE_GRAVITY);
        if self.vertical_velocity < MANA_SPHERE_TERMINAL_VELOCITY {
            self.vertical_velocity = MANA_SPHERE_TERMINAL_VELOCITY;
        }
        let ground = world.ground_height(self.position);
        if self.position.z < ground {
            self.position.z = ground;
            self.vertical_velocity = i16::try_from(-(i32::from(self.vertical_velocity) / 4))
                .expect("quarter of i16 velocity fits i16");
            if self.vertical_velocity <= 16 {
                self.vertical_velocity = 0;
            }
        }
        let grounded = self.position.z == ground;
        if grounded {
            let (slope_x, slope_y) = mana_sphere_terrain_slope_impulse(world, self.position);
            self.velocity_x = self.velocity_x.wrapping_add(slope_x);
            self.velocity_y = self.velocity_y.wrapping_add(slope_y);
            self.velocity_x = i16::try_from(i32::from(self.velocity_x) * 250 / 256).unwrap_or(0);
            self.velocity_y = i16::try_from(i32::from(self.velocity_y) * 250 / 256).unwrap_or(0);
        }
        self.phase = self.phase.wrapping_add(1);
        grounded
    }
}

pub(crate) fn mana_sphere_terrain_slope_impulse<W: FlightWorld>(
    world: &W,
    position: Position,
) -> (i16, i16) {
    let [_, tile_x] = position.x.to_le_bytes();
    let [_, tile_y] = position.y.to_le_bytes();
    let sample = |x: u8, y: u8| {
        i32::from(world.ground_height(Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: 0,
        })) / 32
    };
    let height_00 = sample(tile_x, tile_y);
    let height_10 = sample(tile_x.wrapping_add(1), tile_y);
    let height_11 = sample(tile_x.wrapping_add(1), tile_y.wrapping_add(1));
    let height_01 = sample(tile_x, tile_y.wrapping_add(1));
    (
        i16::try_from(height_00 - height_10 - height_11 + height_01)
            .expect("u8 terrain slope impulse fits i16"),
        i16::try_from(height_00 + height_10 - height_11 - height_01)
            .expect("u8 terrain slope impulse fits i16"),
    )
}
