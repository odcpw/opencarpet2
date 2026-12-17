//! MC2 Castle construction, defense, and placement geometry.

use crate::{FlightWorld, Position, Tile};

pub const CASTLE_SPELL_FAMILY: u8 = 2;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CastleSpellProfile {
    pub product: u16,
    pub cooldown: u16,
    pub mana_cost: i32,
}

pub(crate) const CASTLE_SPELL_PROFILES: [CastleSpellProfile; 3] = [
    CastleSpellProfile { product: 0, cooldown: 101, mana_cost: 1_000 },
    CastleSpellProfile { product: 0, cooldown: 101, mana_cost: 1_250 },
    CastleSpellProfile { product: 1, cooldown: 101, mana_cost: 5_000 },
];

pub const CASTLE_INITIAL_MANA_COST: i32 = CASTLE_SPELL_PROFILES[0].mana_cost;
pub const CASTLE_TIER_THRESHOLDS_SINGLE_PLAYER: [i32; 3] = crate::level_definition::SPELL_TIER_THRESHOLDS[2];
pub const CASTLE_HOLDER_ACTIVATION_TICKS: i16 = CASTLE_SPELL_PROFILES[0].cooldown as i16;
pub const CASTLE_PROJECTILE_CLASS: u8 = 9;
pub const CASTLE_PROJECTILE_MODEL: u8 = 10;
pub const CASTLE_PROJECTILE_ACTION: u8 = 10;
pub const CASTLE_PROJECTILE_SPEED: i16 = 384;
pub const CASTLE_PROJECTILE_LIFETIME_TICKS: i16 = 0x2000 / CASTLE_PROJECTILE_SPEED;
pub const CASTLE_PROJECTILE_RENDER_INDEX: u16 = 18;
pub const CASTLE_PROJECTILE_BASE_TMAP: u16 = 61;

/// Runtime mode is copied from TMAP 61's `02 15` header by `sub_71410`.
pub const CASTLE_PROJECTILE_RENDER_MODE: u8 = 21;
pub const CASTLE_PROJECTILE_LOGICAL_HEIGHT: u16 = 150;
pub const CASTLE_PROJECTILE_TARGET_DISTANCE: i16 = 4_096;
pub const CASTLE_PROJECTILE_TURN_LIMIT: i16 = 22;
pub const CASTLE_PROJECTILE_SOUND: u16 = 15;
pub const CASTLE_PROJECTILE_HAND_OFFSET: i16 = 256;
pub const CASTLE_PROJECTILE_LAUNCH_HEIGHT: i16 = 100;
pub const CASTLE_PROJECTILE_COLLISION_HALF_WIDTH: i16 = 0;
pub const CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET: i16 = 75;
pub const CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT: i16 = 75;
pub const CASTLE_ASSOCIATION_CLASS: u8 = 10;
pub const CASTLE_ASSOCIATION_MODEL: u8 = 43;
pub const CASTLE_ASSOCIATION_ACTION: u8 = 45;
pub const CASTLE_ASSOCIATION_LIFE: i16 = 8;
pub const CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH: i16 = 512;
pub const CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET: i16 = 125;
pub const CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT: i16 = 512;
pub const CASTLE_ASSOCIATION_COLLISION_TIMER: i16 = 10;
pub const CASTLE_ROOT_CLASS: u8 = 3;
pub const CASTLE_ROOT_MODEL: u8 = 2;
pub const CASTLE_ROOT_ACTION: u8 = 5;
pub const CASTLE_ROOT_RENDER_INDEX: u16 = 177;
pub const CASTLE_ROOT_BASE_TMAP: u16 = 96;
pub const CASTLE_ROOT_RENDER_MODE: u8 = 0;
pub const CASTLE_ROOT_LOGICAL_HEIGHT: u16 = 400;
pub const CASTLE_ROOT_CONSTRUCTOR_LIFE: i32 = 40_000;
pub const CASTLE_STAGE_ONE_LEVEL: u8 = 1;
pub const CASTLE_STAGE_ONE_LIFE: i32 = 20_000;
pub const CASTLE_STAGE_ONE_MANA_CAPACITY: i32 = 8_500;

/// BUILD0-0 index 1 is 8x8. `SetShiftByCastle_49EC0` adds five tiles before
/// halving, producing a 13-tile-wide active collision box.
pub const CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH: i16 = 1_664;
pub const CASTLE_STAGE_ONE_PLACEMENT_HALF_Y: i16 = 1_664;
pub const CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET: i16 = -8_192;
pub const CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT: i16 = 16_384;
pub const CASTLE_CONSTRUCTION_SOUND: u16 = 10;
pub const CASTLE_DESTRUCTION_SOUND: u16 = 30;
pub const CASTLE_PLACEMENT_FOOTPRINT_TILES: u8 = 8;
pub const CASTLE_PLACEMENT_MARGIN: i32 = 2_560;
pub const CASTLE_CONSTRUCTION_CLASS: u8 = 10;
pub const CASTLE_CONSTRUCTION_MODEL: u8 = 42;
pub const CASTLE_CONSTRUCTION_ACTION: u8 = 44;
pub const CASTLE_CONSTRUCTION_INITIAL_TIMER: i16 = 19;
pub const CASTLE_DEFENSE_CLASS: u8 = 10;
pub const CASTLE_DEFENSE_MODEL: u8 = 79;
pub const CASTLE_DEFENSE_ACTION: u8 = 86;
pub const CASTLE_DEFENSE_MAX_LIFE: i32 = 100_000;
pub const CASTLE_DEFENSE_RENDER_INDEX: u16 = 66;
pub(crate) const CASTLE_DEFENSE_INITIAL_SHOT_COUNT: u8 = 1;
pub(crate) const CASTLE_DEFENSE_REPEAT_SHOT_COUNT: u8 = 6;
pub(crate) const CASTLE_DEFENSE_SEARCH_FIRST_CLASS: u8 = 3;
pub(crate) const CASTLE_DEFENSE_SEARCH_LAST_CLASS: u8 = 12;
pub(crate) const CASTLE_DEFENSE_ORBIT_RADII: [i16; 7] = [0, 0, 115, 230, 334, 368, 384];

/// Source model-79 floor clearance for its current Castle stage.
pub(crate) const fn castle_defense_ground_clearance(stage: u16) -> i16 {
    if stage <= 1 { 384 } else { 224 }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CastleCastHand {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleBuildProjectile {
    pub id: u32,
    /// Authoritative remc2 entity-arena slot. `id` remains presentation-only.
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub target: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub speed: i16,
    pub life_ticks: i16,
    /// Source `word_0x96`: zero for a new Castle site, otherwise the live
    /// Castle entity that receives the transient 10/43/45 association.
    pub association_target_entity_index: u16,
    /// Source `struct_byte_0xc_12_15 & 2`: the initial placement check runs
    /// exactly once before the first movement tick.
    pub placement_checked: bool,
    pub active: bool,
}

/// Real class-10/model-43/action-45 row created when a Castle projectile
/// reaches an already-built Castle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleAssociationEffect {
    pub id: u32,
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub life: i16,
    pub update_count: u32,
    pub collision_attempted: bool,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleConstruction {
    pub id: u32,
    pub source_entity_index: u16,
    pub parent_entity_index: u16,
    /// Source `id_0x1A`, copied from the overlapping class-3 parent.
    pub owner_entity_index: u16,
    pub position: Position,
    /// Source `byte_0x46`, copied from the parent's `dword_0x10` selector.
    pub stage: u8,
    /// `SetShiftByCastle_49EC0` footprint shifts installed immediately after
    /// construction.
    pub collision_half_width: i16,
    pub collision_half_depth: i16,
    pub max_life: i32,
    pub life: i32,
    pub control_flags: u32,
    /// Source `byte_0x3B`, set by the model-42 creator.
    pub constructor_latch: u8,
    pub yaw: i16,
    pub fov: i16,
    /// Source `dword_0x10`: zero before first dispatch, then 18..1, -1, 0.
    pub timer: i16,
    pub initialized: bool,
    pub active: bool,
}

/// Exact mutable payload for class-10/model-79/action-86.
///
/// The controller is source-arena owned and exposed by value to presentation
/// clients. Target selection itself remains map-chain based.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleDefenseController {
    pub id: u32,
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub position: Position,
    pub anchor: Position,
    pub max_life: i32,
    pub life: i32,
    pub entity_rng: u16,
    pub target_entity_index: u16,
    pub yaw: i16,
    pub pitch: i16,
    pub action_state: u8,
    pub timer: i32,
    pub rise: i16,
    pub shot_family: u8,
    pub shot_subspell: u8,
    pub shots_remaining: u8,
    pub orbit_step: i8,
    pub variant: u8,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleDefenseShot {
    pub id: u32,
    pub source_entity_index: u16,
    pub owner_entity_index: u16,
    pub target_entity_index: u16,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub spell_family: u8,
    pub subspell: u8,
    pub entity_class: u8,
    pub entity_model: u8,
    pub entity_action: u8,
    pub xclass: u8,
    pub xmodel: u8,
    pub source_life_ticks: i16,
    pub source_variant_byte: u8,
    pub source_subspell_index: u16,
    pub entity_parameter_index: u16,
    pub particle_parameter_index: u16,
    pub base_tmap: u16,
    pub render_mode: u8,
    pub logical_height: u16,
    pub speed: i16,
    pub first_shot: bool,
    pub active: bool,
}

/// One ordered Level 1 terrain mutation. The session applies each update
/// immediately after its source-slot dispatch so later entities in the same
/// turn observe it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CastleTerrainUpdate {
    ConstructionPass {
        position: Position,
        remaining: i16,
    },
    ConstructionCompleted {
        position: Position,
    },
    StageDestroyed {
        position: Position,
        entity_rng: u16,
    },
    AmbientMaterial {
        position: Position,
        in_type: u8,
        target_type: u8,
    },
    AmbientCollision {
        position: Position,
        height_delta: i8,
    },
}

impl CastleTerrainUpdate {
    #[must_use]
    pub const fn is_ambient(self) -> bool {
        matches!(
            self,
            Self::AmbientMaterial { .. } | Self::AmbientCollision { .. }
        )
    }
}

/// One reset-time entry in either of remc2's two ordered castle-placement
/// blocker lists: live class-3/model-2 roots first, then class-10/model-45
/// authored buildings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastlePlacementBlocker {
    pub source_entity_index: u16,
    pub position: Position,
    pub half_x: i16,
    pub half_y: i16,
}

/// Exact owner BUILD terrain cells selected by one castle stage.
///
/// Every cell is the source two-byte tuple consumed by
/// `AddTerrainMod0A_2A_37BC0`: material/control then target-height delta.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CastleBuildFootprint {
    pub index: u8,
    pub width: u8,
    pub height: u8,
    cells: Box<[[u8; 2]]>,
}

impl<'de> serde::Deserialize<'de> for CastleBuildFootprint {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Stored {
            index: u8,
            width: u8,
            height: u8,
            cells: Box<[[u8; 2]]>,
        }
        let stored = <Stored as serde::Deserialize>::deserialize(deserializer)?;
        if stored.width == 0 || stored.height == 0
            || stored.cells.len() != usize::from(stored.width) * usize::from(stored.height)
        {
            return Err(serde::de::Error::custom("invalid Castle BUILD footprint dimensions"));
        }
        Ok(Self { index: stored.index, width: stored.width, height: stored.height, cells: stored.cells })
    }
}

impl CastleBuildFootprint {
    /// Validate a materialized owner BUILD payload.
    ///
    /// # Errors
    ///
    /// Returns an error for zero dimensions, a non-two-byte-aligned payload,
    /// or a cell count that differs from `width * height`.
    pub fn from_owner_cells(
        index: u8,
        width: u8,
        height: u8,
        payload: &[u8],
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("Castle BUILD dimensions must be nonzero".to_owned());
        }
        let expected = usize::from(width) * usize::from(height) * 2;
        if payload.len() != expected {
            return Err(format!(
                "Castle BUILD payload has {} bytes, expected {expected}",
                payload.len()
            ));
        }
        let cells = payload
            .chunks_exact(2)
            .map(|cell| [cell[0], cell[1]])
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Ok(Self {
            index,
            width,
            height,
            cells,
        })
    }

    #[must_use]
    pub fn cells(&self) -> &[[u8; 2]] {
        &self.cells
    }

    #[cfg(test)]
    pub(crate) fn synthetic_stage_one() -> Self {
        Self {
            index: 1,
            width: 8,
            height: 8,
            cells: vec![[0xff, 0xff]; 64].into_boxed_slice(),
        }
    }
}

pub(crate) fn castle_shift_for_tiles(tiles: u8) -> i16 {
    i16::try_from(((i32::from(tiles) << 8) + 1_280) >> 1).expect("BUILD footprint shift fits i16")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CastlePlacementRejection {
    CastleRoot(u16),
    Building(u16),
    Terrain(Tile),
}

pub(crate) fn castle_blocker_overlaps(position: Position, blocker: CastlePlacementBlocker) -> bool {
    let wrapped_abs = |candidate: u16, obstacle: u16| {
        i32::from(obstacle.wrapping_sub(candidate).cast_signed()).abs()
    };
    wrapped_abs(position.x, blocker.position.x)
        <= i32::from(blocker.half_x) + CASTLE_PLACEMENT_MARGIN
        && wrapped_abs(position.y, blocker.position.y)
            <= i32::from(blocker.half_y) + CASTLE_PLACEMENT_MARGIN
}

pub(crate) fn castle_placement_rejection<W: FlightWorld>(
    world: &W,
    position: Position,
    castle_blockers: &[CastlePlacementBlocker],
    building_blockers: &[CastlePlacementBlocker],
) -> Option<CastlePlacementRejection> {
    if let Some(blocker) = castle_blockers
        .iter()
        .copied()
        .find(|blocker| castle_blocker_overlaps(position, *blocker))
    {
        return Some(CastlePlacementRejection::CastleRoot(
            blocker.source_entity_index,
        ));
    }
    if let Some(blocker) = building_blockers
        .iter()
        .copied()
        .find(|blocker| castle_blocker_overlaps(position, *blocker))
    {
        return Some(CastlePlacementRejection::Building(
            blocker.source_entity_index,
        ));
    }

    let start_x = position.x.to_be_bytes()[0].wrapping_sub(8);
    let start_y = position.y.to_be_bytes()[0].wrapping_sub(8);
    for row in 0..CASTLE_PLACEMENT_FOOTPRINT_TILES {
        for column in 0..CASTLE_PLACEMENT_FOOTPRINT_TILES {
            let tile = Tile {
                x: start_x.wrapping_add(column),
                y: start_y.wrapping_add(row),
            };
            let flags = world.angle_flags(tile);
            // Outdoor `sub_11C80` reads mapAngle as signed.
            if flags.cast_signed() < 0 {
                return Some(CastlePlacementRejection::Terrain(tile));
            }
        }
    }
    None
}

pub(crate) fn castle_root_positions<W: FlightWorld>(
    world: &W,
    footprint: &CastleBuildFootprint,
    projectile_position: Position,
) -> (Position, Position) {
    let mut root_position = Position {
        x: projectile_position.x & 0xff00,
        y: projectile_position.y & 0xff00,
        // `sub_4AA40` samples before replacing x/y with their snapped values.
        z: world.ground_height(projectile_position),
    };
    if ((root_position.x >> 8) + (root_position.y >> 8)) & 1 != 0 {
        root_position.x = root_position.x.wrapping_add(256);
    }

    let center_x = (root_position.x >> 8) as u8;
    let center_y = (root_position.y >> 8) as u8;
    let start_x = center_x.wrapping_sub(footprint.width / 2);
    let start_y = center_y.wrapping_sub(footprint.height / 2);
    let mut minimum = 250_u8;
    let mut sample = |x: u8, y: u8| {
        let height = world.ground_height(Position {
            x: u16::from(x) << 8,
            y: u16::from(y) << 8,
            z: 0,
        });
        minimum = minimum.min((height >> 5) as u8);
    };
    for offset in 0..footprint.width {
        let x = start_x.wrapping_add(offset);
        sample(x, start_y);
        sample(x, start_y.wrapping_add(footprint.height));
    }
    for offset in 0..footprint.height {
        let y = start_y.wrapping_add(offset);
        sample(start_x.wrapping_add(footprint.width), y);
        sample(start_x, y);
    }
    let construction_anchor = Position {
        z: i16::from(minimum) * 32,
        ..root_position
    };
    (root_position, construction_anchor)
}

pub(crate) fn castle_placement_valid<W: FlightWorld>(
    world: &W,
    position: Position,
    castle_blockers: &[CastlePlacementBlocker],
    building_blockers: &[CastlePlacementBlocker],
) -> bool {
    castle_placement_rejection(world, position, castle_blockers, building_blockers).is_none()
}

pub(crate) fn castle_defense_search_offsets() -> Vec<(i8, i8)> {
    crate::renderable_map_chain::search::offsets_for_classes(
        CASTLE_DEFENSE_SEARCH_FIRST_CLASS..=CASTLE_DEFENSE_SEARCH_LAST_CLASS,
        508,
    )
}

pub(crate) fn approach_i16_by(value: i16, target: i16, step: i16) -> i16 {
    match value.cmp(&target) {
        std::cmp::Ordering::Less => value.saturating_add(step).min(target),
        std::cmp::Ordering::Greater => value.saturating_sub(step).max(target),
        std::cmp::Ordering::Equal => value,
    }
}
